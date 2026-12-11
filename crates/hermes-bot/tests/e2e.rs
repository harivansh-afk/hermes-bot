#[path = "../../../fixtures/harness.rs"]
mod harness;
mod support;

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Instant;

use gpui_kit::{
    test::{TestQueryExt as _, TestWindowExt as _},
    *,
};
use harness::{DropProxy, spawn_hermes};
use hermes_net::Endpoint;
use support::{POLL, STEP_TIMEOUT, counts, headless, opened, screenshot, send, setup, wait_until};

const HELLO: &str = "Hello from the end to end test.";
const PRINTED: &str = "The command printed e2e.";
const APPROVED: &str = "The approved command finished.";
const STOPPED: &str =
    "This last stream is stopped by the stop button long before it can reach its final word.";
const STREAMED: &str =
    "This stream survives a dropped socket and still ends with every word in place.";
const BAD_SERVER: &str = "ftp://x";
const READY: &str = "The new bot is ready.";
const HOST: &str = "127.0.0.1";
const UNREACHABLE: &str = "ws://127.0.0.1:1";
const OFFLINE: &str = "Offline. Showing saved messages.";
const SIGN_IN_AGAIN: &str = "Sign-in needed. Sign out in Settings and sign in again.";

fn banner_is(window: &Window, label: &str) -> bool {
    window
        .try_find("link-banner")
        .is_some_and(|banner| banner.label() == Some(label))
}

fn shows(window: &Window, label: &str) -> bool {
    window.try_find_by_label(label).is_some()
}

fn cached(dir: &std::path::Path, text: &str) -> bool {
    let Ok(chats) = std::fs::read_dir(dir.join("bots")) else {
        return false;
    };
    chats
        .filter_map(|entry| std::fs::read_to_string(entry.ok()?.path()).ok())
        .any(|chat| chat.contains(text))
}

fn wait_for_window(
    cx: &mut HeadlessAppContext,
    what: &str,
    mut wanted: impl FnMut(&[AnyWindowHandle]) -> Option<AnyWindowHandle>,
) -> AnyWindowHandle {
    let deadline = Instant::now() + STEP_TIMEOUT;
    loop {
        cx.run_until_parked();
        let windows = cx.update(|cx| cx.windows());
        if let Some(found) = wanted(&windows) {
            return found;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        thread::sleep(POLL);
    }
}

fn click(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, id: impl Into<ElementId>) {
    cx.update_window(handle, |_, window, cx| window.click(id, cx))
        .expect("window is open");
}

fn type_and_enter(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, text: &str) {
    cx.update_window(handle, |_, window, cx| {
        window.input(text, cx);
        window.press("enter", cx);
    })
    .expect("window is open");
}

fn create_and_use_a_bot(cx: &mut HeadlessAppContext, handle: AnyWindowHandle) {
    click(cx, handle, "sidebar-new-bot");
    wait_until(cx, handle, "the new bot dialog", |window| {
        window.try_find("new-bot").is_some()
    });
    type_and_enter(cx, handle, "helper");
    wait_until(cx, handle, "the created bot", |window| {
        window.try_find("new-bot").is_none()
            && window
                .try_find("roster-row-helper")
                .is_some_and(|row| row.selected() == Some(true))
    });
    cx.update_window(handle, |_, window, _| {
        assert_eq!(window.find("chat-empty").label(), Some("helper"));
        assert_eq!(window.find("roster-row-default").selected(), Some(false));
    })
    .expect("window is open");
    send(cx, handle, "are you there");
    wait_until(cx, handle, "the new bot's reply", |window| {
        shows(window, READY)
    });

    click(cx, handle, "sidebar-new-bot");
    wait_until(cx, handle, "the new bot dialog", |window| {
        window.try_find("new-bot").is_some()
    });
    type_and_enter(cx, handle, "helper");
    wait_until(cx, handle, "the refused name", |window| {
        window
            .try_find("new-bot-error")
            .is_some_and(|error| error.label() == Some("A profile named 'helper' already exists."))
    });
    cx.update_window(handle, |_, window, cx| window.press("escape", cx))
        .expect("window is open");
    wait_until(cx, handle, "the dialog to close", |window| {
        window.try_find("new-bot").is_none()
    });
}

fn search_details_and_plugins(cx: &mut HeadlessAppContext, handle: AnyWindowHandle) {
    cx.update_window(handle, |_, window, cx| {
        window.click("sidebar-search-input", cx);
        window.input("help", cx);
    })
    .expect("window is open");
    wait_until(cx, handle, "the filtered roster", |window| {
        window.try_find("roster-row-default").is_none()
            && window.try_find("roster-row-helper").is_some()
    });
    cx.update_window(handle, |_, window, cx| window.press("escape", cx))
        .expect("window is open");
    wait_until(cx, handle, "the full roster", |window| {
        window.try_find("roster-row-default").is_some()
    });

    click(cx, handle, "chat-header-identity");
    wait_until(cx, handle, "the routines of a bot without any", |window| {
        window.try_find("inspector-no-routines").is_some()
            && window
                .try_find("inspector-close")
                .is_some_and(|close| close.visible())
    });
    click(cx, handle, "inspector-close");

    click(cx, handle, "sidebar-plugins");
    wait_until(cx, handle, "the plugin list", |window| {
        window.try_find(("plugin-row", 0usize)).is_some()
    });

    click(cx, handle, "roster-row-default");
    wait_until(cx, handle, "the first bot's chat", |window| {
        window.find("roster-row-default").selected() == Some(true)
            && shows(window, "stream and stop")
    });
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
    let server = format!("ws://127.0.0.1:{}", proxy.port);
    let forgotten = Rc::new(Cell::new(false));

    let mut cx = headless();
    let emptied = Rc::new(Cell::new(false));
    cx.update(|cx| {
        let emptied = emptied.clone();
        cx.on_window_closed(move |cx, _| {
            if cx.windows().is_empty() {
                emptied.set(true);
            }
        })
        .detach();
    });
    let asking = cx.update(|cx| hermes_bot::ask(setup(&cache_dir, 1, || None, &forgotten), cx));
    let connect = opened(&mut cx, asking);
    cx.update_window(connect, |_, window, cx| {
        window.click("connect-url", cx);
        window.input(&server, cx);
        window.click("connect-token", cx);
        window.input("not-the-token", cx);
        window.press("enter", cx);
    })
    .expect("window is open");
    let stranger = wait_for_window(
        &mut cx,
        "the window of a wrong token",
        |windows| match windows {
            [only] if *only != connect => Some(*only),
            _ => None,
        },
    );
    wait_until(&mut cx, stranger, "the refused token", |window| {
        banner_is(window, SIGN_IN_AGAIN)
    });
    click(&mut cx, stranger, "sidebar-account");
    wait_until(&mut cx, stranger, "the settings page", |window| {
        window.try_find("settings-sign-out").is_some()
    });
    cx.update_window(stranger, |_, window, cx| {
        assert_eq!(
            window.find("settings-status").label(),
            Some("Sign-in needed")
        );
        window.click("settings-sign-out", cx);
    })
    .expect("window is open");
    let connect = wait_for_window(
        &mut cx,
        "the connect window to return",
        |windows| match windows {
            [only] if *only != stranger => Some(*only),
            _ => None,
        },
    );
    assert!(
        forgotten.replace(false),
        "sign out kept the refused account"
    );

    cx.update_window(connect, |_, window, cx| {
        window.click("connect-url", cx);
        window.input(BAD_SERVER, cx);
        window.click("connect-token", cx);
        window.input(&hermes.token, cx);
        window.press("enter", cx);
    })
    .expect("window is open");
    wait_until(&mut cx, connect, "the refused address", |window| {
        window.try_find("connect-error").is_some()
    });
    assert_eq!(cx.update(|cx| cx.windows()), [connect]);
    cx.update_window(connect, |_, window, cx| {
        window.click("connect-url", cx);
        for _ in BAD_SERVER.chars() {
            window.press("backspace", cx);
        }
        window.input(&server, cx);
        window.press("enter", cx);
    })
    .expect("window is open");
    let handle = wait_for_window(
        &mut cx,
        "the connect window to close",
        |windows| match windows {
            [only] if *only != connect => Some(*only),
            _ => None,
        },
    );
    assert!(!emptied.get(), "connecting left the app with no window");

    wait_until(&mut cx, handle, "the roster", |window| {
        window.try_find("roster-row-default").is_some() && window.try_find("link-banner").is_none()
    });
    cx.update_window(handle, |_, window, _| {
        assert_eq!(window.find("roster-row-default").selected(), Some(true));
        assert_eq!(
            window.find("chat-header-name").bounds().size.height,
            px(20.0)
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
        assert!(window.find_all("transcript-tools").is_empty());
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

    send(&mut cx, handle, "stream and stop");
    wait_until(&mut cx, handle, "the stream to stop", |window| {
        let streaming = window.find_all("transcript-assistant").iter().any(|row| {
            row.label()
                .is_some_and(|text| !text.is_empty() && STOPPED.starts_with(text))
        });
        streaming && window.try_find("composer-stop").is_some()
    });
    cx.update_window(handle, |_, window, cx| window.click("composer-stop", cx))
        .expect("window is open");
    wait_until(&mut cx, handle, "the stopped turn", |window| {
        window.try_find("composer-stop").is_none() && window.try_find("composer-send").is_some()
    });
    cx.update_window(handle, |_, window, _| {
        assert!(shows(window, "stream and stop"));
        assert!(!shows(window, STOPPED));
    })
    .expect("window is open");

    create_and_use_a_bot(&mut cx, handle);
    search_details_and_plugins(&mut cx, handle);

    let deadline = Instant::now() + STEP_TIMEOUT;
    while !cached(&cache_dir, "stream and stop") {
        cx.run_until_parked();
        assert!(Instant::now() < deadline, "the cache was never written");
        thread::sleep(POLL);
    }
    let unreachable = Endpoint::new(UNREACHABLE, "token".to_owned()).expect("endpoint builds");
    let reopening = cx.update(|cx| {
        let recall = move || Some(unreachable.clone());
        let setup = setup(&cache_dir, 2, recall, &forgotten);
        hermes_bot::reopen(HOST.to_owned(), setup, cx)
    });
    let offline = opened(&mut cx, reopening);
    wait_until(&mut cx, offline, "the cached window offline", |window| {
        window.try_find("roster-row-default").is_some()
            && window.try_find("roster-row-helper").is_some()
            && shows(window, "stream and stop")
            && banner_is(window, OFFLINE)
    });
    cx.update_window(offline, |_, window, _| {
        assert!(shows(window, STREAMED));
        let newest = window
            .try_find_by_label("stream and stop")
            .expect("the newest row is rendered")
            .bounds();
        let composer = window.find("composer-input").bounds();
        assert!(
            newest.top() > px(0.0) && newest.bottom() < composer.top(),
            "the saved chat opens at its newest row: {newest:?} above {composer:?}"
        );
        window.remove_window();
    })
    .expect("window is open");

    let asked_keychain = Arc::new(AtomicBool::new(false));
    let reopening = cx.update(|cx| {
        let asked = asked_keychain.clone();
        let recall = move || {
            asked.store(true, Ordering::SeqCst);
            None
        };
        let setup = setup(&cache_dir, 3, recall, &forgotten);
        hermes_bot::reopen(HOST.to_owned(), setup, cx)
    });
    assert!(
        !asked_keychain.load(Ordering::SeqCst),
        "reopening waited for the Keychain"
    );
    let tokenless = opened(&mut cx, reopening);
    wait_until(&mut cx, tokenless, "the missing token banner", |window| {
        shows(window, "stream and stop") && banner_is(window, SIGN_IN_AGAIN)
    });
    cx.update_window(tokenless, |_, window, _| window.remove_window())
        .expect("window is open");

    cx.update_window(handle, |_, window, cx| window.click("sidebar-account", cx))
        .expect("window is open");
    wait_until(&mut cx, handle, "the settings page", |window| {
        window.try_find("settings-sign-out").is_some()
    });
    cx.update_window(handle, |_, window, cx| {
        assert_eq!(window.find("settings-server").label(), Some(HOST));
        window.click("settings-sign-out", cx);
    })
    .expect("window is open");
    let connect = wait_for_window(
        &mut cx,
        "the app window to close",
        |windows| match windows {
            [only] if *only != handle => Some(*only),
            _ => None,
        },
    );
    wait_until(&mut cx, connect, "the connect view", |window| {
        window.try_find("connect-url").is_some()
    });
    assert!(forgotten.get(), "sign out kept the saved account");
    assert!(!cache_dir.exists(), "sign out kept the cache");
    assert!(!emptied.get(), "the app was left with no window");
    drop(proxy);
    drop(hermes);
    println!("E2E PASSED");
}
