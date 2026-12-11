use std::f32::consts::PI;

use crate::motion::{
    MotionFrame, PokeDelta, is_idle_between_blinks, next_blink_in, sample_motion, sample_poke,
    still_motion,
};
use crate::shape::base_shape;
use crate::spring::{CriticallyDampedSpring, GazeTracker, normalize_pointer_offset};
use crate::types::{Cubic, Eye, EyeExpression, Identity, Outline, Poke, Pose, State, Vec2};

pub const MAX_PITCH_DEG: f32 = 19.0;
pub const MAX_YAW_DEG: f32 = 26.0;
pub const MAX_EYE_SHIFT_X: f32 = 0.07;
pub const MAX_EYE_SHIFT_Y: f32 = 0.055;

const CENTER: f32 = 0.5;
const EYE_RX: f32 = 0.064;
const EYE_RY: f32 = 0.104;
const EYE_HALF_SPACING: f32 = 0.100;
const PERSPECTIVE_GAIN: f32 = 1.6;
const PERSPECTIVE_FOCAL: f32 = 3.15;
const SAD_TILT_RAD: f32 = 28.0 * PI / 180.0;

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
    let gaze_norm = gaze.map(normalize_pointer_offset).unwrap_or(Vec2::ZERO);
    build_pose(identity, &frame, gaze_norm)
}

pub fn still(identity: Identity) -> Pose {
    let frame = still_motion();
    build_pose(identity, &frame, Vec2::ZERO)
}

#[derive(Clone, Copy, Debug)]
struct BodySprings {
    sx: CriticallyDampedSpring,
    sy: CriticallyDampedSpring,
    tx: CriticallyDampedSpring,
    ty: CriticallyDampedSpring,
    roll: CriticallyDampedSpring,
    pitch_deg: CriticallyDampedSpring,
    yaw_deg: CriticallyDampedSpring,
    eye_rx_scale: CriticallyDampedSpring,
    eye_ry_scale: CriticallyDampedSpring,
    gaze_x: CriticallyDampedSpring,
    gaze_y: CriticallyDampedSpring,
}

impl BodySprings {
    fn from_frame(frame: &MotionFrame) -> Self {
        Self {
            sx: CriticallyDampedSpring::new(frame.sx),
            sy: CriticallyDampedSpring::new(frame.sy),
            tx: CriticallyDampedSpring::new(frame.tx),
            ty: CriticallyDampedSpring::new(frame.ty),
            roll: CriticallyDampedSpring::new(frame.roll),
            pitch_deg: CriticallyDampedSpring::new(frame.pitch_deg),
            yaw_deg: CriticallyDampedSpring::new(frame.yaw_deg),
            eye_rx_scale: CriticallyDampedSpring::new(frame.eye_rx_scale),
            eye_ry_scale: CriticallyDampedSpring::new(frame.eye_ry_scale),
            gaze_x: CriticallyDampedSpring::new(frame.gaze_x),
            gaze_y: CriticallyDampedSpring::new(frame.gaze_y),
        }
    }

    fn step(&mut self, target: &MotionFrame, dt: f32) {
        self.sx.step(target.sx, dt);
        self.sy.step(target.sy, dt);
        self.tx.step(target.tx, dt);
        self.ty.step(target.ty, dt);
        self.roll.step(target.roll, dt);
        self.pitch_deg.step(target.pitch_deg, dt);
        self.yaw_deg.step(target.yaw_deg, dt);
        self.eye_rx_scale.step(target.eye_rx_scale, dt);
        self.eye_ry_scale.step(target.eye_ry_scale, dt);
        self.gaze_x.step(target.gaze_x, dt);
        self.gaze_y.step(target.gaze_y, dt);
    }

    fn is_settled(&self, target: &MotionFrame) -> bool {
        self.sx.is_settled(target.sx)
            && self.sy.is_settled(target.sy)
            && self.tx.is_settled(target.tx)
            && self.ty.is_settled(target.ty)
            && self.roll.is_settled(target.roll)
            && self.pitch_deg.is_settled(target.pitch_deg)
            && self.yaw_deg.is_settled(target.yaw_deg)
            && self.eye_rx_scale.is_settled(target.eye_rx_scale)
            && self.eye_ry_scale.is_settled(target.eye_ry_scale)
            && self.gaze_x.is_settled(target.gaze_x)
            && self.gaze_y.is_settled(target.gaze_y)
    }

    fn frame(&self, lid: f32, expression: EyeExpression) -> MotionFrame {
        MotionFrame {
            sx: self.sx.value(),
            sy: self.sy.value(),
            tx: self.tx.value(),
            ty: self.ty.value(),
            roll: self.roll.value(),
            pitch_deg: self.pitch_deg.value(),
            yaw_deg: self.yaw_deg.value(),
            gaze_x: self.gaze_x.value(),
            gaze_y: self.gaze_y.value(),
            eye_rx_scale: self.eye_rx_scale.value(),
            eye_ry_scale: self.eye_ry_scale.value(),
            lid,
            expression,
        }
    }
}

#[derive(Clone, Debug)]
pub struct AvatarRig {
    identity: Identity,
    state: State,
    clock: f32,
    gaze: GazeTracker,
    poke: Option<(Poke, f32)>,
    springs: BodySprings,
    lid: f32,
}

impl AvatarRig {
    pub fn new(identity: Identity) -> Self {
        let initial = sample_motion(State::Idle, identity.seed, 0.0);
        Self {
            identity,
            state: State::Idle,
            clock: 0.0,
            gaze: GazeTracker::new(),
            poke: None,
            springs: BodySprings::from_frame(&initial),
            lid: initial.lid,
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

    pub fn set_identity(&mut self, identity: Identity) {
        self.identity = identity;
    }

    pub fn set_state(&mut self, state: State) {
        self.state = state;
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
        self.gaze.advance(dt);
        if let Some((kind, elapsed)) = &mut self.poke {
            *elapsed += dt;
            if *elapsed >= kind.duration() {
                self.poke = None;
            }
        }
        let target = sample_motion(self.state, self.identity.seed, self.clock);
        self.springs.step(&target, dt);
        self.lid = target.lid;
    }

    pub fn pose(&self) -> Pose {
        let mut frame = self.springs.frame(self.lid, self.current_expression());
        if let Some((kind, elapsed)) = self.poke {
            apply_poke(&mut frame, sample_poke(kind, elapsed));
        }
        build_pose(self.identity, &frame, self.gaze.current())
    }

    pub fn is_animating(&self) -> bool {
        if self.poke.is_some() || self.gaze.is_animating() {
            return true;
        }
        let target = sample_motion(self.state, self.identity.seed, self.clock);
        if !self.springs.is_settled(&target) {
            return true;
        }
        !is_idle_between_blinks(self.state, self.identity.seed, self.clock)
    }

    pub fn next_wakeup_secs(&self) -> Option<f32> {
        if self.is_animating() {
            return Some(0.0);
        }
        next_blink_in(self.state, self.identity.seed, self.clock)
    }

    fn current_expression(&self) -> EyeExpression {
        sample_motion(self.state, self.identity.seed, self.clock).expression
    }
}

fn apply_poke(frame: &mut MotionFrame, delta: PokeDelta) {
    frame.sx += delta.dsx;
    frame.sy += delta.dsy;
    frame.ty += delta.dty;
    frame.roll += delta.droll;
    frame.pitch_deg += delta.dpitch_deg;
    frame.gaze_y += delta.dgaze_y;
}

fn build_pose(identity: Identity, frame: &MotionFrame, gaze_norm: Vec2) -> Pose {
    let spec = base_shape(identity.shape);
    let mut posed = *frame;
    posed.pitch_deg = (posed.pitch_deg - gaze_norm.y * MAX_PITCH_DEG * spec.tilt_scale)
        .clamp(-MAX_PITCH_DEG, MAX_PITCH_DEG);
    posed.yaw_deg = (posed.yaw_deg + gaze_norm.x * MAX_YAW_DEG * spec.tilt_scale)
        .clamp(-MAX_YAW_DEG, MAX_YAW_DEG);
    posed.gaze_x = (posed.gaze_x + gaze_norm.x * MAX_EYE_SHIFT_X).clamp(-0.085, 0.085);
    posed.gaze_y = (posed.gaze_y + gaze_norm.y * MAX_EYE_SHIFT_Y).clamp(-0.068, 0.068);

    let body = transform_outline(&spec.outline, &posed);
    let eyes = build_eyes(spec.eye_anchor, spec.eye_scale, &posed);
    Pose {
        body,
        eyes,
        color: identity.color,
        pitch_deg: posed.pitch_deg,
        yaw_deg: posed.yaw_deg,
    }
}

fn transform_point(p: Vec2, frame: &MotionFrame) -> Vec2 {
    let dx = (p.x - CENTER) * frame.sx;
    let dy = (p.y - CENTER) * frame.sy;
    let cos_r = frame.roll.cos();
    let sin_r = frame.roll.sin();
    let x1 = dx * cos_r - dy * sin_r;
    let y1 = dx * sin_r + dy * cos_r;

    let yaw = frame.yaw_deg.to_radians();
    let pitch = frame.pitch_deg.to_radians();
    let x2 = x1 * yaw.cos();
    let z2 = -x1 * yaw.sin();
    let y3 = y1 * pitch.cos() - z2 * pitch.sin();
    let z3 = y1 * pitch.sin() + z2 * pitch.cos();
    let persp = PERSPECTIVE_FOCAL / (PERSPECTIVE_FOCAL - z3);

    Vec2::new(
        (CENTER + x2 * persp + frame.tx).clamp(0.0, 1.0),
        (CENTER + y3 * persp + frame.ty).clamp(0.0, 1.0),
    )
}

fn transform_outline(outline: &Outline, frame: &MotionFrame) -> Outline {
    let start = transform_point(outline.start, frame);
    let last_idx = outline.segments.len().saturating_sub(1);
    let segments = outline
        .segments
        .iter()
        .enumerate()
        .map(|(idx, seg)| {
            let to = if idx == last_idx {
                start
            } else {
                transform_point(seg.to, frame)
            };
            Cubic {
                c1: transform_point(seg.c1, frame),
                c2: transform_point(seg.c2, frame),
                to,
            }
        })
        .collect();
    Outline { start, segments }
}

fn expression_tuning(expression: EyeExpression) -> ([f32; 2], [f32; 2], [f32; 2]) {
    match expression {
        EyeExpression::Neutral => ([1.0, 1.0], [1.0, 1.0], [0.0, 0.0]),
        EyeExpression::Happy => ([1.14, 1.14], [0.88, 0.88], [0.0, 0.0]),
        EyeExpression::Surprised => ([1.10, 1.10], [1.18, 1.18], [0.0, 0.0]),
        EyeExpression::Inspecting => ([1.14, 0.82], [1.10, 0.80], [0.0, 0.0]),
        EyeExpression::Sad => ([1.04, 1.04], [0.96, 0.96], [SAD_TILT_RAD, -SAD_TILT_RAD]),
        EyeExpression::Sleepy => ([1.06, 1.06], [0.88, 0.88], [0.0, 0.0]),
        EyeExpression::Squinted => ([1.18, 1.18], [0.46, 0.46], [0.0, 0.0]),
        EyeExpression::Calm => ([0.96, 0.96], [0.78, 0.78], [0.0, 0.0]),
    }
}

fn build_eyes(anchor: Vec2, shape_scale: f32, frame: &MotionFrame) -> [Eye; 2] {
    let spacing = EYE_HALF_SPACING * shape_scale;
    let base_rx = EYE_RX * shape_scale * frame.eye_rx_scale;
    let base_ry = EYE_RY * shape_scale * frame.eye_ry_scale;
    let (rx_mult, ry_mult, tilts) = expression_tuning(frame.expression);
    let gaze_shift = (frame.gaze_x * PERSPECTIVE_GAIN).clamp(-0.14, 0.14);
    let left_local = Vec2::new(
        anchor.x - spacing + frame.gaze_x * shape_scale,
        anchor.y + frame.gaze_y * shape_scale,
    );
    let right_local = Vec2::new(
        anchor.x + spacing + frame.gaze_x * shape_scale,
        anchor.y + frame.gaze_y * shape_scale,
    );
    [
        Eye {
            center: transform_point(left_local, frame),
            rx: base_rx * rx_mult[0] * (1.0 + gaze_shift * 0.5),
            ry: base_ry * ry_mult[0],
            lid: frame.lid,
            expression: frame.expression,
            tilt: tilts[0] + frame.roll,
        },
        Eye {
            center: transform_point(right_local, frame),
            rx: base_rx * rx_mult[1] * (1.0 - gaze_shift * 0.5),
            ry: base_ry * ry_mult[1],
            lid: frame.lid,
            expression: frame.expression,
            tilt: tilts[1] + frame.roll,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shape::signed_area;
    use crate::spring::{CriticallyDampedSpring, GAZE_EASE_SECS};
    use crate::types::{Color, Look, Shape, Theme};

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
    fn color_palettes_match_reference_tokens() {
        let cases = [
            (
                Color::Black,
                Theme::Light,
                [0x58, 0x58, 0x58],
                [0x00, 0x00, 0x00],
                [0x00, 0x00, 0x00],
                [0x1C, 0x1C, 0x1C, 0xFF],
            ),
            (
                Color::Black,
                Theme::Dark,
                [0xFF, 0xFF, 0xFF],
                [0xC2, 0xC2, 0xC2],
                [0xFF, 0xFF, 0xFF],
                [0xF5, 0xF5, 0xF5, 0x2E],
            ),
            (
                Color::Brown,
                Theme::Light,
                [0xAE, 0x89, 0x68],
                [0x85, 0x5C, 0x36],
                [0xA2, 0x79, 0x52],
                [0x86, 0x59, 0x2E, 0xFF],
            ),
            (
                Color::Red,
                Theme::Dark,
                [0xFF, 0x3E, 0x51],
                [0xA2, 0x18, 0x26],
                [0xE0, 0x21, 0x35],
                [0xCF, 0x2B, 0x35, 0xFF],
            ),
            (
                Color::Orange,
                Theme::Light,
                [0xFF, 0x88, 0x38],
                [0xE0, 0x5B, 0x00],
                [0xFF, 0x78, 0x1C],
                [0xD2, 0x55, 0x0A, 0xFF],
            ),
            (
                Color::Lemon,
                Theme::Light,
                [0xFF, 0xDD, 0x38],
                [0xE0, 0xBB, 0x00],
                [0xFF, 0xD4, 0x00],
                [0xC2, 0x73, 0x0B, 0xFF],
            ),
            (
                Color::Blue,
                Theme::Light,
                [0x45, 0x9F, 0xFE],
                [0x0E, 0x74, 0xE0],
                [0x2A, 0x92, 0xFE],
                [0x12, 0x6F, 0xD4, 0xFF],
            ),
            (
                Color::Violet,
                Theme::Dark,
                [0x91, 0x59, 0xFE],
                [0x5C, 0x39, 0xA1],
                [0x80, 0x4E, 0xE0],
                [0x78, 0x45, 0xD7, 0xFF],
            ),
            (
                Color::Gray,
                Theme::Dark,
                [0xB7, 0xB7, 0xB7],
                [0x77, 0x77, 0x77],
                [0x77, 0x77, 0x77],
                [0xF5, 0xF5, 0xF5, 0x2E],
            ),
        ];
        for (color, theme, start, end, ink, bubble) in cases {
            let palette = color.palette(theme);
            assert_eq!(
                (
                    palette.gradient_start,
                    palette.gradient_end,
                    palette.ink,
                    palette.user_bubble
                ),
                (start, end, ink, bubble),
                "{color:?} {theme:?}"
            );
        }
    }

    #[test]
    fn rig_state_transition_springs_body_smoothly_without_overshoot() {
        let id = Identity {
            shape: Shape::Squircle,
            color: Color::Blue,
            seed: 5,
        };
        let mut rig = AvatarRig::new(id);
        rig.set_state(State::Reading);
        let mut prev_pitch = rig.pose().pitch_deg;
        for _ in 0..90 {
            rig.advance(1.0 / 120.0);
            let pitch = rig.pose().pitch_deg;
            assert!(pitch <= prev_pitch + 1e-4 && pitch >= -6.01);
            prev_pitch = pitch;
        }
        assert!((prev_pitch + 6.0).abs() < 0.05);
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
            assert!(Color::DEFAULT_POOL.contains(&first.color));
            assert_ne!(first.color, Color::Black);
            assert_ne!(first.color, Color::Lemon);
            assert!(valid_desktop.contains(&first.nearest_desktop_shape()));
            seen_shapes.insert(first.shape);
            seen_colors.insert(first.color);
        }
        assert_eq!(seen_shapes.len(), Shape::PICKER.len());
        assert_eq!(seen_colors.len(), Color::DEFAULT_POOL.len());

        let pinned = Look::from_id("hermes-default-bot");
        assert_eq!(pinned, Look::from_id("hermes-default-bot"));

        for shape in Shape::ALL {
            assert!(valid_desktop.contains(&shape.nearest_desktop_shape()));
        }
    }

    #[test]
    fn identity_from_name_is_deterministic_and_never_black_or_lemon() {
        for i in 0..1000 {
            let name = format!("bot-profile-{i}");
            let first = Identity::from_name(&name);
            let second = Identity::from_name(&name);
            assert_eq!(first, second);
            assert_ne!(first.color, Color::Black);
            assert_ne!(first.color, Color::Lemon);
            assert!(Shape::DEFAULT_POOL.contains(&first.shape));
        }
    }

    #[test]
    fn still_is_deterministic_and_open() {
        for &shape in &Shape::ALL {
            let id = Identity {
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

    #[test]
    fn critically_damped_spring_settles_monotonically_without_overshoot() {
        for &(start, target) in &[(0.0_f32, 1.0_f32), (1.0, -0.5), (-2.0, 3.0)] {
            let mut spring = CriticallyDampedSpring::new(start);
            let mut prev = start;
            let increasing = target > start;
            for _ in 0..180 {
                let cur = spring.step(target, 1.0 / 120.0);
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
                shape,
                color: Color::Orange,
                seed: 19,
            };
            let p = pose_with_gaze(sid, State::Idle, 0.0, Some(Vec2::new(50.0, 50.0)));
            assert_pose_valid(&p, shape, State::Idle, 0.0);
        }

        let mut rig = AvatarRig::new(id);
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
        assert!((nod_mid.pitch_deg + 16.0).abs() < 0.05);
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
        assert!(wait > 0.1 && wait <= 3.8);
        let pose_a = rig.pose();
        rig.advance(wait * 0.5);
        assert!(!rig.is_animating());
        assert_eq!(rig.pose(), pose_a);
        rig.advance(wait * 0.5 + 0.05);
        assert!(rig.is_animating());
        assert!(rig.pose().eyes[0].lid > 0.0);
    }
}
