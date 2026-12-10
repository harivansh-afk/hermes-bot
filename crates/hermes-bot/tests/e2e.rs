#[path = "../../../fixtures/harness.rs"]
mod harness;

use std::future::Future as _;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use gpui_kit::{
    test::{TestQueryExt as _, TestWindowExt as _},
    *,
};
use harness::{DropProxy, spawn_hermes};
use hermes_bot::Config;
use hermes_net::Endpoint;

const STEP_TIMEOUT: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_millis(10);
const HELLO: &str = "Hello from the end to end test.";
const PRINTED: &str = "The command printed e2e.";
const APPROVED: &str = "The approved command finished.";
const STREAMED: &str =
    "This stream survives a dropped socket and still ends with every word in place.";

fn open(cx: &mut HeadlessAppContext, config: Config) -> AnyWindowHandle {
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

fn wait_until(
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

fn send(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, text: &str) {
    cx.update_window(handle, |_, window, cx| {
        window.click("composer-input", cx);
        window.input(text, cx);
        window.press("enter", cx);
    })
    .expect("window is open");
}

fn shows(window: &Window, label: &str) -> bool {
    window.try_find_by_label(label).is_some()
}

fn counts(window: &Window) -> (usize, usize) {
    (
        window.find_all("transcript-user").len(),
        window.find_all("transcript-assistant").len(),
    )
}

fn screenshot(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, name: &str) {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    cx.capture_screenshot(handle)
        .expect("screenshot renders")
        .save(&path)
        .expect("screenshot saves");
    println!("{}", path.display());
}

fn cached(dir: &std::path::Path, text: &str) -> bool {
    let Ok(chats) = std::fs::read_dir(dir.join("bots")) else {
        return false;
    };
    chats
        .filter_map(|entry| std::fs::read_to_string(entry.ok()?.path()).ok())
        .any(|chat| chat.contains(text))
}

fn main() {
    let Some(hermes) = spawn_hermes("e2e") else {
        eprintln!("SKIPPED: e2e test requires HERMES_BIN, HERMES_PYTHON, and HERMES_SRC");
        return;
    };
    assert_eq!(hermes.model, "fake-model");
    let proxy = DropProxy::start(hermes.port);
    let cache_dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("e2e-cache");
    let _ = std::fs::remove_dir_all(&cache_dir);
    let endpoint = Endpoint::new(
        &format!("ws://127.0.0.1:{}", proxy.port),
        hermes.token.clone(),
    )
    .expect("endpoint builds");

    let mut cx = HeadlessAppContext::with_platform(
        gpui_kit::platform::current_platform(true).text_system(),
        Arc::new(()),
        gpui_kit::platform::current_headless_renderer,
    );
    cx.update(gpui_kit::init);
    let handle = open(
        &mut cx,
        Config {
            endpoint: Some(endpoint),
            cache_dir: cache_dir.clone(),
            seed: 1,
        },
    );

    wait_until(&mut cx, handle, "the roster", |window| {
        window.try_find("roster-row-default").is_some() && window.try_find("link-banner").is_none()
    });
    cx.update_window(handle, |_, window, _| {
        assert_eq!(window.find("roster-row-default").selected(), Some(true));
        assert_eq!(
            window.find("chat-header-name").bounds().size.height,
            px(18.0)
        );
    })
    .expect("window is open");

    send(&mut cx, handle, "say hello");
    wait_until(&mut cx, handle, "the first reply", |window| {
        shows(window, HELLO)
    });
    cx.update_window(handle, |_, window, _| {
        assert_eq!(counts(window), (1, 1));
        assert!(shows(window, "say hello"));
    })
    .expect("window is open");

    send(&mut cx, handle, "run a command");
    wait_until(&mut cx, handle, "the tool turn", |window| {
        shows(window, PRINTED)
    });
    cx.update_window(handle, |_, window, _| {
        assert_eq!(counts(window), (2, 2));
        assert_eq!(window.find_all("transcript-tools").len(), 1);
    })
    .expect("window is open");

    send(&mut cx, handle, "clean up");
    wait_until(&mut cx, handle, "the approval card", |window| {
        window.try_find(("transcript-ask-choice", 0usize)).is_some()
    });
    screenshot(&mut cx, handle, "e2e-approval.png");
    cx.update_window(handle, |_, window, cx| {
        assert!(!shows(window, APPROVED));
        window.click(("transcript-ask-choice", 0usize), cx);
    })
    .expect("window is open");
    wait_until(&mut cx, handle, "the approved turn", |window| {
        shows(window, APPROVED) && window.try_find("transcript-ask-settled").is_some()
    });

    send(&mut cx, handle, "stream slowly");
    wait_until(&mut cx, handle, "the stream to start", |window| {
        counts(window) == (4, 4)
    });
    proxy.drop_socket();
    wait_until(&mut cx, handle, "the offline banner", |window| {
        window.try_find("link-banner").is_some()
    });
    wait_until(
        &mut cx,
        handle,
        "the stream to finish after reconnect",
        |window| shows(window, STREAMED) && window.try_find("link-banner").is_none(),
    );
    cx.update_window(handle, |_, window, _| {
        assert_eq!(counts(window), (4, 4));
        for text in [HELLO, PRINTED, APPROVED, STREAMED] {
            assert_eq!(window.find_all_by_label(text).len(), 1, "{text}");
        }
    })
    .expect("window is open");
    screenshot(&mut cx, handle, "e2e.png");

    let deadline = Instant::now() + STEP_TIMEOUT;
    while !cached(&cache_dir, STREAMED) {
        cx.run_until_parked();
        assert!(Instant::now() < deadline, "the cache was never written");
        thread::sleep(POLL);
    }
    drop(proxy);
    drop(hermes);

    let offline = open(
        &mut cx,
        Config {
            endpoint: None,
            cache_dir,
            seed: 2,
        },
    );
    wait_until(&mut cx, offline, "the cached window", |window| {
        window.try_find("roster-row-default").is_some() && shows(window, STREAMED)
    });
    cx.update_window(offline, |_, window, _| {
        assert_eq!(counts(window), (4, 4));
        assert!(window.try_find("link-banner").is_some());
    })
    .expect("window is open");
    println!("E2E PASSED");
}
