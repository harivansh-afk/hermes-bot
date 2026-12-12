use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::*;
use hermes_avatar::{AvatarRig, Eye, EyeExpression, Outline, Pose, Texture, Theme, Vec2, marks};

use crate::tokens::Appearance;

const CIRCLE_KAPPA: f32 = 0.552_284_8;
const MIN_EYE_HALF_WIDTH_PX: f32 = 0.95;
const MIN_EYE_HALF_HEIGHT_PX: f32 = 1.7;
const FULL_FACE_PX: f32 = 36.0;
const MIN_FACE_PULL: f32 = 0.7;
const LID_SQUASH: f32 = 0.82;
const LID_STRETCH: f32 = 0.25;
const HAPPY_THICKNESS_RATIO: f32 = 0.78;
const TEXTURE_CELLS: f32 = 26.0;

#[derive(IntoElement)]
pub struct Avatar {
    pose: Pose,
    size: Pixels,
    appearance: Option<Appearance>,
}

impl Avatar {
    pub const BLEED: f32 = hermes_avatar::BLEED;
    pub const MAX_FPS: u32 = 60;
    pub const MIN_FRAME_INTERVAL: Duration = Duration::from_micros(16_667);

    pub fn new(pose: Pose, size: Pixels) -> Self {
        Self {
            pose,
            size,
            appearance: None,
        }
    }

    pub fn themed(pose: Pose, size: Pixels, appearance: Appearance) -> Self {
        Self {
            pose,
            size,
            appearance: Some(appearance),
        }
    }

    pub fn with_appearance(mut self, appearance: Appearance) -> Self {
        self.appearance = Some(appearance);
        self
    }

    pub fn frame_delay(rig: &AvatarRig) -> Option<Duration> {
        if rig.is_animating() {
            return Some(Self::MIN_FRAME_INTERVAL);
        }
        rig.next_wakeup_secs()
            .map(|secs| Duration::from_secs_f32(secs.max(0.0)).max(Self::MIN_FRAME_INTERVAL))
    }

    pub fn animated(
        rig: Rc<RefCell<AvatarRig>>,
        size: Pixels,
        appearance: Appearance,
        cx: &mut App,
    ) -> AnyView {
        cx.new(|_| AnimatedAvatar::new(rig, size, appearance))
            .into()
    }

    pub(crate) fn roster(
        rig: Rc<RefCell<AvatarRig>>,
        size: Pixels,
        appearance: Appearance,
        cx: &mut App,
    ) -> AnyView {
        cx.new(|_| AnimatedAvatar {
            rest_when_idle: true,
            ..AnimatedAvatar::new(rig, size, appearance)
        })
        .into()
    }
}

impl RenderOnce for Avatar {
    fn render(self, window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let appearance = self
            .appearance
            .unwrap_or_else(|| Appearance::from(window.appearance()));
        pose_canvas(self.pose, appearance, |_, _| {})
            .w(self.size)
            .h(self.size)
    }
}

struct AnimatedAvatar {
    rest_when_idle: bool,
    rig: Rc<RefCell<AvatarRig>>,
    size: Pixels,
    appearance: Appearance,
    wake_at: Rc<Cell<Option<Instant>>>,
    visible: Rc<Cell<bool>>,
    ticker: Option<Task<()>>,
}

impl AnimatedAvatar {
    fn new(rig: Rc<RefCell<AvatarRig>>, size: Pixels, appearance: Appearance) -> Self {
        Self {
            rest_when_idle: false,
            rig,
            size,
            appearance,
            wake_at: Rc::new(Cell::new(None)),
            visible: Rc::new(Cell::new(false)),
            ticker: None,
        }
    }

    fn ensure_ticker(&mut self, cx: &mut Context<Self>) {
        if self.rest_when_idle && !self.rig.borrow().is_animating() {
            return;
        }
        let Some(delay) = Avatar::frame_delay(&self.rig.borrow()) else {
            return;
        };
        let due = Instant::now() + delay;
        let late = self
            .wake_at
            .get()
            .is_none_or(|at| at > due + Avatar::MIN_FRAME_INTERVAL);
        if late {
            self.ticker = Some(spawn_avatar_ticker(
                self.rig.clone(),
                self.wake_at.clone(),
                self.visible.clone(),
                self.rest_when_idle,
                cx,
            ));
        }
    }
}

impl Render for AnimatedAvatar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.ensure_ticker(cx);
        let visible = self.visible.clone();
        let pose = self.rig.borrow().pose();
        let rig = self.rig.clone();
        let view = cx.entity().downgrade();
        pose_canvas(pose, self.appearance, move |bounds, window| {
            visible.set(window.is_visible() && window.content_mask().bounds.intersects(&bounds));
            if !visible.get() {
                return;
            }
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture {
                    follow_pointer(&rig, &view, event.position, bounds, cx);
                }
            });
        })
        .w(self.size)
        .h(self.size)
    }
}

fn follow_pointer(
    rig: &RefCell<AvatarRig>,
    view: &WeakEntity<AnimatedAvatar>,
    position: Point<Pixels>,
    bounds: Bounds<Pixels>,
    cx: &mut App,
) {
    let size = f32::from(bounds.size.width);
    let offset = position - bounds.center();
    let attending = {
        let mut rig = rig.borrow_mut();
        rig.set_pointer(Vec2::new(
            f32::from(offset.x) / size,
            f32::from(offset.y) / size,
        ));
        rig.attending()
    };
    if attending {
        view.update(cx, |_, cx| cx.notify()).ok();
    }
}

fn spawn_avatar_ticker(
    rig: Rc<RefCell<AvatarRig>>,
    wake_at: Rc<Cell<Option<Instant>>>,
    visible: Rc<Cell<bool>>,
    rest_when_idle: bool,
    cx: &mut Context<AnimatedAvatar>,
) -> Task<()> {
    cx.spawn(async move |weak, cx| {
        let mut last = Instant::now();
        loop {
            if rest_when_idle && !rig.borrow().is_animating() {
                break;
            }
            let Some(wait) = Avatar::frame_delay(&rig.borrow()) else {
                break;
            };
            wake_at.set(Some(Instant::now() + wait));
            cx.background_executor().timer(wait).await;
            if !visible.get() {
                break;
            }
            let now = Instant::now();
            let dt = (now - last).as_secs_f32();
            last = now;
            let changed = {
                let mut state = rig.borrow_mut();
                let before = state.pose();
                state.advance(dt);
                state.is_animating() || state.pose() != before
            };
            if changed && weak.update(cx, |_, cx| cx.notify()).is_err() {
                break;
            }
            if weak.upgrade().is_none() {
                break;
            }
        }
        wake_at.set(None);
    })
}

struct Painted {
    path: Option<Path>,
    marks: Vec<(Bounds<Pixels>, Pixels)>,
}

fn pose_canvas(
    mut pose: Pose,
    appearance: Appearance,
    after_paint: impl FnOnce(Bounds<Pixels>, &mut Window) + 'static,
) -> Canvas<Painted> {
    let theme = match appearance {
        Appearance::Light => Theme::Light,
        Appearance::Dark => Theme::Dark,
    };
    let fill = rgb(rgb_hex(pose.color.fill(theme)));
    let shade = rgb(rgb_hex(pose.color.shade(theme)));
    canvas(
        move |bounds, window, _| {
            if !window.content_mask().bounds.intersects(&bounds) {
                return Painted {
                    path: None,
                    marks: Vec::new(),
                };
            }
            let unit_px = f32::from(bounds.size.width) * Avatar::BLEED;
            let shift = small_face_shift(&pose, unit_px);
            for eye in &mut pose.eyes {
                eye.center = eye.center + shift;
            }
            Painted {
                path: build_avatar_path(&pose, bounds, unit_px),
                marks: build_marks(&pose, bounds, unit_px, window.scale_factor()),
            }
        },
        move |bounds, painted, window, _| {
            if let Some(path) = painted.path {
                window.paint_path(path, fill);
            }
            for (rect, radius) in painted.marks {
                window.paint_quad(gpui_kit::fill(rect, shade).corner_radii(radius));
            }
            after_paint(bounds, window);
        },
    )
}

fn rgb_hex([r, g, b]: [u8; 3]) -> u32 {
    (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b)
}

fn map_point(v: Vec2, bounds: Bounds<Pixels>) -> Point<Pixels> {
    let w: f32 = bounds.size.width.into();
    let h: f32 = bounds.size.height.into();
    point(
        bounds.origin.x + px(w * (0.5 + (v.x - 0.5) * Avatar::BLEED)),
        bounds.origin.y + px(h * (0.5 + (v.y - 0.5) * Avatar::BLEED)),
    )
}

fn build_avatar_path(pose: &Pose, bounds: Bounds<Pixels>, unit_px: f32) -> Option<Path> {
    let mut builder = PathBuilder::fill().with_style(PathStyle::Fill(FillOptions {
        fill_rule: FillRule::NonZero,
    }));
    add_outline(&mut builder, &pose.body, bounds);
    for part in &pose.parts {
        add_outline(&mut builder, part, bounds);
    }
    match &pose.shades {
        Some(shades) => {
            add_outline(&mut builder, &shades.lenses, bounds);
            if let Some(glint) = &shades.glint {
                add_outline(&mut builder, glint, bounds);
            }
        }
        None => {
            for eye in pose.eyes {
                add_eye_hole(&mut builder, eye, unit_px, bounds);
            }
        }
    }
    builder.build().ok()
}

fn add_outline(builder: &mut PathBuilder, outline: &Outline, bounds: Bounds<Pixels>) {
    builder.move_to(map_point(outline.start, bounds));
    for seg in &outline.segments {
        builder.cubic_bezier_to(
            map_point(seg.to, bounds),
            map_point(seg.c1, bounds),
            map_point(seg.c2, bounds),
        );
    }
    builder.close();
}

fn build_marks(
    pose: &Pose,
    bounds: Bounds<Pixels>,
    unit_px: f32,
    scale: f32,
) -> Vec<(Bounds<Pixels>, Pixels)> {
    if pose.texture == Texture::Flat {
        return Vec::new();
    }
    let cell_px = (unit_px * scale / TEXTURE_CELLS).round().max(1.0) / scale;
    let snap = |edge: Pixels| px((f32::from(edge) * scale).round() / scale);
    let corner = map_point(Vec2::ZERO, bounds);
    let origin = point(snap(corner.x), snap(corner.y));
    let at = |v: Vec2| point(origin.x + px(v.x * unit_px), origin.y + px(v.y * unit_px));
    marks(pose, cell_px / unit_px)
        .into_iter()
        .map(|mark| {
            let rect = Bounds::from_corners(at(mark.min), at(mark.max));
            (rect, rect.size.height / 2.0)
        })
        .collect()
}

fn small_face_shift(pose: &Pose, unit_px: f32) -> Vec2 {
    let pull = (unit_px / FULL_FACE_PX).clamp(MIN_FACE_PULL, 1.0);
    let points = &pose.body.segments;
    let centroid = points.iter().fold(Vec2::ZERO, |acc, seg| acc + seg.to)
        * (1.0 / points.len().max(1) as f32);
    let mid = (pose.eyes[0].center + pose.eyes[1].center) * 0.5;
    (centroid - mid) * (1.0 - pull)
}

fn add_eye_hole(builder: &mut PathBuilder, eye: Eye, unit_px: f32, bounds: Bounds<Pixels>) {
    let lid = eye.lid.clamp(0.0, 1.0);
    let open = 1.0 - lid;
    let min_rx = MIN_EYE_HALF_WIDTH_PX / unit_px.max(1.0) / eye.squeeze();
    let min_ry = MIN_EYE_HALF_HEIGHT_PX / unit_px.max(1.0);
    match eye.expression {
        EyeExpression::Happy => add_happy_arc_hole(builder, eye, open, min_rx, bounds),
        EyeExpression::Sleepy => add_sleepy_hole(builder, eye, open, min_rx, bounds),
        EyeExpression::Neutral
        | EyeExpression::Surprised
        | EyeExpression::Inspecting
        | EyeExpression::Sad
        | EyeExpression::Squinted
        | EyeExpression::Calm => {
            let rx = eye.rx.max(min_rx) * (1.0 + LID_STRETCH * lid);
            let ry = eye.ry.max(min_ry) * (1.0 - LID_SQUASH * lid);
            add_pill_hole(builder, eye, rx, ry.max(0.45 * min_rx), bounds);
        }
    }
}

fn add_pill_hole(builder: &mut PathBuilder, eye: Eye, rx: f32, ry: f32, bounds: Bounds<Pixels>) {
    let r = rx.min(ry);
    let k = r * CIRCLE_KAPPA;
    let (sx, sy) = (rx - r, ry - r);
    let pt = |lx: f32, ly: f32| map_point(eye.at(Vec2::new(lx, ly)), bounds);

    builder.move_to(pt(0.0, -ry));
    builder.line_to(pt(-sx, -ry));
    builder.cubic_bezier_to(pt(-rx, -sy), pt(-sx - k, -ry), pt(-rx, -sy - k));
    builder.line_to(pt(-rx, sy));
    builder.cubic_bezier_to(pt(-sx, ry), pt(-rx, sy + k), pt(-sx - k, ry));
    builder.line_to(pt(sx, ry));
    builder.cubic_bezier_to(pt(rx, sy), pt(sx + k, ry), pt(rx, sy + k));
    builder.line_to(pt(rx, -sy));
    builder.cubic_bezier_to(pt(sx, -ry), pt(rx, -sy - k), pt(sx + k, -ry));
    builder.close();
}

fn add_sleepy_hole(
    builder: &mut PathBuilder,
    eye: Eye,
    open: f32,
    min_rx: f32,
    bounds: Bounds<Pixels>,
) {
    let rx = eye.rx.max(min_rx);
    let bottom = eye.ry;
    let height = (eye.ry * 1.45 * open).max(min_rx * 1.5);
    let top_y = (bottom - height).clamp(-eye.ry, bottom - min_rx);
    let kx = rx * CIRCLE_KAPPA;
    let ky = (bottom - top_y) * CIRCLE_KAPPA;
    let pt = |lx: f32, ly: f32| map_point(eye.at(Vec2::new(lx, ly)), bounds);

    builder.move_to(pt(rx, top_y));
    builder.line_to(pt(-rx, top_y));
    builder.cubic_bezier_to(pt(0.0, bottom), pt(-rx, top_y + ky), pt(-kx, bottom));
    builder.cubic_bezier_to(pt(rx, top_y), pt(kx, bottom), pt(rx, top_y + ky));
    builder.close();
}

fn add_happy_arc_hole(
    builder: &mut PathBuilder,
    eye: Eye,
    open: f32,
    min_rx: f32,
    bounds: Bounds<Pixels>,
) {
    let w = (eye.rx * 1.25).max(min_rx * 2.2);
    let thick = (eye.rx * HAPPY_THICKNESS_RATIO)
        .max(min_rx * 1.5)
        .min(0.8 * w);
    let arch = (eye.ry * 1.3 * open).max(thick * 1.25);
    let base = arch * 0.35;
    let (iw, ia) = (w - thick, arch - thick);
    let (k, cap) = (CIRCLE_KAPPA, thick * 0.667);
    let pt = |lx: f32, ly: f32| map_point(eye.at(Vec2::new(lx, ly)), bounds);

    builder.move_to(pt(0.0, base - arch));
    builder.cubic_bezier_to(
        pt(-w, base),
        pt(-w * k, base - arch),
        pt(-w, base - arch * k),
    );
    builder.cubic_bezier_to(pt(-iw, base), pt(-w, base + cap), pt(-iw, base + cap));
    builder.cubic_bezier_to(
        pt(0.0, base - ia),
        pt(-iw, base - ia * k),
        pt(-iw * k, base - ia),
    );
    builder.cubic_bezier_to(pt(iw, base), pt(iw * k, base - ia), pt(iw, base - ia * k));
    builder.cubic_bezier_to(pt(w, base), pt(iw, base + cap), pt(w, base + cap));
    builder.cubic_bezier_to(
        pt(0.0, base - arch),
        pt(w, base - arch * k),
        pt(w * k, base - arch),
    );
    builder.close();
}

#[cfg(all(test, not(target_os = "macos")))]
mod tests {
    use std::collections::VecDeque;
    use std::future::Future as _;
    use std::path::PathBuf;
    use std::sync::Arc;

    use gpui_kit::test::TestWindowExt as _;
    use hermes_avatar::{Color, Extras, Identity, Shape, State, facing, pose, still};
    use hermes_avatar::{Texture, Theme};

    use super::*;
    use crate::Assets;

    const LIGHT_BG: u32 = 0xf5f5f5;
    const DARK_BG: u32 = 0x161616;
    const PICKER_BG: u32 = 0x1f1f1f;
    const SIDEBAR_BG: u32 = 0x0e0e0e;
    const SHEET_PAD: f32 = 16.0;
    const SCALE_2X: f32 = 2.0;
    const LADDER: [f32; 7] = [16.0, 24.0, 28.0, 36.0, 56.0, 64.0, 112.0];

    #[derive(Clone)]
    struct Cell {
        pose: Pose,
        size: f32,
        appearance: Appearance,
    }

    struct Sheet {
        rows: Vec<Vec<Cell>>,
        gap: f32,
        bg: u32,
    }

    impl Render for Sheet {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let rows = self.rows.iter().map(|row| {
                let cells = row
                    .iter()
                    .map(|c| Avatar::themed(c.pose.clone(), px(c.size), c.appearance));
                div()
                    .flex()
                    .flex_row()
                    .items_end()
                    .gap(px(self.gap))
                    .children(cells)
            });
            div()
                .flex()
                .flex_col()
                .size_full()
                .p(px(SHEET_PAD))
                .gap(px(self.gap))
                .bg(rgb(self.bg))
                .children(rows)
        }
    }

    fn identity(shape: Shape, color: Color) -> Identity {
        Identity {
            extras: Extras::default(),
            shape,
            color,
            seed: 0,
        }
    }

    fn picker_rows(size: f32, appearance: Appearance) -> Vec<Vec<Cell>> {
        Color::ALL
            .iter()
            .map(|&color| {
                Shape::PICKER
                    .iter()
                    .map(|&shape| Cell {
                        pose: still(identity(shape, color)),
                        size,
                        appearance,
                    })
                    .collect()
            })
            .collect()
    }

    fn rig_frames(id: Identity, setup: impl FnOnce(&mut AvatarRig), times: &[f32]) -> Vec<Pose> {
        let mut rig = AvatarRig::new(id);
        setup(&mut rig);
        let step = 1.0 / 120.0;
        let mut clock = 0.0;
        times
            .iter()
            .map(|&t| {
                while clock + step <= t {
                    rig.advance(step);
                    clock += step;
                }
                rig.pose()
            })
            .collect()
    }

    fn strip(poses: Vec<Pose>, size: f32) -> Vec<Cell> {
        poses
            .into_iter()
            .map(|pose| Cell {
                pose,
                size,
                appearance: Appearance::Dark,
            })
            .collect()
    }

    fn working_strip() -> Vec<Vec<Cell>> {
        let star = identity(Shape::Star, Color::Lemon);
        let times: Vec<f32> = (0..36).map(|i| 0.6 + 0.08 * i as f32).collect();
        let frames = rig_frames(star, |rig| rig.set_state(State::Working), &times);
        strip(frames, 28.0)
            .chunks(12)
            .map(<[Cell]>::to_vec)
            .collect()
    }

    fn attend_strip() -> Vec<Cell> {
        let square = identity(Shape::Square, Color::Violet);
        let mut rig = AvatarRig::new(square);
        let mut frames = vec![rig.pose()];
        rig.set_attending(true);
        for _ in 0..8 {
            for _ in 0..6 {
                rig.advance(1.0 / 120.0);
            }
            frames.push(rig.pose());
        }
        rig.set_attending(false);
        for _ in 0..4 {
            for _ in 0..12 {
                rig.advance(1.0 / 120.0);
            }
            frames.push(rig.pose());
        }
        strip(frames, 36.0)
    }

    fn idle_strip() -> Vec<Cell> {
        let blob = Identity {
            extras: Extras::default(),
            seed: 11,
            ..identity(Shape::Blob, Color::Black)
        };
        let mut rig = AvatarRig::new(blob);
        let frames = (0..400)
            .filter_map(|_| {
                rig.advance(0.12);
                rig.is_animating().then(|| rig.pose())
            })
            .take(18)
            .collect();
        strip(frames, 36.0)
    }

    fn state_strip(shape: Shape, color: Color, state: State) -> Vec<Cell> {
        let times: Vec<f32> = (0..12).map(|i| 0.3 + 0.25 * i as f32).collect();
        let frames = rig_frames(identity(shape, color), |rig| rig.set_state(state), &times);
        strip(frames, 36.0)
    }

    fn motion_rows() -> Vec<Vec<Cell>> {
        let mut rows = working_strip();
        rows.push(attend_strip());
        rows.push(idle_strip());
        rows.push(state_strip(Shape::Clover, Color::Magenta, State::Thinking));
        rows.push(state_strip(Shape::Tablet, Color::Blue, State::Streaming));
        rows.push(state_strip(Shape::Hex, Color::Green, State::Blocked));
        rows.push(state_strip(Shape::Teardrop, Color::Red, State::Done));
        rows.push(
            [
                Shape::Teardrop,
                Shape::Blob,
                Shape::Star,
                Shape::Wedge,
                Shape::Cloud,
            ]
            .iter()
            .zip([
                Color::Magenta,
                Color::Black,
                Color::Lemon,
                Color::Cyan,
                Color::Orange,
            ])
            .map(|(&shape, color)| Cell {
                pose: facing(identity(shape, color)),
                size: 112.0,
                appearance: Appearance::Dark,
            })
            .collect(),
        );
        rows
    }

    fn ladder_rows(appearance: Appearance) -> Vec<Vec<Cell>> {
        let looks = [
            (Shape::Blob, Color::Black),
            (Shape::Star, Color::Lemon),
            (Shape::Clover, Color::Magenta),
            (Shape::Square, Color::Violet),
            (Shape::Wedge, Color::Cyan),
            (Shape::Teardrop, Color::Red),
            (Shape::Sparkle, Color::Orange),
        ];
        looks
            .iter()
            .map(|&(shape, color)| {
                LADDER
                    .iter()
                    .map(|&size| Cell {
                        pose: still(identity(shape, color)),
                        size,
                        appearance,
                    })
                    .collect()
            })
            .collect()
    }

    fn attended(id: Identity, pointer: Vec2) -> Pose {
        let mut rig = AvatarRig::new(id);
        rig.set_attending(true);
        rig.set_pointer(pointer);
        rig.advance(0.5);
        rig.pose()
    }

    fn gaze_rows() -> Vec<Vec<Cell>> {
        let columns = [-43.5 / 56.0, 0.0, 43.5 / 56.0];
        let rows = [-32.0 / 56.0, 10.0 / 56.0, 52.0 / 56.0];
        let mut sheet = Vec::new();
        for (shape, color) in [(Shape::Blob, Color::Black), (Shape::Teardrop, Color::Blue)] {
            for dy in rows {
                let cells = [40.0, 56.0].into_iter().flat_map(|size| {
                    columns.map(|dx| Cell {
                        pose: attended(identity(shape, color), Vec2::new(dx, dy)),
                        size,
                        appearance: Appearance::Dark,
                    })
                });
                sheet.push(cells.collect());
            }
        }
        sheet
    }

    fn sidebar_rows() -> Vec<Vec<Cell>> {
        let pinned = vec![Cell {
            pose: still(identity(Shape::Blob, Color::Black)),
            size: 60.0,
            appearance: Appearance::Dark,
        }];
        let working = rig_frames(
            identity(Shape::Star, Color::Lemon),
            |rig| rig.set_state(State::Working),
            &[1.0],
        );
        let mut rows = vec![pinned, strip(working, 36.0)];
        for (shape, color) in [
            (Shape::Clover, Color::Magenta),
            (Shape::Square, Color::Violet),
            (Shape::Wedge, Color::Cyan),
            (Shape::Teardrop, Color::Red),
            (Shape::Teardrop, Color::Blue),
        ] {
            rows.push(vec![Cell {
                pose: still(identity(shape, color)),
                size: 36.0,
                appearance: Appearance::Dark,
            }]);
        }
        rows
    }

    fn all_shapes_rows() -> Vec<Vec<Cell>> {
        Shape::ALL
            .chunks(13)
            .map(|chunk| {
                chunk
                    .iter()
                    .enumerate()
                    .map(|(i, &shape)| Cell {
                        pose: still(Identity {
                            seed: i as u64,
                            ..identity(shape, Color::ROSTER[i % Color::ROSTER.len()])
                        }),
                        size: 56.0,
                        appearance: Appearance::Light,
                    })
                    .collect()
            })
            .collect()
    }

    fn state_rows() -> Vec<Vec<Cell>> {
        let states = [
            State::Idle,
            State::Listening,
            State::Thinking,
            State::Working,
            State::Waiting,
            State::Blocked,
            State::Done,
            State::Surprised,
            State::Sleepy,
        ];
        vec![
            states
                .iter()
                .enumerate()
                .map(|(i, &state)| Cell {
                    pose: pose(
                        identity(Shape::Blob, Color::ROSTER[i % Color::ROSTER.len()]),
                        state,
                        0.7,
                    ),
                    size: 64.0,
                    appearance: Appearance::Light,
                })
                .collect(),
        ]
    }

    fn open_headless<V: Render + 'static>(
        cx: &mut HeadlessAppContext,
        w: f32,
        h: f32,
        build: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
    ) -> (AnyWindowHandle, Entity<V>) {
        let opening = cx.update(|cx| {
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds {
                        origin: Default::default(),
                        size: size(px(w), px(h)),
                    })),
                    focus: false,
                    show: false,
                    ..Default::default()
                },
                cx,
                build,
            )
        });
        cx.run_until_parked();
        let mut opening = std::pin::pin!(opening);
        let std::task::Poll::Ready(opened) = opening
            .as_mut()
            .poll(&mut std::task::Context::from_waker(std::task::Waker::noop()))
        else {
            panic!("headless window did not open");
        };
        opened.unwrap()
    }

    fn headless_ctx() -> HeadlessAppContext {
        let mut cx = HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        cx.update(gpui_kit::init);
        cx
    }

    fn tmp_dir() -> PathBuf {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp");
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn sheet_extent(rows: &[Vec<Cell>], gap: f32) -> (f32, f32) {
        let w = rows
            .iter()
            .map(|row| row.iter().map(|c| c.size).sum::<f32>() + gap * (row.len() as f32 - 1.0))
            .fold(0.0, f32::max);
        let h = rows
            .iter()
            .map(|row| row.iter().map(|c| c.size).fold(0.0, f32::max))
            .sum::<f32>()
            + gap * (rows.len() as f32 - 1.0);
        (w + 2.0 * SHEET_PAD, h + 2.0 * SHEET_PAD)
    }

    struct Shot {
        width: usize,
        pixels: Vec<[u8; 3]>,
    }

    fn render_sheet(
        cx: &mut HeadlessAppContext,
        rows: Vec<Vec<Cell>>,
        gap: f32,
        bg: u32,
        filename: &str,
    ) -> Shot {
        let (w, h) = sheet_extent(&rows, gap);
        let (handle, _) = open_headless(cx, w, h, move |_, cx| cx.new(|_| Sheet { rows, gap, bg }));
        cx.simulate_window_scale_factor_change(handle, SCALE_2X);
        cx.update_window(handle, |_, window, cx| window.render_frame(cx))
            .unwrap();
        let shot = cx.capture_screenshot(handle).unwrap();
        shot.save(tmp_dir().join(filename)).unwrap();
        Shot {
            width: shot.width() as usize,
            pixels: shot
                .pixels()
                .map(|p| {
                    let [r, g, b, _] = p.0;
                    [r, g, b]
                })
                .collect(),
        }
    }

    fn cell_pixels(shot: &Shot, col: usize, row: usize, size: f32, gap: f32) -> Vec<[u8; 3]> {
        let x0 = ((SHEET_PAD + col as f32 * (size + gap)) * SCALE_2X) as usize;
        let y0 = ((SHEET_PAD + row as f32 * (size + gap)) * SCALE_2X) as usize;
        let side = (size * SCALE_2X) as usize;
        (y0..y0 + side)
            .flat_map(|y| (x0..x0 + side).map(move |x| (x, y)))
            .map(|(x, y)| shot.pixels[y * shot.width + x])
            .collect()
    }

    fn near(a: [u8; 3], b: [u8; 3], tolerance: u8) -> bool {
        a.iter().zip(b).all(|(&x, y)| x.abs_diff(y) <= tolerance)
    }

    fn hex_rgb(hex: u32) -> [u8; 3] {
        [(hex >> 16) as u8, (hex >> 8) as u8, hex as u8]
    }

    fn assert_flat_fill(shot: &Shot, size: f32, gap: f32, appearance: Appearance, bg: u32) {
        let theme = match appearance {
            Appearance::Light => Theme::Light,
            Appearance::Dark => Theme::Dark,
        };
        for (row, &color) in Color::ALL.iter().enumerate() {
            let fill = color.fill(theme);
            for col in 0..Shape::PICKER.len() {
                let pixels = cell_pixels(shot, col, row, size, gap);
                let body: Vec<[u8; 3]> = pixels
                    .into_iter()
                    .filter(|&p| !near(p, hex_rgb(bg), 2))
                    .collect();
                let exact = body.iter().filter(|&&p| near(p, fill, 1)).count();
                assert!(
                    exact * 100 >= body.len() * 80,
                    "{color:?} {:?}: only {exact} of {} body pixels are the flat fill {fill:?}",
                    Shape::PICKER[col],
                    body.len()
                );
            }
        }
    }

    fn eye_holes(pixels: &[[u8; 3]], side: usize, fill: [u8; 3]) -> Vec<usize> {
        let body: Vec<bool> = pixels.iter().map(|&p| near(p, fill, 40)).collect();
        let mut outside = vec![false; pixels.len()];
        let mut queue: VecDeque<usize> = (0..side)
            .flat_map(|i| [i, (side - 1) * side + i, i * side, i * side + side - 1])
            .filter(|&i| !body[i])
            .collect();
        for &i in &queue {
            outside[i] = true;
        }
        while let Some(i) = queue.pop_front() {
            let (x, y) = (i % side, i / side);
            let neighbours = [
                (x > 0).then(|| i - 1),
                (x + 1 < side).then(|| i + 1),
                (y > 0).then(|| i - side),
                (y + 1 < side).then(|| i + side),
            ];
            for n in neighbours.into_iter().flatten() {
                if !body[n] && !outside[n] {
                    outside[n] = true;
                    queue.push_back(n);
                }
            }
        }
        let mut seen = vec![false; pixels.len()];
        let mut holes = Vec::new();
        for start in 0..pixels.len() {
            if body[start] || outside[start] || seen[start] {
                continue;
            }
            let mut count = 0;
            let mut stack = vec![start];
            seen[start] = true;
            while let Some(i) = stack.pop() {
                count += 1;
                let (x, y) = (i % side, i / side);
                for n in [
                    (x > 0).then(|| i - 1),
                    (x + 1 < side).then(|| i + 1),
                    (y > 0).then(|| i - side),
                    (y + 1 < side).then(|| i + side),
                ]
                .into_iter()
                .flatten()
                {
                    if !body[n] && !outside[n] && !seen[n] {
                        seen[n] = true;
                        stack.push(n);
                    }
                }
            }
            holes.push(count);
        }
        holes
    }

    #[core::prelude::v1::test]
    fn frame_delay_caps_at_60_fps_and_sleeps_between_idle_blinks() {
        let id = Identity {
            extras: Extras::default(),
            shape: Shape::Blob,
            color: Color::Blue,
            seed: 42,
        };
        let mut rig = AvatarRig::new(id);
        rig.set_state(State::Working);
        assert_eq!(Avatar::frame_delay(&rig), Some(Avatar::MIN_FRAME_INTERVAL));
        assert!(Avatar::MIN_FRAME_INTERVAL >= Duration::from_nanos(16_666_666));

        let mut idle_rig = AvatarRig::new(id);
        if idle_rig.is_animating() {
            idle_rig.advance(0.30);
        }
        assert!(!idle_rig.is_animating());
        let sleep = Avatar::frame_delay(&idle_rig).unwrap();
        assert!(
            sleep > Duration::from_millis(200),
            "idle between blinks must sleep instead of repainting at 60 fps, got {sleep:?}"
        );
    }

    fn assert_fills_most_of_its_box(shot: &Shot, size: f32, gap: f32, bg: u32) {
        let span = (size + gap) * SCALE_2X;
        let y0 = ((SHEET_PAD - gap * 0.5) * SCALE_2X) as usize;
        for (col, shape) in Shape::PICKER.iter().enumerate() {
            let x0 = ((SHEET_PAD - gap * 0.5) * SCALE_2X + col as f32 * span) as usize;
            let (mut lo, mut hi) = ([usize::MAX; 2], [0; 2]);
            for y in y0..y0 + span as usize {
                for x in x0..x0 + span as usize {
                    if !near(shot.pixels[y * shot.width + x], hex_rgb(bg), 40) {
                        lo = [lo[0].min(x), lo[1].min(y)];
                        hi = [hi[0].max(x), hi[1].max(y)];
                    }
                }
            }
            let long = (hi[0] - lo[0]).max(hi[1] - lo[1]) as f32 / (size * SCALE_2X);
            assert!(
                (0.85..=1.12).contains(&long),
                "{shape:?} spans {long} of its box"
            );
        }
    }

    #[core::prelude::v1::test]
    fn picker_sheets_paint_flat_sampled_fills_across_most_of_the_box() {
        let mut cx = headless_ctx();
        for (size, gap, appearance, bg, name) in [
            (
                36.0,
                8.0,
                Appearance::Light,
                LIGHT_BG,
                "picker-36-light.png",
            ),
            (36.0, 8.0, Appearance::Dark, DARK_BG, "picker-36-dark.png"),
            (
                108.0,
                12.0,
                Appearance::Light,
                LIGHT_BG,
                "picker-108-light.png",
            ),
            (
                108.0,
                12.0,
                Appearance::Dark,
                DARK_BG,
                "picker-108-dark.png",
            ),
        ] {
            let shot = render_sheet(&mut cx, picker_rows(size, appearance), gap, bg, name);
            assert_flat_fill(&shot, size, gap, appearance, bg);
            assert_fills_most_of_its_box(&shot, size, gap, bg);
        }
    }

    #[core::prelude::v1::test]
    fn eyes_read_as_two_holes_down_to_sixteen_pixels() {
        let mut cx = headless_ctx();
        let gap = 8.0;
        for size in [16.0, 24.0] {
            let rows = vec![
                Shape::PICKER
                    .iter()
                    .map(|&shape| Cell {
                        pose: still(identity(shape, Color::Lemon)),
                        size,
                        appearance: Appearance::Dark,
                    })
                    .collect(),
            ];
            let name = format!("picker-{size}-eyes.png");
            let shot = render_sheet(&mut cx, rows, gap, DARK_BG, &name);
            let side = (size * SCALE_2X) as usize;
            for (col, shape) in Shape::PICKER.iter().enumerate() {
                let pixels = cell_pixels(&shot, col, 0, size, gap);
                let holes = eye_holes(&pixels, side, Color::Lemon.fill(Theme::Dark));
                assert!(
                    holes.len() == 2 && holes.iter().all(|&n| n >= 3),
                    "{shape:?} at {size}px: eye holes {holes:?}"
                );
            }
        }
    }

    fn dressed(shape: Shape, extras: Extras) -> Identity {
        Identity {
            extras,
            ..identity(shape, Color::Lemon)
        }
    }

    #[core::prelude::v1::test]
    fn extras_keep_two_eye_holes_cut_one_shades_hole_and_ink_in_the_shade() {
        let mut cx = headless_ctx();
        let (size, gap) = (56.0, 12.0);
        let plain = Extras::default();
        let looks = [
            Extras {
                wings: true,
                horns: true,
                ..plain
            },
            Extras {
                shades: true,
                ..plain
            },
            Extras {
                texture: Texture::Halftone,
                ..plain
            },
            Extras {
                shades: true,
                wings: true,
                horns: true,
                texture: Texture::Halftone,
            },
        ];
        let rows = looks
            .iter()
            .map(|&extras| {
                Shape::PICKER
                    .iter()
                    .map(|&shape| Cell {
                        pose: still(dressed(shape, extras)),
                        size,
                        appearance: Appearance::Dark,
                    })
                    .collect()
            })
            .collect();
        let shot = render_sheet(&mut cx, rows, gap, DARK_BG, "extras-56.png");
        let side = (size * SCALE_2X) as usize;
        let fill = Color::Lemon.fill(Theme::Dark);
        let shade = Color::Lemon.shade(Theme::Dark);
        for (col, shape) in Shape::PICKER.iter().enumerate() {
            let holes = |row| eye_holes(&cell_pixels(&shot, col, row, size, gap), side, fill);
            assert_eq!(holes(0).len(), 2, "{shape:?} with wings and horns");
            assert_eq!(holes(1).len(), 1, "{shape:?} in shades");
            let inked = cell_pixels(&shot, col, 2, size, gap)
                .iter()
                .filter(|&&p| near(p, shade, 2))
                .count();
            assert!(inked >= 40, "{shape:?} halftone: {inked} shaded pixels");
        }

        let all = looks[3];
        let ladder = [Shape::Blob, Shape::Star, Shape::Square, Shape::Teardrop]
            .iter()
            .map(|&shape| {
                LADDER
                    .iter()
                    .map(|&size| Cell {
                        pose: still(dressed(shape, all)),
                        size,
                        appearance: Appearance::Dark,
                    })
                    .collect()
            })
            .collect();
        render_sheet(&mut cx, ladder, 8.0, DARK_BG, "extras-ladder.png");
        let times: Vec<f32> = (0..12).map(|i| 0.3 + 0.25 * i as f32).collect();
        let motion = [State::Working, State::Thinking, State::Sleepy, State::Done]
            .iter()
            .map(|&state| {
                let id = dressed(Shape::Blob, all);
                strip(rig_frames(id, |rig| rig.set_state(state), &times), 56.0)
            })
            .collect();
        render_sheet(&mut cx, motion, 8.0, DARK_BG, "extras-motion.png");
    }

    #[core::prelude::v1::test]
    fn render_reference_sheets() {
        let mut cx = headless_ctx();
        let pitch_row = vec![
            Shape::PICKER
                .iter()
                .map(|&shape| Cell {
                    pose: still(identity(shape, Color::Lemon)),
                    size: 36.0,
                    appearance: Appearance::Dark,
                })
                .collect(),
        ];
        render_sheet(&mut cx, pitch_row, 12.0, PICKER_BG, "picker-ref-pitch.png");
        render_sheet(
            &mut cx,
            sidebar_rows(),
            18.0,
            SIDEBAR_BG,
            "sidebar-avatars.png",
        );
        render_sheet(&mut cx, gaze_rows(), 16.0, SIDEBAR_BG, "avatar-gaze.png");
        render_sheet(
            &mut cx,
            motion_rows(),
            10.0,
            SIDEBAR_BG,
            "avatar-motion.png",
        );
        render_sheet(
            &mut cx,
            ladder_rows(Appearance::Dark),
            10.0,
            DARK_BG,
            "avatar-ladder-dark.png",
        );
        render_sheet(
            &mut cx,
            ladder_rows(Appearance::Light),
            10.0,
            LIGHT_BG,
            "avatar-ladder-light.png",
        );
        let mut showcase = all_shapes_rows();
        showcase.extend(state_rows());
        render_sheet(&mut cx, showcase, 12.0, LIGHT_BG, "avatar-showcase.png");
    }

    #[core::prelude::v1::test]
    fn idle_animated_avatar_sleeps_until_its_next_blink_and_wakes_on_attend() {
        let mut cx = headless_ctx();
        let idle_id = Identity {
            extras: Extras::default(),
            shape: Shape::Blob,
            color: Color::Blue,
            seed: 42,
        };
        let rig = Rc::new(RefCell::new(AvatarRig::new(idle_id)));
        if rig.borrow().is_animating() {
            rig.borrow_mut().advance(0.30);
        }
        let rig_for_view = rig.clone();
        let (handle, view) = open_headless(&mut cx, 64.0, 64.0, move |_, cx| {
            cx.new(|_| AnimatedAvatar::new(rig_for_view, px(64.0), Appearance::Light))
        });
        let sleep = |cx: &mut HeadlessAppContext| {
            cx.update_window(handle, |_, window, cx| window.render_frame(cx))
                .unwrap();
            cx.run_until_parked();
            let wake = view.read_with(cx, |view, _| view.wake_at.get()).unwrap();
            wake.saturating_duration_since(Instant::now())
        };
        let quiet = rig.borrow().next_wakeup_secs().unwrap();
        let idle = sleep(&mut cx);
        assert!(
            idle > Duration::from_millis(200) && idle.as_secs_f32() <= quiet + 0.05,
            "idle avatar sleeps {idle:?} before its next blink in {quiet} s"
        );
        rig.borrow_mut().set_attending(true);
        let attending = sleep(&mut cx);
        assert!(
            attending <= Avatar::MIN_FRAME_INTERVAL,
            "attending wakes the avatar, next frame in {attending:?}"
        );
    }

    #[core::prelude::v1::test]
    fn attending_avatar_hands_its_rig_the_pointer_offset_in_box_units() {
        let mut cx = headless_ctx();
        let rig = Rc::new(RefCell::new(AvatarRig::new(identity(
            Shape::Blob,
            Color::Black,
        ))));
        rig.borrow_mut().set_attending(true);
        let rig_for_view = rig.clone();
        let (handle, _) = open_headless(&mut cx, 64.0, 64.0, move |_, cx| {
            cx.new(|_| AnimatedAvatar::new(rig_for_view, px(64.0), Appearance::Dark))
        });
        let mut expected = rig.borrow().clone();
        expected.set_pointer(Vec2::new(0.375, -0.25));
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: point(px(56.0), px(16.0)),
                    pressed_button: None,
                    modifiers: Modifiers::default(),
                }),
                cx,
            );
        })
        .unwrap();
        let mut actual = rig.borrow().clone();
        actual.advance(0.5);
        expected.advance(0.5);
        let eyes = |rig: &AvatarRig| rig.pose().eyes.map(|eye| eye.center);
        assert_eq!(eyes(&actual), eyes(&expected));
    }
}
