use std::future::Future as _;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use gpui_kit::{test::TestWindowExt as _, *};
use hermes_bot::Config;

pub(crate) const STEP_TIMEOUT: Duration = Duration::from_secs(60);
pub(crate) const POLL: Duration = Duration::from_millis(10);

pub(crate) fn headless() -> HeadlessAppContext {
    let mut cx = HeadlessAppContext::with_platform(
        gpui_kit::platform::current_platform(true).text_system(),
        Arc::new(()),
        gpui_kit::platform::current_headless_renderer,
    );
    cx.update(gpui_kit::init);
    cx
}

pub(crate) fn open(cx: &mut HeadlessAppContext, config: Config) -> AnyWindowHandle {
    let opening = cx.update(|cx| hermes_bot::open(config, cx));
    let mut opening = std::pin::pin!(opening);
    let deadline = Instant::now() + STEP_TIMEOUT;
    loop {
        cx.run_until_parked();
        let poll = opening
            .as_mut()
            .poll(&mut std::task::Context::from_waker(std::task::Waker::noop()));
        if let std::task::Poll::Ready(opened) = poll {
            return opened.expect("window opens");
        }
        assert!(Instant::now() < deadline, "window did not open");
        thread::sleep(POLL);
    }
}

pub(crate) fn wait_until(
    cx: &mut HeadlessAppContext,
    handle: AnyWindowHandle,
    what: &str,
    mut done: impl FnMut(&mut Window) -> bool,
) {
    let deadline = Instant::now() + STEP_TIMEOUT;
    loop {
        cx.run_until_parked();
        let reached = cx
            .update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                done(window)
            })
            .expect("window is open");
        if reached {
            return;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        thread::sleep(POLL);
    }
}

pub(crate) fn send(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, text: &str) {
    cx.update_window(handle, |_, window, cx| {
        window.click("composer-input", cx);
        window.input(text, cx);
        window.press("enter", cx);
    })
    .expect("window is open");
}

pub(crate) fn counts(window: &Window) -> (usize, usize) {
    (
        window.find_all("transcript-user").len(),
        window.find_all("transcript-assistant").len(),
    )
}

pub(crate) fn screenshot(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, name: &str) {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    cx.capture_screenshot(handle)
        .expect("screenshot renders")
        .save(&path)
        .expect("screenshot saves");
    println!("{}", path.display());
}
