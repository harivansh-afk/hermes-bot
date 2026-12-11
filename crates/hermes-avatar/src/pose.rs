use std::f32::consts::PI;

use crate::ball::Ball;
use crate::motion::{
    BLINK_SECS, MotionFrame, PokeDelta, is_static, next_event_in, sample_motion, sample_poke,
};
use crate::path::{contains, controls, mapped};
use crate::shades;
use crate::shape::{Character, ShapeSpec, shape_spec};
use crate::spring::{CriticallyDampedSpring, GazeTracker, SPRING_OMEGA, normalize_pointer_offset};
use crate::types::{
    BLEED, Extras, Eye, EyeExpression, Identity, Outline, Poke, Pose, Shades, State, Vec2,
};

pub const MAX_PITCH_DEG: f32 = 19.0;
pub const MAX_YAW_DEG: f32 = 26.0;
pub const MAX_EYE_SHIFT_X: f32 = 0.07;
pub const MAX_EYE_SHIFT_Y: f32 = 0.055;

const CENTER: Vec2 = Vec2::new(0.5, 0.5);
const REST_YAW_DEG: f32 = 16.0;
const REST_PITCH_DEG: f32 = 10.0;
const FACING_EYE_RX: f32 = 1.16;
const FACING_EYE_RY: f32 = 1.08;
const POINTER_GAZE_LIMIT: f32 = 0.115;
const POINTER_GAZE_GAIN: f32 = 2.5;
const POINTER_BODY_FOLLOW: f32 = 0.16;
const EYE_RX: f32 = 0.0545;
const EYE_RY: f32 = 0.134;
const EYE_HALF_GAP: f32 = 0.135;
const EYE_GAP_SPREAD: f32 = 0.18;
const REST_SLANT: f32 = -0.16;
const LOOK_LIMIT: f32 = 0.34;
const ATTEND_TURN_KEEP: f32 = 0.25;
const ATTEND_OMEGA: f32 = 19.5;
const BOUNDS_SAMPLES: usize = 16;
const PERSPECTIVE_FOCAL: f32 = 3.15;
const JACOBIAN_STEP: f32 = 1e-3;
const SAD_TILT_RAD: f32 = 28.0 * PI / 180.0;
const SWAP_SECS: f32 = 2.0 * BLINK_SECS;
const WINGS_FIT: (f32, f32) = (0.82, 0.02);
const HORNS_FIT: (f32, f32) = (0.88, 0.05);
const SHADES_PULL: f32 = 0.3;
const SHADES_LID_SQUASH: f32 = 0.88;
const SHADES_GROW: f32 = 0.15;
const SHADES_OPEN: (f32, f32) = (0.1, 1.2);
const SHADES_FIT_MARGIN: f32 = 1.05;
const SHADES_MIN_FIT: f32 = 0.4;
const SHADES_FIT_STEPS: usize = 6;
const GLINT_MIN_OPEN: f32 = 0.7;
const BALL_SCALE: f32 = 1.0;

pub fn pose(identity: Identity, state: State, t: f32) -> Pose {
    pose_with_poke(identity, state, t, None, None)
}

pub fn pose_with_gaze(identity: Identity, state: State, t: f32, gaze: Option<Vec2>) -> Pose {
    pose_with_poke(identity, state, t, gaze, None)
}

pub fn pose_with_poke(
    identity: Identity,
    state: State,
    t: f32,
    gaze: Option<Vec2>,
    poke: Option<(Poke, f32)>,
) -> Pose {
    let mut frame = sample_motion(state, identity.seed, t);
    if let Some((kind, elapsed)) = poke {
        apply_poke(&mut frame, sample_poke(kind, elapsed));
    }
    let pointer = gaze.map(normalize_pointer_offset).unwrap_or(Vec2::ZERO);
    build_pose(identity, &frame, pointer)
}

pub fn still(identity: Identity) -> Pose {
    build_pose(identity, &MotionFrame::REST, Vec2::ZERO)
}

pub fn facing(identity: Identity) -> Pose {
    let frame = MotionFrame {
        face: 1.0,
        eye_rx_scale: FACING_EYE_RX,
        eye_ry_scale: FACING_EYE_RY,
        ..MotionFrame::REST
    };
    build_pose(identity, &frame, Vec2::ZERO)
}

#[derive(Clone, Copy, Debug)]
struct BodySprings([CriticallyDampedSpring; 12]);

impl BodySprings {
    fn channels(frame: &MotionFrame) -> [f32; 12] {
        [
            frame.sx,
            frame.sy,
            frame.tx,
            frame.ty,
            frame.roll,
            frame.pitch_deg,
            frame.yaw_deg,
            frame.eye_rx_scale,
            frame.eye_ry_scale,
            frame.gaze_x,
            frame.gaze_y,
            frame.face,
        ]
    }

    fn from_frame(frame: &MotionFrame) -> Self {
        Self(Self::channels(frame).map(CriticallyDampedSpring::new))
    }

    fn step(&mut self, target: &MotionFrame, dt: f32, omega: f32) {
        for (spring, goal) in self.0.iter_mut().zip(Self::channels(target)) {
            spring.step(goal, dt, omega);
        }
    }

    fn is_settled(&self, target: &MotionFrame) -> bool {
        self.0
            .iter()
            .zip(Self::channels(target))
            .all(|(spring, goal)| spring.is_settled(goal))
    }

    fn frame(&self, lid: f32, expression: EyeExpression) -> MotionFrame {
        let [
            sx,
            sy,
            tx,
            ty,
            roll,
            pitch_deg,
            yaw_deg,
            rx,
            ry,
            gaze_x,
            gaze_y,
            face,
        ] = self.0.map(CriticallyDampedSpring::value);
        MotionFrame {
            sx,
            sy,
            tx,
            ty,
            roll,
            pitch_deg,
            yaw_deg,
            gaze_x,
            gaze_y,
            eye_rx_scale: rx,
            eye_ry_scale: ry,
            lid,
            face,
            expression,
        }
    }
}

#[derive(Clone, Debug)]
pub struct AvatarRig {
    identity: Identity,
    state: State,
    clock: f32,
    state_clock: f32,
    attending: bool,
    pointer: Vec2,
    gaze: GazeTracker,
    poke: Option<(Poke, f32)>,
    springs: BodySprings,
    lid: f32,
    shown: EyeExpression,
    swap: Option<f32>,
}

impl AvatarRig {
    pub fn new(identity: Identity) -> Self {
        let initial = sample_motion(State::Idle, identity.seed, 0.0);
        Self {
            identity,
            state: State::Idle,
            clock: 0.0,
            state_clock: 0.0,
            attending: false,
            pointer: Vec2::ZERO,
            gaze: GazeTracker::new(),
            poke: None,
            springs: BodySprings::from_frame(&initial),
            lid: initial.lid,
            shown: initial.expression,
            swap: None,
        }
    }

    pub const fn identity(&self) -> Identity {
        self.identity
    }

    pub const fn state(&self) -> State {
        self.state
    }

    pub const fn clock(&self) -> f32 {
        self.clock
    }

    pub const fn attending(&self) -> bool {
        self.attending
    }

    pub fn set_identity(&mut self, identity: Identity) {
        self.identity = identity;
    }

    pub fn set_state(&mut self, state: State) {
        if state != self.state {
            self.state = state;
            self.state_clock = 0.0;
        }
    }

    pub fn set_attending(&mut self, attending: bool) {
        self.attending = attending;
    }

    pub fn set_pointer(&mut self, offset: Vec2) {
        self.pointer = offset;
    }

    pub fn set_gaze(&mut self, offset: Option<Vec2>) {
        self.gaze.set_target(offset);
    }

    pub fn trigger_poke(&mut self, poke: Poke) {
        self.poke = Some((poke, 0.0));
    }

    pub fn advance(&mut self, dt: f32) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        self.clock += dt;
        self.state_clock += dt;
        self.gaze.advance(dt);
        if let Some((kind, elapsed)) = &mut self.poke {
            *elapsed += dt;
            if *elapsed >= kind.duration() {
                self.poke = None;
            }
        }
        let target = self.target();
        let omega = if self.attending {
            ATTEND_OMEGA
        } else {
            SPRING_OMEGA
        };
        self.springs.step(&target, dt, omega);
        self.lid = target.lid;
        self.advance_swap(target.expression, dt);
    }

    pub fn pose(&self) -> Pose {
        let lid = self.lid.max(self.swap.map_or(0.0, |t| bell(t / SWAP_SECS)));
        let mut frame = self.springs.frame(lid, self.shown);
        if let Some((kind, elapsed)) = self.poke {
            apply_poke(&mut frame, sample_poke(kind, elapsed));
        }
        build_pose(self.identity, &frame, self.gaze.current())
    }

    pub fn is_animating(&self) -> bool {
        if self.poke.is_some() || self.swap.is_some() || self.gaze.is_animating() {
            return true;
        }
        if !self.springs.is_settled(&self.target()) {
            return true;
        }
        !is_static(self.state, self.identity.seed, self.state_clock)
    }

    pub fn next_wakeup_secs(&self) -> Option<f32> {
        if self.is_animating() {
            return Some(0.0);
        }
        next_event_in(self.state, self.identity.seed, self.state_clock)
    }

    fn target(&self) -> MotionFrame {
        let frame = sample_motion(self.state, self.identity.seed, self.state_clock);
        if !self.attending {
            return frame;
        }
        let eyes = pointer_gaze(self.pointer) * (1.0 / BLEED);
        let size = shape_spec(self.identity.shape).size;
        MotionFrame {
            face: 1.0,
            tx: frame.tx + POINTER_BODY_FOLLOW * eyes.x,
            ty: frame.ty + POINTER_BODY_FOLLOW * eyes.y,
            gaze_x: eyes.x / size,
            gaze_y: eyes.y / size,
            yaw_deg: frame.yaw_deg * ATTEND_TURN_KEEP,
            pitch_deg: frame.pitch_deg * ATTEND_TURN_KEEP,
            eye_rx_scale: frame.eye_rx_scale * FACING_EYE_RX,
            eye_ry_scale: frame.eye_ry_scale * FACING_EYE_RY,
            ..frame
        }
    }

    fn advance_swap(&mut self, target: EyeExpression, dt: f32) {
        let Some(elapsed) = self.swap else {
            if target != self.shown {
                self.swap = Some(0.0);
            }
            return;
        };
        let elapsed = elapsed + dt;
        if elapsed >= 0.5 * SWAP_SECS {
            self.shown = target;
        }
        self.swap = (elapsed < SWAP_SECS).then_some(elapsed);
    }
}

fn pointer_gaze(pointer: Vec2) -> Vec2 {
    Vec2::new(
        POINTER_GAZE_LIMIT * (POINTER_GAZE_GAIN * pointer.x).tanh(),
        POINTER_GAZE_LIMIT * (POINTER_GAZE_GAIN * pointer.y).tanh(),
    )
}

fn bell(x: f32) -> f32 {
    (PI * x.clamp(0.0, 1.0)).sin()
}

fn apply_poke(frame: &mut MotionFrame, delta: PokeDelta) {
    frame.sx += delta.dsx;
    frame.sy += delta.dsy;
    frame.ty += delta.dty;
    frame.roll += delta.droll;
    frame.pitch_deg += delta.dpitch_deg;
    frame.gaze_y += delta.dgaze_y;
}

pub(crate) fn rest_centring(outline: &Outline, character: Character) -> Vec2 {
    let rest = turn(&MotionFrame::REST, character, Vec2::ZERO);
    let body = mapped(outline, |p| transform_point(p, &rest));
    let mut from = body.start;
    let (mut lo, mut hi) = (from, from);
    for seg in &body.segments {
        for i in 1..=BOUNDS_SAMPLES {
            let u = i as f32 / BOUNDS_SAMPLES as f32;
            let (a, b, c) = (
                from.lerp(seg.c1, u),
                seg.c1.lerp(seg.c2, u),
                seg.c2.lerp(seg.to, u),
            );
            let p = a.lerp(b, u).lerp(b.lerp(c, u), u);
            lo = Vec2::new(lo.x.min(p.x), lo.y.min(p.y));
            hi = Vec2::new(hi.x.max(p.x), hi.y.max(p.y));
        }
        from = seg.to;
    }
    CENTER - (lo + hi) * 0.5
}

fn turn(frame: &MotionFrame, character: Character, pointer: Vec2) -> MotionFrame {
    let rest = 1.0 - frame.face.clamp(0.0, 1.0);
    MotionFrame {
        roll: frame.roll - character.rest_roll_deg.to_radians() * rest,
        yaw_deg: (frame.yaw_deg + REST_YAW_DEG * rest + pointer.x * MAX_YAW_DEG)
            .clamp(-MAX_YAW_DEG, MAX_YAW_DEG),
        pitch_deg: (frame.pitch_deg + REST_PITCH_DEG * rest - pointer.y * MAX_PITCH_DEG)
            .clamp(-MAX_PITCH_DEG, MAX_PITCH_DEG),
        ..*frame
    }
}

fn build_pose(identity: Identity, frame: &MotionFrame, pointer: Vec2) -> Pose {
    let spec = shape_spec(identity.shape);
    let character = spec.character;
    let extras = identity.extras;
    let rest = 1.0 - frame.face.clamp(0.0, 1.0);
    let (fit, drop) = match (extras.wings, extras.horns) {
        (true, _) => WINGS_FIT,
        (false, true) => HORNS_FIT,
        (false, false) => (1.0, 0.0),
    };
    let turned = turn(frame, character, pointer);
    let posed = MotionFrame {
        sx: turned.sx * fit,
        sy: turned.sy * fit,
        tx: turned.tx + spec.centring.x * fit,
        ty: turned.ty + spec.centring.y * fit + drop,
        ..turned
    };
    let look = Vec2::new(
        (character.rest_look.x * rest + frame.gaze_x + pointer.x * MAX_EYE_SHIFT_X / spec.size)
            .clamp(-LOOK_LIMIT, LOOK_LIMIT),
        (character.rest_look.y * rest + frame.gaze_y + pointer.y * MAX_EYE_SHIFT_Y / spec.size)
            .clamp(-LOOK_LIMIT, LOOK_LIMIT),
    );
    let face = Face::new(spec, &posed, look, rest);
    Pose {
        body: mapped(&spec.outline, |p| transform_point(p, &posed)),
        parts: build_parts(spec, extras, &posed, frame.ty),
        eyes: build_eyes(&face, &posed),
        shades: extras.shades.then(|| build_shades(spec, &face, &posed)),
        color: identity.color,
        texture: extras.texture,
        pitch_deg: posed.pitch_deg,
        yaw_deg: posed.yaw_deg,
    }
}

fn build_parts(spec: &ShapeSpec, extras: Extras, posed: &MotionFrame, lift: f32) -> Vec<Outline> {
    let wings = extras
        .wings
        .then(|| spec.mounts.wings(posed.roll, lift))
        .into_iter()
        .flatten();
    let horns = extras
        .horns
        .then(|| spec.mounts.horns())
        .into_iter()
        .flatten();
    wings
        .chain(horns)
        .map(|part| mapped(&part, |p| project(p, posed)))
        .collect()
}

fn project(p: Vec2, frame: &MotionFrame) -> Vec2 {
    let local =
        Vec2::new((p.x - CENTER.x) * frame.sx, (p.y - CENTER.y) * frame.sy).rotate(frame.roll);
    let yaw = frame.yaw_deg.to_radians();
    let pitch = frame.pitch_deg.to_radians();
    let x2 = local.x * yaw.cos();
    let z2 = -local.x * yaw.sin();
    let y3 = local.y * pitch.cos() - z2 * pitch.sin();
    let z3 = local.y * pitch.sin() + z2 * pitch.cos();
    let persp = PERSPECTIVE_FOCAL / (PERSPECTIVE_FOCAL - z3);
    Vec2::new(
        CENTER.x + x2 * persp + frame.tx,
        CENTER.y + y3 * persp + frame.ty,
    )
}

fn transform_point(p: Vec2, frame: &MotionFrame) -> Vec2 {
    let q = project(p, frame);
    Vec2::new(q.x.clamp(0.0, 1.0), q.y.clamp(0.0, 1.0))
}

fn expression_tuning(expression: EyeExpression) -> ([f32; 2], [f32; 2], [f32; 2]) {
    match expression {
        EyeExpression::Neutral => ([1.0, 1.0], [1.0, 1.0], [0.0, 0.0]),
        EyeExpression::Happy => ([1.6, 1.6], [0.62, 0.62], [0.0, 0.0]),
        EyeExpression::Surprised => ([1.10, 1.10], [1.18, 1.18], [0.0, 0.0]),
        EyeExpression::Inspecting => ([1.14, 0.82], [1.10, 0.80], [0.0, 0.0]),
        EyeExpression::Sad => ([1.04, 1.04], [0.96, 0.96], [SAD_TILT_RAD, -SAD_TILT_RAD]),
        EyeExpression::Sleepy => ([1.3, 1.3], [0.7, 0.7], [0.0, 0.0]),
        EyeExpression::Squinted => ([1.6, 1.6], [0.36, 0.36], [0.0, 0.0]),
        EyeExpression::Calm => ([1.0, 1.0], [0.82, 0.82], [0.0, 0.0]),
    }
}

struct Face {
    mid: Vec2,
    twist: f32,
    slant: f32,
    scale: f32,
    half_gap: f32,
    ball: Ball,
}

impl Face {
    fn new(spec: &ShapeSpec, frame: &MotionFrame, look: Vec2, rest: f32) -> Self {
        let character = spec.character;
        let twist = (character.rest_roll_deg - character.eye_roll_deg).to_radians() * rest;
        let spread = 1.0 + EYE_GAP_SPREAD * (frame.eye_rx_scale - 1.0).max(0.0);
        Self {
            mid: CENTER + ((character.eye_center + look) * spec.size).rotate(twist),
            twist,
            slant: REST_SLANT * rest + twist,
            scale: character.eye_size * spec.size,
            half_gap: EYE_HALF_GAP * spread,
            ball: Ball {
                center: project(CENTER, frame),
                radius: BALL_SCALE * spec.size / PI.sqrt() * (frame.sx * frame.sy).abs().sqrt(),
            },
        }
    }
}

fn build_eyes(face: &Face, frame: &MotionFrame) -> [Eye; 2] {
    let (rx_mult, ry_mult, tilts) = expression_tuning(frame.expression);
    let base_rx = EYE_RX * face.scale * frame.eye_rx_scale;
    let base_ry = EYE_RY * face.scale * frame.eye_ry_scale;
    [0, 1].map(|i| {
        let side = if i == 0 { -1.0 } else { 1.0 };
        let local = face.mid + Vec2::new(side * face.half_gap * face.scale, 0.0).rotate(face.twist);
        let (center, rx, ry, tilt) = project_eye(
            local,
            base_rx * rx_mult[i],
            base_ry * ry_mult[i],
            face.slant,
            frame,
        );
        Eye {
            center,
            rx,
            ry,
            lid: frame.lid.clamp(0.0, 1.0),
            expression: frame.expression,
            tilt: tilt + tilts[i],
            ball: face.ball,
        }
    })
}

fn build_shades(spec: &ShapeSpec, face: &Face, frame: &MotionFrame) -> Shades {
    let (_, ry_mult, _) = expression_tuning(frame.expression);
    let lid = frame.lid.clamp(0.0, 1.0);
    let open = (0.5
        * (ry_mult[0] + ry_mult[1])
        * (1.0 - SHADES_LID_SQUASH * lid)
        * (1.0 + SHADES_GROW * (frame.eye_ry_scale - 1.0)))
        .clamp(SHADES_OPEN.0, SHADES_OPEN.1);
    let lenses = shades::lenses(face.half_gap, open);
    let origin = face.mid.lerp(CENTER, SHADES_PULL);
    let local = |p: Vec2, fit: f32| origin + (p * (face.scale * fit)).rotate(face.twist);
    let fits = |fit: f32| {
        controls(&lenses).all(|p| contains(&spec.ring, local(p, fit * SHADES_FIT_MARGIN)))
    };
    let fit = if fits(1.0) {
        1.0
    } else {
        (0..SHADES_FIT_STEPS)
            .fold((SHADES_MIN_FIT, 1.0), |(lo, hi), _| {
                let mid = 0.5 * (lo + hi);
                if fits(mid) { (mid, hi) } else { (lo, mid) }
            })
            .0
    };
    let centre = project(origin, frame);
    let put = |outline: &Outline| {
        mapped(outline, |p| {
            face.ball
                .wrap(centre, project(local(p, fit), frame) - centre)
        })
    };
    Shades {
        lenses: put(&lenses),
        glint: (open >= GLINT_MIN_OPEN).then(|| put(&shades::glint(face.half_gap))),
    }
}

fn project_eye(
    local: Vec2,
    rx: f32,
    ry: f32,
    slant: f32,
    frame: &MotionFrame,
) -> (Vec2, f32, f32, f32) {
    let axis = |dir: Vec2| {
        let d = dir.rotate(slant) * JACOBIAN_STEP;
        (project(local + d, frame) - project(local - d, frame)) * (0.5 / JACOBIAN_STEP)
    };
    let ex = axis(Vec2::new(1.0, 0.0)) * rx;
    let ey = axis(Vec2::new(0.0, 1.0)) * ry;
    let height = ey.length().max(1e-6);
    (
        project(local, frame),
        ex.cross(ey).abs() / height,
        height,
        (-ey.x).atan2(ey.y),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ball::Ball;
    use crate::motion::{IDLE_CYCLE_MIN, IDLE_CYCLE_SPAN};
    use crate::shape::signed_area;
    use crate::spring::{CriticallyDampedSpring, GAZE_EASE_SECS};
    use crate::texture::marks;
    use crate::types::{Color, Extras, Look, Shape, Texture, Theme};

    const SAMPLE_RATE_HZ: usize = 60;
    const DURATION_SECS: usize = 10;
    const TOTAL_STEPS: usize = SAMPLE_RATE_HZ * DURATION_SECS;
    const MAX_STEP_EPSILON: f32 = 0.035;

    fn sample_outline_polygon(outline: &Outline, steps_per_cubic: usize) -> Vec<Vec2> {
        let mut pts = Vec::with_capacity(outline.segments.len() * steps_per_cubic);
        let mut from = outline.start;
        for seg in &outline.segments {
            for s in 0..steps_per_cubic {
                let u = (s as f32) / (steps_per_cubic as f32);
                pts.push(eval_cubic(from, seg.c1, seg.c2, seg.to, u));
            }
            from = seg.to;
        }
        pts
    }

    fn eval_cubic(p0: Vec2, c1: Vec2, c2: Vec2, p1: Vec2, t: f32) -> Vec2 {
        let omt = 1.0 - t;
        let a = omt * omt * omt;
        let b = 3.0 * omt * omt * t;
        let c = 3.0 * omt * t * t;
        let d = t * t * t;
        Vec2::new(
            a * p0.x + b * c1.x + c * c2.x + d * p1.x,
            a * p0.y + b * c1.y + c * c2.y + d * p1.y,
        )
    }

    fn point_in_polygon(pt: Vec2, poly: &[Vec2]) -> bool {
        let mut inside = false;
        let n = poly.len();
        let mut j = n - 1;
        for i in 0..n {
            let a = poly[i];
            let b = poly[j];
            let crosses = (a.y > pt.y) != (b.y > pt.y);
            if crosses {
                let x_hit = a.x + (pt.y - a.y) * (b.x - a.x) / (b.y - a.y);
                if pt.x < x_hit {
                    inside = !inside;
                }
            }
            j = i;
        }
        inside
    }

    fn area_and_centroid(poly: &[Vec2]) -> (f32, Vec2) {
        let n = poly.len();
        let (twice, weighted) = (0..n).fold((0.0, Vec2::ZERO), |(a, c), i| {
            let (p, q) = (poly[i], poly[(i + 1) % n]);
            let w = p.cross(q);
            (a + w, c + (p + q) * w)
        });
        (twice * 0.5, weighted * (1.0 / (3.0 * twice)))
    }

    fn convex_hull_area(poly: &[Vec2]) -> f32 {
        let mut pts = poly.to_vec();
        pts.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
        let mut hull: Vec<Vec2> = Vec::new();
        for pass in [pts.clone(), pts.into_iter().rev().collect()] {
            let floor = hull.len();
            for p in pass {
                while hull.len() >= floor + 2
                    && (hull[hull.len() - 1] - hull[hull.len() - 2]).cross(p - hull[hull.len() - 2])
                        <= 0.0
                {
                    hull.pop();
                }
                hull.push(p);
            }
            hull.pop();
        }
        signed_area(&hull).abs()
    }

    fn overlap(a: &[Vec2], b: &[Vec2]) -> f32 {
        const GRID: usize = 120;
        let cells = (0..GRID * GRID).map(|i| {
            let p = Vec2::new(
                ((i % GRID) as f32 + 0.5) / GRID as f32,
                ((i / GRID) as f32 + 0.5) / GRID as f32,
            );
            (point_in_polygon(p, a), point_in_polygon(p, b))
        });
        let (both, either) = cells.fold((0, 0), |(both, either), (x, y)| {
            (both + usize::from(x && y), either + usize::from(x || y))
        });
        both as f32 / either as f32
    }

    fn pill_area(eye: &Eye) -> f32 {
        let r = eye.rx.min(eye.ry);
        4.0 * eye.rx * eye.ry - (4.0 - PI) * r * r
    }

    struct Face {
        eye_frac: f32,
        eye_aspect: f32,
        eye_dist: f32,
        line_deg: f32,
        offset: Vec2,
    }

    fn face(pose: &Pose) -> Face {
        let (area, center) = area_and_centroid(&sample_outline_polygon(&pose.body, 8));
        let size = area.sqrt();
        let [left, right] = pose.eyes;
        let span = right.center - left.center;
        Face {
            eye_frac: (pill_area(&left) + pill_area(&right)) / area,
            eye_aspect: (left.ry / left.rx + right.ry / right.rx) * 0.5,
            eye_dist: span.length() / size,
            line_deg: (-span.y).atan2(span.x).to_degrees(),
            offset: ((left.center + right.center) * 0.5 - center) * (1.0 / size),
        }
    }

    fn inside_unit_box(p: Vec2) -> bool {
        p.x.is_finite()
            && p.y.is_finite()
            && (0.0..=1.0).contains(&p.x)
            && (0.0..=1.0).contains(&p.y)
    }

    fn dist(a: Vec2, b: Vec2) -> f32 {
        (a.x - b.x).hypot(a.y - b.y)
    }

    fn assert_pose_valid(cur: &Pose, shape: Shape, state: State, t: f32) {
        assert!(!cur.body.segments.is_empty());
        assert_eq!(cur.body.segments.last().unwrap().to, cur.body.start);
        assert!(inside_unit_box(cur.body.start));
        assert!(cur.pitch_deg.is_finite() && cur.yaw_deg.is_finite());
        for seg in &cur.body.segments {
            assert!(inside_unit_box(seg.c1), "{shape:?} {state:?} t={t}");
            assert!(inside_unit_box(seg.c2), "{shape:?} {state:?} t={t}");
            assert!(inside_unit_box(seg.to), "{shape:?} {state:?} t={t}");
        }
        let poly = sample_outline_polygon(&cur.body, 6);
        assert!(signed_area(&poly) > 0.0, "{shape:?} {state:?} winding");
        for eye in &cur.eyes {
            assert!(
                point_in_polygon(eye.center, &poly),
                "eye outside {shape:?} {state:?} t={t}: {:?}",
                eye.center
            );
            assert!(eye.rx.is_finite() && eye.ry.is_finite() && eye.tilt.is_finite());
            assert!((0.0..=1.0).contains(&eye.lid));
        }
    }

    fn assert_pose_continuous(prev: &Pose, cur: &Pose, shape: Shape, state: State, t: f32) {
        assert!(
            dist(prev.body.start, cur.body.start) <= MAX_STEP_EPSILON,
            "start jump {shape:?} {state:?} t={t}"
        );
        for (a, b) in prev.body.segments.iter().zip(cur.body.segments.iter()) {
            assert!(
                dist(a.c1, b.c1) <= MAX_STEP_EPSILON,
                "c1 jump {shape:?} {state:?} t={t}"
            );
            assert!(
                dist(a.c2, b.c2) <= MAX_STEP_EPSILON,
                "c2 jump {shape:?} {state:?} t={t}"
            );
            assert!(
                dist(a.to, b.to) <= MAX_STEP_EPSILON,
                "to jump {shape:?} {state:?} t={t}"
            );
        }
        for (a, b) in prev.eyes.iter().zip(cur.eyes.iter()) {
            assert!(
                dist(a.center, b.center) <= MAX_STEP_EPSILON,
                "eye jump {shape:?} {state:?} t={t}"
            );
        }
    }

    #[test]
    fn shape_picker_order_and_string_roundtrips() {
        let expected_picker = [
            "blob", "cloud", "square", "sparkle", "clover", "heart", "flower", "teardrop",
            "tablet", "wedge", "house", "star", "hex",
        ];
        let actual_picker: Vec<&str> = Shape::PICKER.iter().map(|s| s.as_str()).collect();
        assert_eq!(actual_picker, expected_picker);
        assert_eq!(Shape::ALL.len(), 25);
        for shape in Shape::ALL {
            assert_eq!(Shape::parse(shape.as_str()), Some(shape));
        }
        assert_eq!(Shape::parse("nonexistent"), None);
        assert_eq!(Shape::parse("BLOB"), None);
    }

    #[test]
    fn color_string_roundtrips_and_auto_pool() {
        let expected_names = [
            "black", "brown", "red", "orange", "yellow", "lemon", "green", "cyan", "blue",
            "violet", "magenta", "gray",
        ];
        let actual_names: Vec<&str> = Color::ALL.iter().map(|c| c.as_str()).collect();
        assert_eq!(actual_names, expected_names);
        for color in Color::ALL {
            assert_eq!(Color::parse(color.as_str()), Some(color));
        }
        assert_eq!(Color::parse("gold"), None);
        assert!(!Color::DEFAULT_POOL.contains(&Color::Black));
        assert!(!Color::DEFAULT_POOL.contains(&Color::Lemon));
        assert_eq!(Color::DEFAULT_POOL.len(), 10);
    }

    #[test]
    fn colors_are_flat_fills_sampled_from_the_reference() {
        let dark = [
            (Color::Black, [0xFF, 0xFF, 0xFF]),
            (Color::Brown, [0xA1, 0x6C, 0x39]),
            (Color::Red, [0xFC, 0x2D, 0x3E]),
            (Color::Orange, [0xFA, 0x67, 0x10]),
            (Color::Yellow, [0xF7, 0x94, 0x10]),
            (Color::Lemon, [0xFF, 0xD4, 0x00]),
            (Color::Green, [0x14, 0xC3, 0x70]),
            (Color::Cyan, [0x15, 0xB8, 0xA4]),
            (Color::Blue, [0x17, 0x84, 0xFC]),
            (Color::Violet, [0x91, 0x5B, 0xFC]),
            (Color::Magenta, [0xFB, 0x33, 0x99]),
            (Color::Gray, [0x77, 0x77, 0x77]),
        ];
        for (color, fill) in dark {
            assert_eq!(color.fill(Theme::Dark), fill, "{color:?}");
            let expected_light = if color == Color::Black {
                [0x14, 0x14, 0x14]
            } else {
                fill
            };
            assert_eq!(color.fill(Theme::Light), expected_light, "{color:?}");
            assert_eq!(color.rgb(), expected_light, "{color:?}");
            for theme in [Theme::Light, Theme::Dark] {
                let palette = color.palette(theme);
                assert_eq!(
                    palette.gradient_start, palette.gradient_end,
                    "{color:?} {theme:?}"
                );
                assert_eq!(
                    palette.gradient_start,
                    color.fill(theme),
                    "{color:?} {theme:?}"
                );
            }
        }
    }

    #[test]
    fn attending_turns_upright_over_350_ms_with_centred_larger_eyes() {
        let id = Identity {
            extras: Extras::default(),
            shape: Shape::Clover,
            color: Color::Magenta,
            seed: 5,
        };
        let mut rig = AvatarRig::new(id);
        let rest = rig.pose();
        let rest_tilt = rest.eyes[0].tilt;
        assert!(
            rest_tilt < -0.2,
            "rest pose leans counter-clockwise: {rest_tilt}"
        );
        rig.set_attending(true);
        let mut prev = rest_tilt;
        for step in 1..=42 {
            rig.advance(1.0 / 120.0);
            let tilt = rig.pose().eyes[0].tilt;
            assert!(tilt >= prev - 1e-4 && tilt <= 1e-3, "{prev} -> {tilt}");
            if step == 18 {
                let turned = 1.0 - tilt / rest_tilt;
                assert!(
                    (0.7..=0.8).contains(&turned),
                    "turn at 150 ms reached {turned} of the way"
                );
            }
            prev = tilt;
        }
        assert!(prev.abs() < 0.03, "upright after 0.35 s, got {prev}");
        let attended = rig.pose();
        let look = face(&attended);
        assert!(
            look.line_deg.abs() < 1.0 && look.offset.x.abs() < 0.03,
            "eyes centred: {:?}",
            look.offset
        );
        let grown = look.eye_frac / face(&rest).eye_frac;
        assert!(
            (1.15..=1.4).contains(&grown),
            "attending eyes grow {grown} times in area"
        );
        rig.set_attending(false);
        for _ in 0..18 {
            rig.advance(1.0 / 120.0);
        }
        let back = rig.pose().eyes[0].tilt / rest_tilt;
        assert!(
            (0.85..=1.05).contains(&back),
            "leaving is {back} of the way back at 150 ms"
        );
    }

    #[test]
    fn state_and_expression_string_roundtrips() {
        for state in State::ALL {
            assert_eq!(State::parse(state.as_str()), Some(state));
        }
        assert_eq!(State::parse("unknown"), None);
        for expr in EyeExpression::ALL {
            assert_eq!(EyeExpression::parse(expr.as_str()), Some(expr));
        }
        assert_eq!(EyeExpression::parse("unknown"), None);
    }

    #[test]
    fn look_from_id_is_deterministic_uses_pools_and_maps_desktop_shapes() {
        let valid_desktop = [
            "circle", "blob", "squircle", "pill", "triangle", "hexagon", "cloud", "drop",
        ];
        let mut seen_shapes = std::collections::HashSet::new();
        let mut seen_colors = std::collections::HashSet::new();
        for i in 0..500 {
            let id = format!("agent-{i}");
            let first = Look::from_id(&id);
            let second = Look::from_id(&id);
            assert_eq!(first, second);
            assert!(Shape::PICKER.contains(&first.shape));
            assert!(Color::ROSTER.contains(&first.color));
            assert_ne!(first.color, Color::Black);
            assert!(valid_desktop.contains(&first.nearest_desktop_shape()));
            seen_shapes.insert(first.shape);
            seen_colors.insert(first.color);
        }
        assert_eq!(seen_shapes.len(), Shape::PICKER.len());
        assert_eq!(seen_colors.len(), Color::ROSTER.len());

        let pinned = Look::from_id("hermes-default-bot");
        assert_eq!(pinned, Look::from_id("hermes-default-bot"));

        for shape in Shape::ALL {
            assert!(valid_desktop.contains(&shape.nearest_desktop_shape()));
        }
    }

    #[test]
    fn identity_from_name_follows_look_from_id_and_keeps_black_for_the_main_bot() {
        for i in 0..1000 {
            let name = format!("bot-profile-{i}");
            let identity = Identity::from_name(&name);
            assert_eq!(identity, Identity::from_name(&name));
            assert_eq!(identity.look(), Look::from_id(&name));
            assert_ne!(identity.color, Color::Black);
        }
        let main = Identity::from_name("default");
        assert_eq!((main.shape, main.color), (Shape::Blob, Color::Black));
        assert_eq!(Look::from_id("default"), main.look());
    }

    #[test]
    fn still_is_deterministic_and_open() {
        for &shape in &Shape::ALL {
            let id = Identity {
                extras: Extras::default(),
                shape,
                color: Color::Blue,
                seed: 42,
            };
            let a = still(id);
            let b = still(id);
            assert_eq!(a, b);
            assert_eq!(a.eyes[0].lid, 0.0);
            assert_eq!(a.eyes[1].lid, 0.0);
            assert_eq!(a.eyes[0].expression, EyeExpression::Neutral);
            assert_pose_valid(&a, shape, State::Idle, 0.0);
        }
    }

    #[test]
    fn all_states_finite_and_valid_over_60_seconds() {
        let id = Identity {
            extras: Extras::default(),
            shape: Shape::Blob,
            color: Color::Cyan,
            seed: 0x0123_4567_89ab_cdef,
        };
        for &state in &State::ALL {
            for step in 0..=600 {
                let t = (step as f32) * 0.1;
                let cur = pose(id, state, t);
                assert_pose_valid(&cur, id.shape, state, t);
            }
        }
    }

    #[test]
    fn all_shapes_states_and_times_are_closed_bounded_cw_and_hold_eyes() {
        for &shape in &Shape::ALL {
            let id = Identity {
                extras: Extras::default(),
                shape,
                color: Color::Violet,
                seed: 0x1234_5678_9abc_def0,
            };
            for &state in &State::ALL {
                let mut prev: Option<Pose> = None;
                for step in 0..=TOTAL_STEPS {
                    let t = (step as f32) / (SAMPLE_RATE_HZ as f32);
                    let cur = pose(id, state, t);
                    assert_pose_valid(&cur, shape, state, t);
                    if let Some(p) = &prev {
                        assert_pose_continuous(p, &cur, shape, state, t);
                    }
                    prev = Some(cur);
                }
            }
        }
    }

    fn dressed(shape: Shape, shades: bool, texture: Texture) -> Identity {
        Identity {
            shape,
            color: Color::Violet,
            extras: Extras {
                shades,
                wings: true,
                horns: true,
                texture,
            },
            seed: 0x51ed_270b,
        }
    }

    #[test]
    fn extras_round_trip_through_their_names_and_skip_unknown_ones() {
        let all = Extras {
            shades: true,
            wings: true,
            horns: true,
            texture: Texture::Halftone,
        };
        assert_eq!(all.names(), ["shades", "wings", "horns", "halftone"]);
        assert_eq!(Extras::from_names(all.names()), all);
        assert!(Extras::default().names().is_empty());
        assert_eq!(
            Extras::from_names(["halo", "halftone", "wings"]),
            Extras {
                wings: true,
                texture: Texture::Halftone,
                ..Extras::default()
            }
        );
        for texture in Texture::ALL {
            assert_eq!(Texture::parse(texture.as_str()), Some(texture));
        }
    }

    #[test]
    fn parts_wind_with_the_body_and_shades_cut_a_hole_inside_it() {
        for &shape in &Shape::PICKER {
            let id = dressed(shape, true, Texture::Flat);
            for &state in &State::ALL {
                for step in 0..=(4 * SAMPLE_RATE_HZ) {
                    let t = (step as f32) / (SAMPLE_RATE_HZ as f32);
                    let cur = pose(id, state, t);
                    let body = sample_outline_polygon(&cur.body, 6);
                    assert_eq!(cur.parts.len(), 8, "{shape:?} {state:?} t={t}");
                    for part in &cur.parts {
                        assert_eq!(part.segments.last().unwrap().to, part.start);
                        let area = signed_area(&sample_outline_polygon(part, 6));
                        assert!(area > 0.0, "{shape:?} {state:?} t={t} part winding");
                    }
                    let shades = cur.shades.as_ref().expect("shades were asked for");
                    let lenses = sample_outline_polygon(&shades.lenses, 6);
                    assert!(
                        signed_area(&lenses) < 0.0,
                        "{shape:?} {state:?} hole winding"
                    );
                    assert!(
                        lenses.iter().all(|&p| point_in_polygon(p, &body)),
                        "{shape:?} {state:?} t={t} shades leave the body"
                    );
                    if let Some(glint) = &shades.glint {
                        assert!(signed_area(&sample_outline_polygon(glint, 6)) > 0.0);
                    }
                }
            }
        }
        let plain = still(Identity::from_name("plain"));
        assert!(plain.parts.is_empty() && plain.shades.is_none());
        assert_eq!(plain.texture, Texture::Flat);
    }

    #[test]
    fn marks_stay_on_the_body_off_the_face_and_thicken_toward_the_lower_right() {
        let cell = 1.0 / 26.0;
        let area = |m: &crate::texture::Mark| (m.max.x - m.min.x) * (m.max.y - m.min.y);
        for texture in [Texture::Halftone] {
            for &shape in &Shape::PICKER {
                for shades in [false, true] {
                    let cur = pose(dressed(shape, shades, texture), State::Working, 0.9);
                    let body = sample_outline_polygon(&cur.body, 6);
                    let lenses = cur
                        .shades
                        .as_ref()
                        .map(|s| sample_outline_polygon(&s.lenses, 6));
                    let found = marks(&cur, cell);
                    assert!(!found.is_empty(), "{shape:?} {texture:?} has no marks");
                    let (_, centre) = area_and_centroid(&body);
                    let mut heavy = 0.0;
                    let mut light = 0.0;
                    for m in &found {
                        let corners = [
                            m.min,
                            Vec2::new(m.max.x, m.min.y),
                            m.max,
                            Vec2::new(m.min.x, m.max.y),
                        ];
                        for p in corners {
                            assert!(point_in_polygon(p, &body), "{shape:?} mark off the body");
                            match &lenses {
                                Some(hole) => assert!(!point_in_polygon(p, hole)),
                                None => assert!(cur.eyes.iter().all(|eye| {
                                    let d = (p - eye.center).rotate(-eye.tilt);
                                    d.x.abs() > eye.rx || d.y.abs() > eye.ry
                                })),
                            }
                        }
                        let mid = (m.min + m.max) * 0.5 - centre;
                        if mid.x + mid.y > 0.0 {
                            heavy += area(m);
                        } else {
                            light += area(m);
                        }
                    }
                    assert!(heavy > 2.0 * light, "{shape:?} {texture:?} {heavy} {light}");
                }
            }
        }
        assert!(marks(&still(Identity::from_name("plain")), cell).is_empty());
    }

    #[test]
    fn eyes_sit_on_a_ball_and_narrow_toward_its_edge() {
        let span = |eye: &Eye| {
            let half = Vec2::new(eye.rx, 0.0);
            dist(eye.at(half), eye.at(half * -1.0))
        };
        let rest = still(Identity {
            shape: Shape::Blob,
            ..Identity::from_name("blob-at-rest")
        });
        let [near, far] = rest.eyes;
        assert!(far.squeeze() < near.squeeze() - 0.15, "{near:?} {far:?}");
        assert!(
            span(&far) < 0.8 * 2.0 * far.rx,
            "the far eye keeps its flat width"
        );
        assert!(
            span(&near) > 0.9 * 2.0 * near.rx,
            "the near eye lost its width"
        );
        for &shape in &Shape::PICKER {
            for &state in &State::ALL {
                for step in 0..=(2 * SAMPLE_RATE_HZ) {
                    let t = (step as f32) / (SAMPLE_RATE_HZ as f32);
                    let cur = pose(
                        Identity {
                            shape,
                            ..Identity::from_name("x")
                        },
                        state,
                        t,
                    );
                    for eye in &cur.eyes {
                        assert!(dist(eye.at(Vec2::ZERO), eye.center) < 1e-3);
                        for corner in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                            let p = eye.at(Vec2::new(corner.0 * eye.rx, corner.1 * eye.ry));
                            assert!(p.x.is_finite() && p.y.is_finite());
                            assert!(
                                dist(p, eye.ball.center) <= eye.ball.radius * 1.001,
                                "{shape:?} {state:?} t={t}: an eye corner leaves the ball"
                            );
                        }
                    }
                }
            }
        }
        let front = Ball {
            center: Vec2::new(0.5, 0.5),
            radius: 0.37,
        };
        let offset = Vec2::new(0.03, -0.02);
        assert_eq!(front.wrap(front.center, offset), front.center + offset);
    }

    #[test]
    fn critically_damped_spring_settles_monotonically_without_overshoot() {
        for &(start, target) in &[(0.0_f32, 1.0_f32), (1.0, -0.5), (-2.0, 3.0)] {
            let mut spring = CriticallyDampedSpring::new(start);
            let mut prev = start;
            let increasing = target > start;
            for _ in 0..180 {
                let cur = spring.step(target, 1.0 / 120.0, SPRING_OMEGA);
                if increasing {
                    assert!(cur >= prev - 1e-6 && cur <= target + 1e-6);
                } else {
                    assert!(cur <= prev + 1e-6 && cur >= target - 1e-6);
                }
                prev = cur;
            }
            assert!(spring.is_settled(target));
            assert_eq!(spring.value(), target);
        }
    }

    #[test]
    fn gaze_is_bounded_tilts_body_shifts_eyes_and_eases_over_half_second() {
        let id = Identity {
            extras: Extras::default(),
            shape: Shape::Square,
            color: Color::Blue,
            seed: 7,
        };
        let neutral = pose_with_gaze(id, State::Idle, 0.0, None);
        let right = pose_with_gaze(id, State::Idle, 0.0, Some(Vec2::new(2.0, 0.0)));
        let up = pose_with_gaze(id, State::Idle, 0.0, Some(Vec2::new(0.0, -2.0)));
        let extreme = pose_with_gaze(id, State::Idle, 0.0, Some(Vec2::new(1000.0, -1000.0)));

        assert!(right.yaw_deg > 20.0 && right.yaw_deg <= MAX_YAW_DEG + 1e-3);
        assert!(up.pitch_deg > 15.0 && up.pitch_deg <= MAX_PITCH_DEG + 1e-3);
        assert!(extreme.yaw_deg <= MAX_YAW_DEG + 1e-3);
        assert!(extreme.pitch_deg <= MAX_PITCH_DEG + 1e-3);
        assert!(right.eyes[0].center.x > neutral.eyes[0].center.x);
        assert!(up.eyes[0].center.y < neutral.eyes[0].center.y);
        assert_pose_valid(&extreme, id.shape, State::Idle, 0.0);

        for &shape in &Shape::ALL {
            let sid = Identity {
                extras: Extras::default(),
                shape,
                color: Color::Orange,
                seed: 19,
            };
            let p = pose_with_gaze(sid, State::Idle, 0.0, Some(Vec2::new(50.0, 50.0)));
            assert_pose_valid(&p, shape, State::Idle, 0.0);
        }

        let mut rig = AvatarRig::new(id);
        rig.set_attending(true);
        for _ in 0..120 {
            rig.advance(1.0 / 60.0);
        }
        assert!(rig.pose().yaw_deg.abs() < 0.05);
        rig.set_gaze(Some(Vec2::new(2.0, 0.0)));
        assert!(rig.is_animating());
        rig.advance(GAZE_EASE_SECS * 0.5);
        let mid_yaw = rig.pose().yaw_deg;
        assert!(mid_yaw > 5.0 && mid_yaw < MAX_YAW_DEG - 5.0);
        rig.advance(GAZE_EASE_SECS * 0.5);
        assert!((rig.pose().yaw_deg - MAX_YAW_DEG).abs() < 0.05);
    }

    #[test]
    fn pokes_animate_for_exact_durations_and_stay_valid() {
        assert_eq!(Poke::Spin.duration(), 0.90);
        assert_eq!(Poke::Bounce.duration(), 0.62);
        assert_eq!(Poke::Nod.duration(), 0.50);

        let id = Identity {
            extras: Extras::default(),
            shape: Shape::Cloud,
            color: Color::Green,
            seed: 99,
        };
        let rest = pose(id, State::Idle, 0.0);

        let spin_mid = pose_with_poke(id, State::Idle, 0.0, None, Some((Poke::Spin, 0.45)));
        assert_ne!(spin_mid.body.start, rest.body.start);
        assert_pose_valid(&spin_mid, id.shape, State::Idle, 0.45);

        let bounce_air = pose_with_poke(id, State::Idle, 0.0, None, Some((Poke::Bounce, 0.28)));
        assert!(bounce_air.eyes[0].center.y < rest.eyes[0].center.y);
        assert_pose_valid(&bounce_air, id.shape, State::Idle, 0.28);

        let nod_mid = pose_with_poke(id, State::Idle, 0.0, None, Some((Poke::Nod, 0.25)));
        assert!((nod_mid.pitch_deg - rest.pitch_deg + 16.0).abs() < 0.05);
        assert_pose_valid(&nod_mid, id.shape, State::Idle, 0.25);

        for poke in [Poke::Spin, Poke::Bounce, Poke::Nod] {
            let mut rig = AvatarRig::new(id);
            rig.trigger_poke(poke);
            assert!(rig.is_animating());
            let steps = ((poke.duration() * 60.0).ceil() as usize) + 2;
            for _ in 0..steps {
                rig.advance(1.0 / 60.0);
                assert_pose_valid(&rig.pose(), id.shape, State::Idle, rig.clock());
            }
        }
    }

    #[test]
    fn idle_between_blinks_is_static_and_reports_wakeup() {
        let id = Identity {
            extras: Extras::default(),
            shape: Shape::Heart,
            color: Color::Magenta,
            seed: 123,
        };
        let mut rig = AvatarRig::new(id);
        let first_wait = rig.next_wakeup_secs().unwrap();
        if first_wait == 0.0 {
            rig.advance(0.30);
        }
        assert!(!rig.is_animating());
        let wait = rig.next_wakeup_secs().unwrap();
        assert!(wait > 0.1 && wait <= IDLE_CYCLE_MIN + IDLE_CYCLE_SPAN + 2.0);
        let pose_a = rig.pose();
        rig.advance(wait * 0.5);
        assert!(!rig.is_animating());
        assert_eq!(rig.pose(), pose_a);
        rig.advance(wait * 0.5 + 0.05);
        assert!(rig.is_animating());
        assert!(rig.pose().eyes[0].lid > 0.0);
    }

    #[test]
    fn picker_shapes_rest_leaning_with_eyes_up_and_to_the_right() {
        for &shape in &Shape::PICKER {
            let id = Identity {
                extras: Extras::default(),
                shape,
                color: Color::Lemon,
                seed: 0,
            };
            let rest = still(id);
            let look = face(&rest);
            assert!(
                (10.0..=30.0).contains(&look.line_deg),
                "{shape:?} eye line {}",
                look.line_deg
            );
            assert!(
                look.offset.x >= 0.06 && look.offset.y <= 0.03,
                "{shape:?} face {:?}",
                look.offset
            );
            for eye in rest.eyes {
                assert!(
                    (-0.7..=-0.25).contains(&eye.tilt),
                    "{shape:?} pill tilt {}",
                    eye.tilt
                );
            }
            if shape == Shape::Blob {
                continue;
            }
            let roll = shape_spec(shape).character.rest_roll_deg.to_radians();
            let upright = build_pose(
                id,
                &MotionFrame {
                    roll,
                    ..MotionFrame::REST
                },
                Vec2::ZERO,
            );
            let shared = overlap(
                &sample_outline_polygon(&rest.body, 8),
                &sample_outline_polygon(&upright.body, 8),
            );
            assert!(
                shared <= 0.97,
                "{shape:?} rest body must lean, overlap with upright {shared}"
            );
        }
    }

    #[test]
    fn rest_pose_ink_is_centred_in_its_box_at_every_size() {
        for &shape in &Shape::ALL {
            let id = Identity {
                extras: Extras::default(),
                shape,
                color: Color::Lemon,
                seed: 0,
            };
            let ink = sample_outline_polygon(&still(id).body, 16);
            let (lo, hi) = ink.iter().fold((CENTER, CENTER), |(lo, hi), p| {
                (
                    Vec2::new(lo.x.min(p.x), lo.y.min(p.y)),
                    Vec2::new(hi.x.max(p.x), hi.y.max(p.y)),
                )
            });
            for size in [36.0, 40.0, 60.0, 112.0] {
                let off = ((lo + hi) * 0.5 - CENTER) * (size * BLEED);
                assert!(
                    off.x.abs() <= 0.5 && off.y.abs() <= 0.5,
                    "{shape:?} rest ink is {off:?} px off centre at {size} px"
                );
            }
        }
    }

    #[test]
    fn picker_eyes_stay_in_the_measured_band() {
        for &shape in &Shape::PICKER {
            let id = Identity {
                extras: Extras::default(),
                shape,
                color: Color::Lemon,
                seed: 0,
            };
            let rest = face(&still(id));
            assert!(
                (0.04..=0.09).contains(&rest.eye_frac),
                "{shape:?} eye area {}",
                rest.eye_frac
            );
            assert!(
                (2.2..=3.0).contains(&rest.eye_aspect),
                "{shape:?} eye aspect {}",
                rest.eye_aspect
            );
            assert!(
                (0.2..=0.36).contains(&rest.eye_dist),
                "{shape:?} eye spacing {}",
                rest.eye_dist
            );
            let front = face(&facing(id));
            assert!(
                front.line_deg.abs() < 0.5,
                "{shape:?} facing eye line {}",
                front.line_deg
            );
            assert!(
                (0.055..=0.11).contains(&front.eye_frac),
                "{shape:?} facing eye area {}",
                front.eye_frac
            );
        }
    }

    #[test]
    fn picker_shapes_keep_a_solidity_floor() {
        for &shape in &Shape::PICKER {
            let id = Identity {
                extras: Extras::default(),
                shape,
                color: Color::Lemon,
                seed: 0,
            };
            let poly = sample_outline_polygon(&facing(id).body, 8);
            let solidity = signed_area(&poly) / convex_hull_area(&poly);
            assert!(solidity >= 0.82, "{shape:?} solidity {solidity}");
        }
    }

    #[test]
    fn working_rocks_side_to_side_with_tall_open_eyes() {
        let id = Identity {
            extras: Extras::default(),
            shape: Shape::Star,
            color: Color::Lemon,
            seed: 3,
        };
        let rest = face(&still(id)).eye_frac;
        let mut rig = AvatarRig::new(id);
        rig.set_state(State::Working);
        let (mut low, mut high) = (f32::MAX, f32::MIN);
        for step in 0..480 {
            rig.advance(1.0 / 60.0);
            assert!(rig.is_animating());
            let pose = rig.pose();
            if step < 30 || pose.eyes[0].lid > 0.0 {
                continue;
            }
            let look = face(&pose);
            low = low.min(look.line_deg);
            high = high.max(look.line_deg);
            assert!(
                look.eye_frac >= 2.0 * rest,
                "eyes {} vs rest {rest}",
                look.eye_frac
            );
        }
        assert!(
            high - low >= 20.0,
            "working rock spans {low}..{high} degrees"
        );
    }

    fn eye_shift(rig: &AvatarRig) -> Vec2 {
        let pose = rig.pose();
        let (_, body) = area_and_centroid(&sample_outline_polygon(&pose.body, 8));
        ((pose.eyes[0].center + pose.eyes[1].center) * 0.5 - body) * BLEED
    }

    fn eye_progress(rig: &mut AvatarRig) -> Vec<f32> {
        let from = eye_shift(rig).x;
        let curve: Vec<f32> = (0..72)
            .map(|_| {
                rig.advance(1.0 / 120.0);
                eye_shift(rig).x
            })
            .collect();
        let to = curve[71];
        curve.iter().map(|x| (x - from) / (to - from)).collect()
    }

    #[test]
    fn attending_eyes_ease_in_and_across_over_350_ms_and_leave_within_150_ms() {
        let id = Identity {
            extras: Extras::default(),
            shape: Shape::Blob,
            color: Color::Black,
            seed: 9,
        };
        let mut rig = AvatarRig::new(id);
        rig.set_pointer(Vec2::new(-0.3, 0.0));
        rig.set_attending(true);
        let enter = eye_progress(&mut rig);
        rig.set_pointer(Vec2::new(0.3, 0.0));
        let jump = eye_progress(&mut rig);
        rig.set_attending(false);
        let leave = eye_progress(&mut rig);
        for (name, curve, overshoot) in [("enter", &enter, 0.01), ("gaze jump", &jump, 0.05)] {
            assert!(
                (0.7..=0.8).contains(&curve[17]),
                "{name} is {} of the way at 150 ms",
                curve[17]
            );
            assert!(
                curve.iter().all(|p| *p <= 1.0 + overshoot),
                "{name} overshoots"
            );
            assert!(
                curve[41..].iter().all(|p| (p - 1.0).abs() <= 0.02),
                "{name} still moving after 350 ms"
            );
        }
        assert!(
            leave[17..].iter().all(|p| (p - 1.0).abs() <= 0.05),
            "leaving still moving after 150 ms"
        );
    }

    #[test]
    fn pointer_gaze_is_centred_symmetric_and_saturates() {
        assert_eq!(pointer_gaze(Vec2::ZERO), Vec2::ZERO);
        let mut prev = 0.0;
        for step in 1..=40 {
            let d = step as f32 * 0.05;
            let gaze = pointer_gaze(Vec2::new(d, -d));
            assert_eq!(pointer_gaze(Vec2::new(-d, d)), gaze * -1.0);
            assert!(gaze.x > prev && gaze.x <= POINTER_GAZE_LIMIT);
            assert_eq!(gaze.y, -gaze.x);
            prev = gaze.x;
        }
        assert!(prev > 0.99 * POINTER_GAZE_LIMIT, "saturates at {prev}");
    }

    #[test]
    fn attending_eyes_follow_the_pointer_like_the_reference() {
        let id = Identity {
            extras: Extras::default(),
            shape: Shape::Blob,
            color: Color::Black,
            seed: 9,
        };
        let mut rig = AvatarRig::new(id);
        rig.set_attending(true);
        rig.advance(0.5);
        let centre = eye_shift(&rig);
        let samples = [
            (Vec2::new(-43.5, 0.0), -6.4),
            (Vec2::new(-21.5, 0.0), -4.5),
            (Vec2::new(21.5, 0.0), 5.7),
            (Vec2::new(43.5, 0.0), 6.5),
            (Vec2::new(0.0, -32.0), -6.3),
            (Vec2::new(0.0, -11.0), -2.5),
            (Vec2::new(0.0, 10.0), 2.3),
            (Vec2::new(0.0, 31.0), 6.3),
        ];
        for (pointer_px, eye_px) in samples {
            rig.set_pointer(pointer_px * (1.0 / 56.0));
            let before = eye_shift(&rig) - centre;
            rig.advance(1.0 / 60.0);
            let first = eye_shift(&rig) - centre;
            rig.advance(0.5);
            let pose = rig.pose();
            let shift = (eye_shift(&rig) - centre) * 56.0;
            let along = if pointer_px.x == 0.0 {
                shift.y
            } else {
                shift.x
            };
            let across = if pointer_px.x == 0.0 {
                shift.x
            } else {
                shift.y
            };
            assert!(
                (along - eye_px).abs() <= 1.2,
                "{pointer_px:?}: eyes moved {along} px, Grok {eye_px}"
            );
            assert!(
                across.abs() <= 0.3,
                "{pointer_px:?}: eyes drifted {across} px across"
            );
            assert!(
                (first - before).length() * 56.0 < 0.5 * eye_px.abs(),
                "{pointer_px:?} snapped"
            );
            assert!(
                pose.eyes.iter().all(|eye| eye.tilt.abs() < 0.02),
                "eyes stay vertical"
            );
            rig.set_pointer(Vec2::ZERO);
            rig.advance(0.5);
        }
        rig.set_pointer(Vec2::new(0.9, 0.0));
        rig.advance(0.5);
        let (_, body) = area_and_centroid(&sample_outline_polygon(&rig.pose().body, 8));
        rig.set_pointer(Vec2::ZERO);
        rig.advance(0.5);
        let (_, still_body) = area_and_centroid(&sample_outline_polygon(&rig.pose().body, 8));
        let follow = (body.x - still_body.x) * BLEED * 56.0;
        assert!(
            (0.5..=1.6).contains(&follow),
            "body follows the pointer by {follow} px"
        );
    }
}
