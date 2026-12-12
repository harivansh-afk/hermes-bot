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
            endpoint.clone(),
            setup(&cache_dir, 7, move || Some(ep.clone()), &forgotten),
            cx,
        )
    });
    let handle = opened(&mut cx, opening);

    wait_until(&mut cx, handle, "the roster", |window| {
        window.try_find("roster-row-default").is_some() && window.try_find("link-banner").is_none()
    });

    send(&mut cx, handle, "run tool and reply with code");

    let mut frames = Vec::new();
    wait_until(
        &mut cx,
        handle,
        "the live activity row with a step",
        |window| {
            frames.push(frame(window));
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
        frames.push(frame(window));
        window.try_find("block-code").is_some()
            && window.try_find("composer-stop").is_none()
            && window.try_find("transcript-working").is_none()
            && window
                .find_all("transcript-assistant")
                .iter()
                .any(|row| row.label().is_some_and(|text| text.ends_with("\n```")))
    });
    assert_turn_in_place(&frames);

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
    cx.update_window(handle, |_, window, cx| {
        window.right_click("transcript-assistant", cx);
        window.render_frame(cx);
        window.click("ctx-copy", cx);
    })
    .unwrap();
    let copied = cx.update(|cx| cx.read_from_clipboard().and_then(|item| item.text()));
    assert_eq!(
        copied.unwrap(),
        format!("Done running the command:\n\n```rust\n{EXPECTED_CODE}\n```")
    );

    send(&mut cx, handle, "write a long reply");
    wait_until(&mut cx, handle, "the long reply", |window| {
        window.try_find("transcript-working").is_none()
            && window
                .find_all("transcript-assistant")
                .last()
                .and_then(|bubble| bubble.label())
                .is_some_and(|label| label.ends_with(LONG_REPLY_END))
    });
    copy_long_reply(&mut cx, handle);
    page_keys(&mut cx, handle);

    screenshot(&mut cx, handle, "e2e-chrome.png");

    let fresh_cache = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("e2e-chrome-fresh-cache");
    let _ = std::fs::remove_dir_all(&fresh_cache);
    let opening = cx.update(|cx| {
        let ep = endpoint.clone();
        hermes_bot::open(
            endpoint.clone(),
            setup(&fresh_cache, 8, move || Some(ep.clone()), &forgotten),
            cx,
        )
    });
    let fresh = opened(&mut cx, opening);
    let mut landed = None;
    wait_until(
        &mut cx,
        fresh,
        "the history of a chat opened cold",
        |window| {
            assert!(
                window.try_find("chat-empty").is_none(),
                "a chat with history never shows the empty state"
            );
            landed = long_reply_top(window);
            landed.is_some()
        },
    );
    copy_long_reply(&mut cx, fresh);
    for _ in 0..20 {
        cx.update_window(fresh, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(long_reply_top(window), landed, "history appears in place");
        })
        .expect("window is open");
        std::thread::sleep(std::time::Duration::from_millis(20));
        cx.advance_clock(std::time::Duration::from_millis(20));
    }
    println!("E2E CHROME PASSED");
}

const LONG_REPLY_END: &str = "Paragraph 80 of the long reply.";

fn copy_long_reply(cx: &mut HeadlessAppContext, handle: AnyWindowHandle) {
    cx.update_window(handle, |_, window, cx| {
        let viewport = window.find("transcript").bounds();
        let position = viewport.center();
        window.dispatch_event(
            MouseDownEvent {
                button: MouseButton::Right,
                position,
                modifiers: Modifiers::default(),
                click_count: 1,
                first_mouse: false,
            }
            .to_platform_input(),
            cx,
        );
        window.render_frame(cx);
        let menu = window.find("message-context-menu").bounds();
        assert!(viewport.contains(&menu.center()));
        window.click("ctx-copy", cx);
        window.render_frame(cx);
    })
    .unwrap();
    let expected = (1..=80)
        .map(|n| format!("Paragraph {n} of the long reply."))
        .collect::<Vec<_>>()
        .join("\n\n");
    let copied = cx.update(|cx| cx.read_from_clipboard().and_then(|item| item.text()));
    assert_eq!(copied.as_deref(), Some(expected.as_str()));
}

fn long_reply_top(window: &Window) -> Option<Pixels> {
    window
        .find_all("transcript-assistant")
        .into_iter()
        .find(|bubble| {
            bubble
                .label()
                .is_some_and(|label| label.ends_with(LONG_REPLY_END))
        })
        .map(|bubble| bubble.bounds().top())
}

fn press(
    cx: &mut HeadlessAppContext,
    handle: AnyWindowHandle,
    key: &str,
) -> (Option<Pixels>, bool) {
    cx.update_window(handle, |_, window, cx| {
        window.press(key, cx);
        window.render_frame(cx);
        window.render_frame(cx);
        (
            long_reply_top(window),
            window
                .find_all("transcript-user")
                .iter()
                .any(|bubble| bubble.label() == Some("run tool and reply with code")),
        )
    })
    .expect("window is open")
}

fn page_keys(cx: &mut HeadlessAppContext, handle: AnyWindowHandle) {
    let (bottom, page) = cx
        .update_window(handle, |_, window, cx| {
            window.click("composer-input", cx);
            window.render_frame(cx);
            let page = window.find("transcript").bounds().size.height - px(40.0);
            (
                long_reply_top(window).expect("the long reply is visible"),
                page,
            )
        })
        .expect("window is open");

    let (top, _) = press(cx, handle, "pageup");
    assert_eq!(
        top,
        Some(bottom + page),
        "page up scrolls by the viewport minus 40"
    );
    let (top, _) = press(cx, handle, "pageup");
    assert_eq!(
        top,
        Some(bottom + page + page),
        "a second page up scrolls again"
    );
    let (top, _) = press(cx, handle, "pagedown");
    assert_eq!(
        top,
        Some(bottom + page),
        "page down scrolls back by one page"
    );

    for (to_top, to_bottom) in [("home", "end"), ("cmd-up", "cmd-down")] {
        let (_, first_visible) = press(cx, handle, to_top);
        assert!(first_visible, "{to_top} shows the first message");
        let (top, _) = press(cx, handle, to_bottom);
        assert_eq!(
            top,
            Some(bottom),
            "{to_bottom} returns to the newest message"
        );
    }

    cx.update_window(handle, |_, window, cx| {
        window.input("first line\nsecond line", cx);
        window.render_frame(cx);
    })
    .expect("window is open");
    let mut last = None;
    wait_until(
        cx,
        handle,
        "the composer to settle on two lines",
        |window| {
            let now = Some(window.find("composer").bounds().size.height);
            now > Some(px(44.0)) && std::mem::replace(&mut last, now) == now
        },
    );
    let grown = cx
        .update_window(handle, |_, window, _| long_reply_top(window))
        .expect("window is open");
    let (top, _) = press(cx, handle, "pageup");
    assert_eq!(top, grown, "page up stays in a multi-line composer");
    let (top, _) = press(cx, handle, "home");
    assert_eq!(top, grown, "home stays in a multi-line composer");
}

type Frame = (Option<Pixels>, Option<Pixels>, Option<Pixels>);

fn frame(window: &Window) -> Frame {
    let top = |id: &'static str| {
        window
            .find_all(id)
            .into_iter()
            .last()
            .map(|el| el.bounds().top())
    };
    (
        top("transcript-user"),
        top("transcript-working"),
        top("transcript-assistant"),
    )
}

fn assert_turn_in_place(frames: &[Frame]) {
    for pair in frames.windows(2) {
        if let (Some(before), Some(after)) = (pair[0].0, pair[1].0) {
            assert!(after <= before, "the sent message moved down: {pair:?}");
        }
    }
    let first_reply = frames
        .iter()
        .position(|frame| frame.2.is_some())
        .expect("the reply appeared");
    let working = frames[..first_reply]
        .iter()
        .rev()
        .find_map(|frame| frame.1)
        .expect("the working row came before the reply");
    for frame in &frames[first_reply..] {
        assert_eq!(
            frame.2,
            Some(working),
            "the reply takes the working row's place and stays there"
        );
    }
}
