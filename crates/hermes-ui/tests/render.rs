use gpui_kit::assets::Assets;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::*;
use hermes_ui::Shell;
use std::collections::HashSet;
use std::future::Future as _;
use std::path::PathBuf;
use std::sync::Arc;

fn main() {
    let mut cx = HeadlessAppContext::with_platform(
        gpui_kit::platform::current_platform(true).text_system(),
        Arc::new(Assets),
        gpui_kit::platform::current_headless_renderer,
    );
    cx.update(gpui_kit::init);
    let opening = cx.update(|cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: Default::default(),
                    size: size(px(320.), px(200.)),
                })),
                focus: false,
                show: false,
                ..Default::default()
            },
            cx,
            |_, cx| cx.new(|_| Shell),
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
    cx.update_window(handle, |_, window, cx| window.render_frame(cx))
        .unwrap();
    let shot = cx.capture_screenshot(handle).unwrap();
    let colors: HashSet<[u8; 4]> = shot.pixels().map(|pixel| pixel.0).collect();
    assert!(colors.len() > 2, "the label must paint glyph pixels");
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("shell.png");
    shot.save(&path).unwrap();
    println!("{}", path.display());
}
