#[expect(dead_code)]
#[path = "../../../fixtures/harness.rs"]
mod harness;
mod support;

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::{
    test::{TestQueryExt as _, TestWindowExt as _},
    *,
};
use harness::spawn_hermes;
use hermes_net::Endpoint;
use support::{counts, headless, opened, screenshot, send, setup, wait_until};

const CUT_SHORT: &str =
    "The first slow answer keeps talking for a long while so a new message can cut it short.";
const CUT_IN: &str = "Answer to the message that cut in.";
const RAN_OUT: &str =
    "The second slow answer runs to its last word before the waiting message starts.";
const WAITED: &str = "Answer to the message that waited.";

fn shows(window: &Window, label: &str) -> bool {
    window.try_find_by_label(label).is_some()
}

fn streaming_prefix_of(window: &Window, full: &str) -> bool {
    window.find_all("transcript-assistant").iter().any(|row| {
        row.label()
            .is_some_and(|text| text.len() > 4 && text != full && full.starts_with(text))
    })
}

fn main() {
    let Some(hermes) = spawn_hermes("e2e_busy") else {
        eprintln!("SKIPPED: e2e_busy requires HERMES_BIN, HERMES_PYTHON, and HERMES_SRC");
        return;
    };
    assert_eq!(hermes.model, "fake-model");

    let cache_dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("e2e-busy-cache");
    let _ = std::fs::remove_dir_all(&cache_dir);
    let server = format!("ws://127.0.0.1:{}", hermes.port);
    let endpoint = Endpoint::new(&server, hermes.token.clone()).expect("endpoint builds");
    let forgotten = Rc::new(Cell::new(false));

    let mut cx = headless();
    let opening = cx.update(|cx| {
        let ep = endpoint.clone();
        hermes_bot::open(
            endpoint,
            setup(&cache_dir, 11, move || Some(ep.clone()), &forgotten),
            cx,
        )
    });
    let handle = opened(&mut cx, opening);
    wait_until(&mut cx, handle, "the roster", |window| {
        window.try_find("roster-row-default").is_some() && window.try_find("link-banner").is_none()
    });

    send(&mut cx, handle, "start a slow answer");
    wait_until(&mut cx, handle, "the slow answer to stream", |window| {
        streaming_prefix_of(window, CUT_SHORT)
    });
    send(&mut cx, handle, "change of plan");
    wait_until(
        &mut cx,
        handle,
        "the reply to the message that cut in",
        |window| {
            assert!(window.try_find("prompt-queue").is_none());
            shows(window, CUT_IN) && window.try_find("composer-stop").is_none()
        },
    );
    cx.update_window(handle, |_, window, _| {
        assert!(
            !shows(window, CUT_SHORT),
            "the running answer is interrupted"
        );
        assert!(shows(window, "change of plan"));
        assert_eq!(counts(window), (2, 2));
    })
    .expect("window is open");
    screenshot(&mut cx, handle, "e2e-busy-interrupt.png");

    cx.update_window(handle, |_, window, cx| window.press("cmd-,", cx))
        .expect("window is open");
    wait_until(&mut cx, handle, "the settings modal", |window| {
        window.try_find("settings-busy").is_some()
    });
    cx.update_window(handle, |_, window, cx| window.click("settings-busy", cx))
        .expect("window is open");
    wait_until(&mut cx, handle, "the busy menu", |window| {
        window.try_find("settings-busy-queue").is_some()
    });
    cx.update_window(handle, |_, window, cx| {
        window.click("settings-busy-queue", cx);
        window.press("escape", cx);
    })
    .expect("window is open");
    wait_until(&mut cx, handle, "the settings modal to close", |window| {
        window.try_find("settings-modal").is_none()
    });

    send(&mut cx, handle, "another slow answer");
    wait_until(
        &mut cx,
        handle,
        "the second slow answer to stream",
        |window| streaming_prefix_of(window, RAN_OUT),
    );
    send(&mut cx, handle, "after that");
    wait_until(&mut cx, handle, "the waiting message", |window| {
        window.try_find("queue-cancel").is_some()
    });
    cx.update_window(handle, |_, window, _| {
        assert_eq!(counts(window).0, 3);
        assert!(window.find("queue-cancel").bounds().size.width < px(100.0));
    })
    .expect("window is open");
    screenshot(&mut cx, handle, "e2e-busy-waiting.png");
    wait_until(&mut cx, handle, "both queued answers", |window| {
        shows(window, RAN_OUT) && shows(window, WAITED) && window.try_find("prompt-queue").is_none()
    });
    cx.update_window(handle, |_, window, _| assert_eq!(counts(window), (4, 4)))
        .expect("window is open");
    screenshot(&mut cx, handle, "e2e-busy-queue.png");
}
