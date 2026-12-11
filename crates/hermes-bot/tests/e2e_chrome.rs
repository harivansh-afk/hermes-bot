#[expect(dead_code)]
#[path = "../../../fixtures/harness.rs"]
mod harness;
mod support;

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::{test::TestWindowExt as _, *};
use harness::spawn_hermes;
use hermes_net::Endpoint;
use support::{counts, headless, opened, screenshot, send, setup, wait_until};

const EXPECTED_CODE: &str = "fn greet() {\n    println!(\"chrome\");\n}";

fn main() {
    let Some(hermes) = spawn_hermes("e2e_chrome") else {
        eprintln!("SKIPPED: e2e_chrome requires HERMES_BIN, HERMES_PYTHON, and HERMES_SRC");
        return;
    };
    assert_eq!(hermes.model, "fake-model");

    let cache_dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("e2e-chrome-cache");
    let _ = std::fs::remove_dir_all(&cache_dir);
    let server = format!("ws://127.0.0.1:{}", hermes.port);
    let endpoint = Endpoint::new(&server, hermes.token.clone()).expect("endpoint builds");
    let forgotten = Rc::new(Cell::new(false));

    let mut cx = headless();
    let opening = cx.update(|cx| {
        let ep = endpoint.clone();
        hermes_bot::open(
            endpoint,
            setup(&cache_dir, 7, move || Some(ep.clone()), &forgotten),
            cx,
        )
    });
    let handle = opened(&mut cx, opening);

    wait_until(&mut cx, handle, "the roster", |window| {
        window.try_find("roster-row-default").is_some() && window.try_find("link-banner").is_none()
    });

    send(&mut cx, handle, "run tool and reply with code");

    wait_until(
        &mut cx,
        handle,
        "the live activity row with a step",
        |window| {
            window.try_find("transcript-working").is_some()
                && window
                    .try_find("transcript-working")
                    .is_some_and(|row| row.label() == Some("Running a command"))
        },
    );

    cx.update_window(handle, |_, window, cx| {
        assert!(
            window.find_all("transcript-tools").is_empty(),
            "tool rows must stay hidden"
        );
        let avatar = window.find("transcript-working-avatar").bounds();
        assert_eq!(avatar.size, size(px(28.0), px(28.0)));
        assert_eq!(window.find("transcript-working").expanded(), Some(false));
        assert!(window.try_find("step-list").is_none());
        window.click("transcript-working", cx);
        window.render_frame(cx);
        assert_eq!(window.find("transcript-working").expanded(), Some(true));
        assert!(window.try_find("step-list").is_some());
        let first_step = window.find(("step-row", 0usize));
        assert_eq!(first_step.label(), Some("terminal"));
        window.click("transcript-working", cx);
        window.render_frame(cx);
        assert_eq!(window.find("transcript-working").expanded(), Some(false));
        assert!(window.try_find("step-list").is_none());
    })
    .expect("window is open");

    wait_until(&mut cx, handle, "the fenced code reply", |window| {
        window.try_find("block-code").is_some() && window.try_find("transcript-working").is_none()
    });

    cx.update_window(handle, |_, window, cx| {
        assert_eq!(counts(window), (1, 1));
        assert!(
            window.find_all("transcript-tools").is_empty(),
            "tool rows must remain hidden after turn completes"
        );
        assert_eq!(window.find("block-code").label(), Some("rust"));
        assert_eq!(window.find("block-code-copy").label(), Some("Copy code"));
        let block = window.find("block-code").bounds();
        window.simulate_mouse_move(block.center(), cx);
        window.render_frame(cx);
        window.click("block-code-copy", cx);
        window.render_frame(cx);
        assert_eq!(window.find("block-code-copy").label(), Some("Copied"));
    })
    .expect("window is open");

    let copied = cx.update(|cx| cx.read_from_clipboard().and_then(|item| item.text()));
    assert_eq!(copied.as_deref(), Some(EXPECTED_CODE));

    screenshot(&mut cx, handle, "e2e-chrome.png");
    println!("E2E CHROME PASSED");
}
