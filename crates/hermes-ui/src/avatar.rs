use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::*;
use hermes_avatar::{AvatarRig, Color, Eye, EyeExpression, GRADIENT_ANGLE_DEG, Pose, Theme, Vec2};

use crate::tokens::Appearance;

const PILL_KAPPA: f32 = 0.64;
const MIN_OPEN_RY: f32 = 0.004;
const MIN_FEATURE_PX: f32 = 0.72;
const HAPPY_THICKNESS_RATIO: f32 = 0.36;

#[derive(Clone, Copy)]
enum FillMode {
    Flat,
    Gradient(Appearance),
}

#[derive(IntoElement)]
pub struct Avatar {
    pose: Pose,
    size: Pixels,
    fill: FillMode,
}

impl Avatar {
    pub const MAX_FPS: u32 = 60;
    pub const MIN_FRAME_INTERVAL: Duration = Duration::from_micros(16_667);

    pub fn new(pose: Pose, size: Pixels) -> Self {
        Self {
            pose,
            size,
            fill: FillMode::Flat,
        }
    }

    pub fn themed(pose: Pose, size: Pixels, appearance: Appearance) -> Self {
        Self {
            pose,
            size,
            fill: FillMode::Gradient(appearance),
        }
    }

    pub fn with_appearance(mut self, appearance: Appearance) -> Self {
        self.fill = FillMode::Gradient(appearance);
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
        cx.new(|cx| AnimatedAvatar::new(rig, size, appearance, cx))
            .into()
    }
}

impl RenderOnce for Avatar {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let pose = self.pose;
        let size = self.size;
        let background = fill_background(pose.color, self.fill);
        canvas(
            move |bounds, _, _| build_avatar_path(&pose, bounds),
            move |_, path, window, _| {
                if let Some(path) = path {
                    window.paint_path(path, background);
                }
            },
        )
        .w(size)
        .h(size)
    }
}

struct AnimatedAvatar {
    rig: Rc<RefCell<AvatarRig>>,
    size: Pixels,
    appearance: Appearance,
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    paint_count: Rc<Cell<usize>>,
    _ticker: Task<()>,
}

impl AnimatedAvatar {
    fn new(
        rig: Rc<RefCell<AvatarRig>>,
        size: Pixels,
        appearance: Appearance,
        cx: &mut Context<Self>,
    ) -> Self {
        let ticker = spawn_avatar_ticker(rig.clone(), cx);
        Self {
            rig,
            size,
            appearance,
            bounds: Rc::new(Cell::new(None)),
            paint_count: Rc::new(Cell::new(0)),
            _ticker: ticker,
        }
    }
}

impl Render for AnimatedAvatar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.paint_count.set(self.paint_count.get() + 1);
        let pose = self.rig.borrow().pose();
        let size = self.size;
        let background = fill_background(pose.color, FillMode::Gradient(self.appearance));
        let bounds_cell = self.bounds.clone();
        let gaze_rig = self.rig.clone();
        let gaze_bounds = self.bounds.clone();
        let entity = cx.entity();

        div()
            .w(size)
            .h(size)
            .on_mouse_move(move |event: &MouseMoveEvent, _, cx| {
                if let Some(rect) = gaze_bounds.get() {
                    let w: f32 = rect.size.width.into();
                    if w > 0.0 {
                        let center = rect.center();
                        let dx: f32 = (event.position.x - center.x).into();
                        let dy: f32 = (event.position.y - center.y).into();
                        gaze_rig
                            .borrow_mut()
                            .set_gaze(Some(Vec2::new(dx / w, dy / w)));
                        entity.update(cx, |_, cx| cx.notify());
                    }
                }
            })
            .child(
                canvas(
                    move |bounds, _, _| {
                        bounds_cell.set(Some(bounds));
                        build_avatar_path(&pose, bounds)
                    },
                    move |_, path, window, _| {
                        if let Some(path) = path {
                            window.paint_path(path, background);
                        }
                    },
                )
                .size_full(),
            )
    }
}

fn spawn_avatar_ticker(rig: Rc<RefCell<AvatarRig>>, cx: &mut Context<AnimatedAvatar>) -> Task<()> {
    cx.spawn(async move |weak, cx| {
        let mut last = Instant::now();
        loop {
            let delay = Avatar::frame_delay(&rig.borrow());
            let Some(wait) = delay else {
                break;
            };
            cx.background_executor().timer(wait).await;
            let now = Instant::now();
            let dt = (now - last).as_secs_f32();
            last = now;
            let should_paint = {
                let mut state = rig.borrow_mut();
                let before = state.pose();
                state.advance(dt);
                state.is_animating() || state.pose() != before
            };
            if should_paint && weak.update(cx, |_, cx| cx.notify()).is_err() {
                break;
            }
            if weak.upgrade().is_none() {
                break;
            }
        }
    })
}

fn fill_background(color: Color, fill: FillMode) -> Background {
    match fill {
        FillMode::Flat => rgb(rgb_hex(color.rgb())).into(),
        FillMode::Gradient(appearance) => {
            let theme = match appearance {
                Appearance::Light => Theme::Light,
                Appearance::Dark => Theme::Dark,
            };
            let palette = color.palette(theme);
            linear_gradient(
                GRADIENT_ANGLE_DEG,
                linear_color_stop(rgb(rgb_hex(palette.gradient_start)), 0.0),
                linear_color_stop(rgb(rgb_hex(palette.gradient_end)), 1.0),
            )
        }
    }
}

fn rgb_hex([r, g, b]: [u8; 3]) -> u32 {
    (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b)
}

fn map_point(v: Vec2, bounds: Bounds<Pixels>) -> Point<Pixels> {
    let w: f32 = bounds.size.width.into();
    let h: f32 = bounds.size.height.into();
    point(bounds.origin.x + px(v.x * w), bounds.origin.y + px(v.y * h))
}

fn build_avatar_path(pose: &Pose, bounds: Bounds<Pixels>) -> Option<Path> {
    let mut builder = PathBuilder::fill().with_style(PathStyle::Fill(FillOptions {
        fill_rule: FillRule::NonZero,
    }));
    builder.move_to(map_point(pose.body.start, bounds));
    for seg in &pose.body.segments {
        builder.cubic_bezier_to(
            map_point(seg.to, bounds),
            map_point(seg.c1, bounds),
            map_point(seg.c2, bounds),
        );
    }
    builder.close();
    for eye in &pose.eyes {
        add_eye_hole(&mut builder, *eye, bounds);
    }
    builder.build().ok()
}

fn add_eye_hole(builder: &mut PathBuilder, eye: Eye, bounds: Bounds<Pixels>) {
    let open = (1.0 - eye.lid).clamp(0.0, 1.0);
    if open <= 0.02 {
        return;
    }
    let size_px: f32 = bounds.size.width.into();
    let min_unit = if size_px > 0.0 {
        (MIN_FEATURE_PX / size_px).max(MIN_OPEN_RY)
    } else {
        MIN_OPEN_RY
    };
    match eye.expression {
        EyeExpression::Happy => add_happy_arc_hole(builder, eye, open, min_unit, bounds),
        EyeExpression::Sleepy => add_sleepy_hole(builder, eye, open, min_unit, bounds),
        EyeExpression::Squinted => {
            let ry = (eye.ry * open).max(min_unit);
            add_capsule_hole(builder, eye, eye.rx.max(min_unit), ry, bounds);
        }
        EyeExpression::Neutral
        | EyeExpression::Surprised
        | EyeExpression::Inspecting
        | EyeExpression::Sad
        | EyeExpression::Calm => {
            let ry = eye.ry * open;
            if ry <= MIN_OPEN_RY || eye.rx <= MIN_OPEN_RY {
                return;
            }
            add_capsule_hole(builder, eye, eye.rx, ry, bounds);
        }
    }
}

fn rotate_local(center: Vec2, lx: f32, ly: f32, tilt: f32) -> Vec2 {
    let c = tilt.cos();
    let s = tilt.sin();
    Vec2::new(center.x + lx * c - ly * s, center.y + lx * s + ly * c)
}

fn add_capsule_hole(builder: &mut PathBuilder, eye: Eye, rx: f32, ry: f32, bounds: Bounds<Pixels>) {
    let kx = rx * PILL_KAPPA;
    let ky = ry * PILL_KAPPA;
    let pt = |lx: f32, ly: f32| map_point(rotate_local(eye.center, lx, ly, eye.tilt), bounds);

    builder.move_to(pt(0.0, -ry));
    builder.cubic_bezier_to(pt(-rx, 0.0), pt(-kx, -ry), pt(-rx, -ky));
    builder.cubic_bezier_to(pt(0.0, ry), pt(-rx, ky), pt(-kx, ry));
    builder.cubic_bezier_to(pt(rx, 0.0), pt(kx, ry), pt(rx, ky));
    builder.cubic_bezier_to(pt(0.0, -ry), pt(rx, -ky), pt(kx, -ry));
    builder.close();
}

fn add_sleepy_hole(
    builder: &mut PathBuilder,
    eye: Eye,
    open: f32,
    min_unit: f32,
    bounds: Bounds<Pixels>,
) {
    let rx = eye.rx.max(min_unit);
    let bottom = eye.ry;
    let height = (eye.ry * 1.45 * open).max(min_unit * 1.5);
    let top_y = (bottom - height).clamp(-eye.ry, bottom - min_unit);
    let kx = rx * PILL_KAPPA;
    let ky = (bottom - top_y) * PILL_KAPPA;
    let pt = |lx: f32, ly: f32| map_point(rotate_local(eye.center, lx, ly, eye.tilt), bounds);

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
    min_unit: f32,
    bounds: Bounds<Pixels>,
) {
    let rx = eye.rx.max(min_unit * 1.6);
    let arch = (eye.ry * 0.85 * open).max(min_unit * 1.6);
    let thick = (eye.ry * HAPPY_THICKNESS_RATIO).max(min_unit * 1.35);
    let outer_top = -arch;
    let inner_top = outer_top + thick;
    let base_y = arch * 0.45;
    let outer_ctrl = outer_top - arch * 0.35;
    let inner_ctrl = inner_top - arch * 0.18;
    let pt = |lx: f32, ly: f32| map_point(rotate_local(eye.center, lx, ly, eye.tilt), bounds);

    builder.move_to(pt(rx, base_y));
    builder.cubic_bezier_to(
        pt(-rx, base_y),
        pt(rx * 0.55, outer_ctrl),
        pt(-rx * 0.55, outer_ctrl),
    );
    builder.cubic_bezier_to(
        pt(-rx * 0.72, base_y + thick * 0.55),
        pt(-rx * 1.05, base_y + thick * 0.35),
        pt(-rx * 0.88, base_y + thick * 0.65),
    );
    builder.cubic_bezier_to(
        pt(rx * 0.72, base_y + thick * 0.55),
        pt(-rx * 0.40, inner_ctrl),
        pt(rx * 0.40, inner_ctrl),
    );
    builder.cubic_bezier_to(
        pt(rx, base_y),
        pt(rx * 0.88, base_y + thick * 0.65),
        pt(rx * 1.05, base_y + thick * 0.35),
    );
    builder.close();
}

#[cfg(all(test, not(target_os = "macos")))]
mod tests {
    use std::future::Future as _;
    use std::path::PathBuf;
    use std::sync::Arc;

    use gpui_kit::test::TestWindowExt as _;
    use hermes_avatar::{Identity, Shape, State, pose, pose_with_gaze, still};

    use super::*;
    use crate::Assets;

    const LIGHT_BG: u32 = 0xf5f5f5;
    const DARK_BG: u32 = 0x161616;
    const SHEET_PAD: f32 = 16.0;
    const SCALE_2X: f32 = 2.0;

    struct PickerContactSheet {
        avatar_size: f32,
        gap: f32,
        appearance: Appearance,
    }

    impl Render for PickerContactSheet {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let bg = match self.appearance {
                Appearance::Light => LIGHT_BG,
                Appearance::Dark => DARK_BG,
            };
            let rows = Color::ALL.iter().map(|&color| {
                let cells = Shape::PICKER.iter().map(|&shape| {
                    let id = Identity {
                        shape,
                        color,
                        seed: 0,
                    };
                    Avatar::themed(still(id), px(self.avatar_size), self.appearance)
                });
                div().flex().flex_row().gap(px(self.gap)).children(cells)
            });
            div()
                .flex()
                .flex_col()
                .size_full()
                .p(px(SHEET_PAD))
                .gap(px(self.gap))
                .bg(rgb(bg))
                .children(rows)
        }
    }

    struct ShowcaseSheet;

    impl Render for ShowcaseSheet {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let all_shapes = Shape::ALL.chunks(13).map(|chunk| {
                let cells = chunk.iter().enumerate().map(|(i, &shape)| {
                    let id = Identity {
                        shape,
                        color: Color::DEFAULT_POOL[i % Color::DEFAULT_POOL.len()],
                        seed: i as u64,
                    };
                    Avatar::themed(still(id), px(60.0), Appearance::Light)
                });
                div().flex().flex_row().gap(px(10.0)).children(cells)
            });

            let state_samples = [
                State::Idle,
                State::Listening,
                State::Thinking,
                State::Waiting,
                State::Blocked,
                State::Finished,
                State::Surprised,
                State::Sleepy,
            ];
            let expr_row = state_samples.iter().enumerate().map(|(i, &state)| {
                let id = Identity {
                    shape: Shape::Blob,
                    color: Color::DEFAULT_POOL[i % Color::DEFAULT_POOL.len()],
                    seed: 7,
                };
                Avatar::themed(pose(id, state, 0.25), px(64.0), Appearance::Light)
            });

            let gaze_offsets = [
                Vec2::new(-2.0, 0.0),
                Vec2::new(2.0, 0.0),
                Vec2::new(0.0, -2.0),
                Vec2::new(0.0, 2.0),
            ];
            let gaze_row = gaze_offsets.iter().map(|&offset| {
                let id = Identity {
                    shape: Shape::Square,
                    color: Color::Blue,
                    seed: 1,
                };
                Avatar::themed(
                    pose_with_gaze(id, State::Idle, 0.0, Some(offset)),
                    px(64.0),
                    Appearance::Light,
                )
            });

            let sizes = [16.0_f32, 24.0, 28.0, 36.0, 60.0, 64.0, 108.0];
            let size_row = sizes.iter().enumerate().map(|(i, &sz)| {
                let id = Identity {
                    shape: Shape::PICKER[i],
                    color: Color::Cyan,
                    seed: 3,
                };
                Avatar::themed(still(id), px(sz), Appearance::Light)
            });

            div()
                .flex()
                .flex_col()
                .size_full()
                .p(px(SHEET_PAD))
                .gap(px(18.0))
                .bg(rgb(LIGHT_BG))
                .children(all_shapes)
                .child(div().flex().flex_row().gap(px(12.0)).children(expr_row))
                .child(div().flex().flex_row().gap(px(12.0)).children(gaze_row))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_end()
                        .gap(px(12.0))
                        .children(size_row),
                )
        }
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

    fn render_contact_sheet(
        cx: &mut HeadlessAppContext,
        avatar_size: f32,
        gap: f32,
        appearance: Appearance,
        filename: &str,
    ) -> ([u8; 4], [u8; 4]) {
        let cols = Shape::PICKER.len() as f32;
        let rows = Color::ALL.len() as f32;
        let w = SHEET_PAD * 2.0 + cols * avatar_size + (cols - 1.0) * gap;
        let h = SHEET_PAD * 2.0 + rows * avatar_size + (rows - 1.0) * gap;
        let (handle, _) = open_headless(cx, w, h, move |_, cx| {
            cx.new(|_| PickerContactSheet {
                avatar_size,
                gap,
                appearance,
            })
        });
        cx.simulate_window_scale_factor_change(handle, SCALE_2X);
        cx.update_window(handle, |_, window, cx| window.render_frame(cx))
            .unwrap();
        let shot = cx.capture_screenshot(handle).unwrap();
        let path = tmp_dir().join(filename);
        shot.save(&path).unwrap();

        let blue_row = Color::Blue as usize;
        let square_col = Shape::PICKER
            .iter()
            .position(|&s| s == Shape::Square)
            .unwrap();
        let cell_x = SHEET_PAD + (square_col as f32) * (avatar_size + gap);
        let cell_y = SHEET_PAD + (blue_row as f32) * (avatar_size + gap);
        let tl_x = ((cell_x + 0.24 * avatar_size) * SCALE_2X).round() as u32;
        let tl_y = ((cell_y + 0.24 * avatar_size) * SCALE_2X).round() as u32;
        let br_x = ((cell_x + 0.76 * avatar_size) * SCALE_2X).round() as u32;
        let br_y = ((cell_y + 0.76 * avatar_size) * SCALE_2X).round() as u32;
        (shot.get_pixel(tl_x, tl_y).0, shot.get_pixel(br_x, br_y).0)
    }

    #[core::prelude::v1::test]
    fn frame_delay_caps_at_60_fps_and_sleeps_between_idle_blinks() {
        let id = Identity {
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

    #[core::prelude::v1::test]
    fn render_picker_contact_sheets_and_verify_135_gradient_and_sizes() {
        let mut cx = headless_ctx();
        let _ = render_contact_sheet(&mut cx, 36.0, 8.0, Appearance::Light, "picker-36-light.png");
        let _ = render_contact_sheet(&mut cx, 36.0, 8.0, Appearance::Dark, "picker-36-dark.png");
        let (top_left, bottom_right) = render_contact_sheet(
            &mut cx,
            108.0,
            12.0,
            Appearance::Light,
            "picker-108-light.png",
        );
        let _ = render_contact_sheet(
            &mut cx,
            108.0,
            12.0,
            Appearance::Dark,
            "picker-108-dark.png",
        );

        assert!(
            top_left[0] > bottom_right[0] + 15 && top_left[1] > bottom_right[1] + 15,
            "135-deg gradient must be lighter at top-left ({top_left:?}) than bottom-right ({bottom_right:?})"
        );

        let (show_handle, _) =
            open_headless(&mut cx, 940.0, 480.0, |_, cx| cx.new(|_| ShowcaseSheet));
        cx.simulate_window_scale_factor_change(show_handle, SCALE_2X);
        cx.update_window(show_handle, |_, window, cx| window.render_frame(cx))
            .unwrap();
        let show_shot = cx.capture_screenshot(show_handle).unwrap();
        let show_path = tmp_dir().join("avatar-showcase.png");
        show_shot.save(&show_path).unwrap();

        let idle_id = Identity {
            shape: Shape::Blob,
            color: Color::Blue,
            seed: 42,
        };
        let rig = Rc::new(RefCell::new(AvatarRig::new(idle_id)));
        if rig.borrow().is_animating() {
            rig.borrow_mut().advance(0.30);
        }
        let rig_for_view = rig.clone();
        let (anim_handle, anim_view) = open_headless(&mut cx, 64.0, 64.0, move |_, cx| {
            cx.new(|cx| AnimatedAvatar::new(rig_for_view, px(64.0), Appearance::Light, cx))
        });
        cx.update_window(anim_handle, |_, window, cx| window.render_frame(cx))
            .unwrap();
        let paints_before = anim_view.read_with(&cx, |view, _| view.paint_count.get());
        cx.run_until_parked();
        let paints_after = anim_view.read_with(&cx, |view, _| view.paint_count.get());
        assert_eq!(
            paints_before, paints_after,
            "idle avatar between blinks must not repaint"
        );
    }
}
