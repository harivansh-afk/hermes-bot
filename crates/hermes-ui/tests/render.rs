use gpui_kit::test::TestWindowExt as _;
use gpui_kit::*;
use hermes_avatar::{Color, Identity, Shape, State, pose, still};
use hermes_ui::{Avatar, Shell};
use std::collections::HashSet;
use std::future::Future as _;
use std::path::PathBuf;
use std::sync::Arc;

const BG_HEX: u32 = 0xf9f8f7;
const BG_RGBA: [u8; 4] = [0xf9, 0xf8, 0xf7, 0xff];
const PAD: f32 = 16.0;
const SMALL_SIZE: f32 = 36.0;
const SMALL_GAP: f32 = 8.0;
const SECTION_GAP: f32 = 20.0;
const LARGE_SIZE: f32 = 128.0;
const LARGE_GAP: f32 = 12.0;
const SAMPLE_T: f32 = 0.35;
const SCALE_2X: f32 = 2.0;

struct AvatarSheet;

impl Render for AvatarSheet {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let state_rows = State::ALL.iter().map(|&state| {
            let cells = Shape::ALL.iter().enumerate().map(|(col, &shape)| {
                let id = Identity {
                    shape,
                    color: Color::ALL[col % Color::ALL.len()],
                    seed: (col as u64).wrapping_mul(131) ^ 0x517c_c1b7_2722_0a95,
                };
                Avatar::new(pose(id, state, SAMPLE_T), px(SMALL_SIZE))
            });
            div().flex().flex_row().gap(px(SMALL_GAP)).children(cells)
        });

        let hero_cells = Shape::DEFAULT_POOL.iter().enumerate().map(|(i, &shape)| {
            let id = Identity {
                shape,
                color: Color::DEFAULT_POOL[i % Color::DEFAULT_POOL.len()],
                seed: i as u64,
            };
            Avatar::new(still(id), px(LARGE_SIZE))
        });

        div()
            .flex()
            .flex_col()
            .size_full()
            .p(px(PAD))
            .gap(px(SECTION_GAP))
            .bg(rgb(BG_HEX))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(SMALL_GAP))
                    .children(state_rows),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(LARGE_GAP))
                    .children(hero_cells),
            )
    }
}

fn open_window_sync<V: Render + 'static>(
    cx: &mut HeadlessAppContext,
    w: f32,
    h: f32,
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
) -> AnyWindowHandle {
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
        panic!("window did not open");
    };
    let (handle, _) = opened.unwrap();
    handle
}

fn render_shell(cx: &mut HeadlessAppContext) {
    let handle = open_window_sync(cx, 320.0, 200.0, |_, cx| cx.new(|_| Shell));
    cx.update_window(handle, |_, window, cx| window.render_frame(cx))
        .unwrap();
    let shot = cx.capture_screenshot(handle).unwrap();
    let colors: HashSet<[u8; 4]> = shot.pixels().map(|pixel| pixel.0).collect();
    assert!(colors.len() > 2, "the label must paint glyph pixels");
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("shell.png");
    shot.save(&path).unwrap();
    println!("{}", path.display());
}

fn render_avatars(cx: &mut HeadlessAppContext) {
    let grid_w =
        (Shape::ALL.len() as f32) * SMALL_SIZE + ((Shape::ALL.len() - 1) as f32) * SMALL_GAP;
    let grid_h =
        (State::ALL.len() as f32) * SMALL_SIZE + ((State::ALL.len() - 1) as f32) * SMALL_GAP;
    let w = PAD * 2.0 + grid_w;
    let h = PAD * 2.0 + grid_h + SECTION_GAP + LARGE_SIZE;

    let handle = open_window_sync(cx, w, h, |_, cx| cx.new(|_| AvatarSheet));
    cx.simulate_window_scale_factor_change(handle, SCALE_2X);
    cx.update_window(handle, |_, window, cx| window.render_frame(cx))
        .unwrap();

    let shot = cx.capture_screenshot(handle).unwrap();
    assert_eq!(shot.width(), (w * SCALE_2X).round() as u32);
    assert_eq!(shot.height(), (h * SCALE_2X).round() as u32);

    let hero_y = PAD + grid_h + SECTION_GAP;
    let hero_id = Identity {
        shape: Shape::DEFAULT_POOL[0],
        color: Color::DEFAULT_POOL[0],
        seed: 0,
    };
    let hero_pose = still(hero_id);
    for eye in hero_pose.eyes {
        let px_x = ((PAD + eye.center.x * LARGE_SIZE) * SCALE_2X).round() as u32;
        let px_y = ((hero_y + eye.center.y * LARGE_SIZE) * SCALE_2X).round() as u32;
        let sampled = shot.get_pixel(px_x, px_y).0;
        assert_eq!(
            sampled, BG_RGBA,
            "eye centre at ({px_x}, {px_y}) must show background {BG_RGBA:?}, got {sampled:?}"
        );
    }

    let body_x = ((PAD + 0.5 * LARGE_SIZE) * SCALE_2X).round() as u32;
    let body_y = ((hero_y + 0.72 * LARGE_SIZE) * SCALE_2X).round() as u32;
    let [r, g, b] = hero_id.color.rgb();
    let expected_body = [r, g, b, 0xff];
    assert_eq!(
        shot.get_pixel(body_x, body_y).0,
        expected_body,
        "body pixel must match avatar fill color"
    );

    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("avatars.png");
    shot.save(&path).unwrap();
    println!("{}", path.display());
}

fn main() {
    let mut cx = HeadlessAppContext::with_platform(
        gpui_kit::platform::current_platform(true).text_system(),
        Arc::new(()),
        gpui_kit::platform::current_headless_renderer,
    );
    cx.update(gpui_kit::init);
    render_shell(&mut cx);
    render_avatars(&mut cx);
}
