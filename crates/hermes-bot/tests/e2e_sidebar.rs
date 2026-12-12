#[path = "../../../fixtures/harness.rs"]
mod harness;
mod support;

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::thread;
use std::time::{Duration, Instant};

use async_channel::bounded;
use futures_lite::future::block_on;
use gpui_kit::{
    test::{TestQueryExt as _, TestWindowExt as _},
    *,
};
use harness::{DropProxy, spawn_hermes};
use hermes_net::{Command, Endpoint};
use hermes_proto::{Call, ConnState, Output, ProfileRow, Reply};
use support::{POLL, STEP_TIMEOUT, counts, headless, opened, send, setup, wait_until};

fn fetch_profiles(endpoint: &Endpoint) -> Vec<ProfileRow> {
    let endpoint = endpoint.clone();
    let (cmd_tx, cmd_rx) = bounded(16);
    let (out_tx, out_rx) = bounded(64);
    let net_handle = thread::spawn(move || {
        block_on(hermes_net::run(endpoint, cmd_rx, out_tx));
    });
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut call_id = None;
    let mut result = None;
    while Instant::now() < deadline {
        match out_rx.try_recv() {
            Ok(Output::State(ConnState::Ready)) if call_id.is_none() => {
                let (cmd, id_rx) = Command::send(Call::ProfilesList);
                let _ = cmd_tx.try_send(cmd);
                call_id = id_rx.recv_blocking().ok();
            }
            Ok(Output::Reply {
                call_id: rid,
                reply: Ok(Reply::ProfilesList(list)),
            }) if Some(rid) == call_id => {
                result = Some(list.profiles);
                break;
            }
            Ok(_) => {}
            Err(_) => thread::sleep(POLL),
        }
    }
    cmd_tx.close();
    let _ = net_handle.join();
    result.expect("profiles.list reply from isolated Hermes")
}

const PROFILE_POLL: Duration = Duration::from_millis(150);

fn wait_for_profile(
    cx: &mut HeadlessAppContext,
    endpoint: &Endpoint,
    name: &str,
    what: &str,
    predicate: impl Fn(&ProfileRow) -> bool,
) -> ProfileRow {
    let deadline = Instant::now() + STEP_TIMEOUT;
    loop {
        cx.run_until_parked();
        let profiles = fetch_profiles(endpoint);
        if let Some(row) = profiles
            .into_iter()
            .find(|p| p.name == name && predicate(p))
        {
            return row;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        thread::sleep(PROFILE_POLL);
        cx.advance_clock(PROFILE_POLL);
    }
}

fn wait_for_history(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, what: &str) {
    let start = Instant::now();
    wait_until(cx, handle, what, |window| {
        window
            .try_find_by_label("Hello from the end to end test.")
            .is_some()
    });
    eprintln!("{what}: {:?}", start.elapsed());
}

fn find_side_chat_id(window: &Window, skip: &str) -> Option<String> {
    window
        .find_all_by_role(Role::Button)
        .into_iter()
        .find_map(|el| {
            let id = el.path().last()?.to_string();
            let sid = id.strip_prefix("chat-row-")?;
            (el.label() != Some("Bot Chat") && sid != skip).then(|| sid.to_owned())
        })
}

fn find_bot_chat_id(window: &Window) -> Option<String> {
    window
        .find_all_by_role(Role::Button)
        .into_iter()
        .find_map(|el| {
            let id = el.path().last()?.to_string();
            let sid = id.strip_prefix("chat-row-")?;
            (el.label() == Some("Bot Chat")).then(|| sid.to_owned())
        })
}

fn click(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, id: impl Into<ElementId>) {
    cx.update_window(handle, |_, window, cx| window.click(id, cx))
        .expect("window is open");
}

fn wait_settled(
    cx: &mut HeadlessAppContext,
    handle: AnyWindowHandle,
    what: &str,
    id: &'static str,
) {
    let mut last = None;
    wait_until(cx, handle, what, |window| {
        let bounds = window
            .try_find(id)
            .filter(|element| element.visible())
            .map(|element| element.bounds());
        let settled = bounds.is_some() && bounds == last;
        last = bounds;
        settled
    });
}

fn right_click(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, id: impl Into<ElementId>) {
    cx.update_window(handle, |_, window, cx| window.right_click(id, cx))
        .expect("window is open");
}

#[core::prelude::v1::test]
fn e2e_sidebar() {
    let Some(hermes) = spawn_hermes("e2e") else {
        eprintln!("SKIPPED: e2e_sidebar requires HERMES_BIN, HERMES_PYTHON, and HERMES_SRC");
        return;
    };
    assert_eq!(hermes.model, "fake-model");

    let proxy = DropProxy::start(hermes.port);
    assert!(proxy.port > 0);
    proxy.drop_socket();
    drop(proxy);
    let endpoint = Endpoint::new(
        &format!("ws://127.0.0.1:{}", hermes.port),
        hermes.token.clone(),
    )
    .expect("endpoint builds");
    let direct = endpoint.clone();
    let cache1 = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("e2e-sidebar-cache-1");
    let cache2 = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("e2e-sidebar-cache-2");
    let _ = std::fs::remove_dir_all(&cache1);
    let _ = std::fs::remove_dir_all(&cache2);
    let forgotten = Rc::new(Cell::new(false));

    let mut cx = headless();
    let warming = cx.update(|cx| {
        let ep = endpoint.clone();
        hermes_bot::open(
            ep.clone(),
            setup(&cache1, 10, move || Some(ep.clone()), &forgotten),
            cx,
        )
    });
    let warm = opened(&mut cx, warming);
    wait_until(&mut cx, warm, "roster to load", |window| {
        window.try_find("roster-row-default").is_some() && window.try_find("link-banner").is_none()
    });
    send(&mut cx, warm, "say hello");
    wait_until(&mut cx, warm, "Bot Chat reply", |window| {
        window
            .try_find_by_label("Hello from the end to end test.")
            .is_some()
    });
    cx.update_window(warm, |_, window, _| window.remove_window())
        .expect("close warm-up window");
    cx.run_until_parked();

    let opening = cx.update(|cx| {
        let ep = endpoint.clone();
        hermes_bot::open(
            ep.clone(),
            setup(&cache1, 10, move || Some(ep.clone()), &forgotten),
            cx,
        )
    });
    let handle = opened(&mut cx, opening);

    wait_until(&mut cx, handle, "roster to load", |window| {
        window.try_find("sidebar-pinned").is_some()
            && window
                .within("sidebar-pinned")
                .try_find("roster-row-default")
                .is_some()
            && window.try_find("link-banner").is_none()
    });
    cx.update_window(handle, |_, window, _| {
        assert!(window.try_find("sidebar-chats-reveal-default").is_none());
    })
    .expect("window open");
    wait_for_history(
        &mut cx,
        handle,
        "Bot Chat history after restart from cache, no click",
    );

    right_click(&mut cx, handle, "roster-row-default");
    wait_until(&mut cx, handle, "New chat in the bot menu", |window| {
        window.try_find("ctx-bot-new-chat").is_some()
    });
    click(&mut cx, handle, "ctx-bot-new-chat");
    wait_until(
        &mut cx,
        handle,
        "new conversation without an empty sidebar entry",
        |window| window.try_find("chat-empty").is_some() && find_side_chat_id(window, "").is_none(),
    );
    cx.update_window(handle, |_, window, cx| {
        window.click("composer-input", cx);
        window.input("keep this draft", cx);
    })
    .expect("window open");
    let mut first_sid = String::new();
    wait_until(&mut cx, handle, "first side chat from the menu", |window| {
        if let Some(sid) = find_side_chat_id(window, "") {
            first_sid = sid;
            true
        } else {
            false
        }
    });
    wait_settled(
        &mut cx,
        handle,
        "the chat list settles",
        "sidebar-chats-reveal-default",
    );

    let bot_chat_id = cx
        .update_window(handle, |_, window, _| find_bot_chat_id(window))
        .expect("window open")
        .expect("Bot Chat row");
    right_click(&mut cx, handle, "roster-row-default");
    wait_until(
        &mut cx,
        handle,
        "Copy conversation ID in the bot menu",
        |window| window.try_find("ctx-bot-copy-id").is_some(),
    );
    click(&mut cx, handle, "ctx-bot-copy-id");
    assert_eq!(
        cx.update(|cx| cx.read_from_clipboard().and_then(|c| c.text())),
        Some(bot_chat_id.clone()),
        "the bot menu copies the Bot Chat session id"
    );
    right_click(
        &mut cx,
        handle,
        SharedString::from(format!("chat-row-{bot_chat_id}")),
    );
    wait_until(&mut cx, handle, "Bot Chat context menu", |window| {
        window.try_find("context-menu").is_some()
    });
    cx.update_window(handle, |_, window, cx| {
        assert!(window.try_find("ctx-chat-delete").is_none());
        window.press("escape", cx);
    })
    .expect("window open");
    wait_until(&mut cx, handle, "the menu closes", |window| {
        window.try_find("context-menu").is_none()
    });

    click(&mut cx, handle, "sidebar-new-chat");
    wait_until(
        &mut cx,
        handle,
        "empty composer in the second chat",
        |window| {
            window.try_find("composer-state-send-ready").is_none()
                && window.try_find("chat-empty").is_some()
        },
    );
    send(&mut cx, handle, "say hello");
    let mut side_sid = String::new();
    wait_until(&mut cx, handle, "created side chat", |window| {
        if let Some(sid) = find_side_chat_id(window, &first_sid) {
            side_sid = sid;
            true
        } else {
            false
        }
    });
    let side_row_id = SharedString::from(format!("chat-row-{side_sid}"));

    wait_until(&mut cx, handle, "side chat reply", |window| {
        counts(window) == (1, 1)
    });

    right_click(&mut cx, handle, side_row_id.clone());
    wait_until(&mut cx, handle, "side chat context menu", |window| {
        window.try_find("ctx-chat-rename").is_some()
            && window.try_find("ctx-chat-pin").is_some()
            && window.try_find("ctx-chat-unread").is_some()
            && window.try_find("ctx-chat-delete").is_some()
    });
    click(&mut cx, handle, "ctx-chat-rename");
    wait_until(&mut cx, handle, "inline chat rename input", |window| {
        window.try_find("chat-rename-input").is_some()
    });
    cx.update_window(handle, |_, window, cx| {
        window.input("Release Notes", cx);
        window.press("enter", cx);
    })
    .expect("window open");
    wait_until(&mut cx, handle, "renamed chat row", |window| {
        window
            .try_find(side_row_id.clone())
            .is_some_and(|el| el.label() == Some("Release Notes"))
    });

    right_click(&mut cx, handle, side_row_id.clone());
    wait_until(&mut cx, handle, "pin option", |window| {
        window.try_find("ctx-chat-pin").is_some()
    });
    click(&mut cx, handle, "ctx-chat-pin");
    let pinned_id = SharedString::from(format!("chat-pinned-{side_sid}"));
    wait_until(&mut cx, handle, "pin icon on side chat", |window| {
        window.try_find(pinned_id.clone()).is_some()
    });
    right_click(&mut cx, handle, side_row_id.clone());
    wait_until(&mut cx, handle, "pinned state reflects Unpin", |window| {
        window
            .try_find("ctx-chat-pin")
            .is_some_and(|el| el.label() == Some("Unpin"))
    });
    click(&mut cx, handle, "ctx-chat-unread");
    let unread_id = SharedString::from(format!("chat-unread-{side_sid}"));
    wait_until(&mut cx, handle, "unread dot on side chat", |window| {
        window.try_find(unread_id.clone()).is_some()
    });

    right_click(&mut cx, handle, side_row_id.clone());
    wait_until(&mut cx, handle, "delete option", |window| {
        window.try_find("ctx-chat-delete").is_some()
    });
    click(&mut cx, handle, "ctx-chat-delete");
    wait_until(&mut cx, handle, "delete confirm dialog", |window| {
        window.try_find("confirm-dialog").is_some()
    });
    click(&mut cx, handle, "confirm-accept");
    wait_until(&mut cx, handle, "side chat deleted", |window| {
        window.try_find(side_row_id.clone()).is_none()
    });

    right_click(
        &mut cx,
        handle,
        SharedString::from(format!("chat-row-{first_sid}")),
    );
    wait_until(&mut cx, handle, "delete on the first side chat", |window| {
        window.try_find("ctx-chat-delete").is_some()
    });
    click(&mut cx, handle, "ctx-chat-delete");
    wait_until(&mut cx, handle, "delete confirm dialog", |window| {
        window.try_find("confirm-dialog").is_some()
    });
    click(&mut cx, handle, "confirm-accept");
    wait_until(
        &mut cx,
        handle,
        "the last side chat gone collapses the list",
        |window| window.try_find("sidebar-chats-reveal-default").is_none(),
    );

    click(&mut cx, handle, "chat-header-identity");
    wait_settled(
        &mut cx,
        handle,
        "the details avatar settles",
        "inspector-avatar",
    );
    click(&mut cx, handle, "inspector-avatar");
    wait_until(&mut cx, handle, "avatar editor dialog", |window| {
        window.try_find("avatar-editor").is_some()
    });
    click(&mut cx, handle, "avatar-editor-shape-heart");
    click(&mut cx, handle, "avatar-editor-color-cyan");
    click(&mut cx, handle, "avatar-editor-save");
    wait_until(&mut cx, handle, "avatar editor closed", |window| {
        window.try_find("avatar-editor").is_none()
    });

    let default_profile = wait_for_profile(
        &mut cx,
        &direct,
        "default",
        "server look on default",
        |row| {
            let Some(meta) = row.ui_meta.as_ref() else {
                return false;
            };
            meta["hermes-bot"]["shape"] == serde_json::json!("heart")
                && meta["hermes-bot"]["color"] == serde_json::json!("cyan")
                && meta["hermes-bots"]["shape"] == serde_json::json!("drop")
                && meta["hermes-bots"]["color"] == serde_json::json!("cyan")
        },
    );
    assert_ne!(
        default_profile.ui_meta.as_ref().unwrap()["hermes-bot"]["pinned"],
        serde_json::json!(true)
    );

    right_click(&mut cx, handle, "roster-row-default");
    wait_until(&mut cx, handle, "Unpin on the default bot", |window| {
        window
            .try_find("ctx-bot-pin")
            .is_some_and(|el| el.label() == Some("Unpin"))
    });
    click(&mut cx, handle, "ctx-bot-pin");
    let default_is_row = |window: &mut Window| {
        window.try_find("roster-row-default").is_some()
            && window.try_find("sidebar-pinned").is_none_or(|_| {
                window
                    .within("sidebar-pinned")
                    .try_find("roster-row-default")
                    .is_none()
            })
    };
    wait_until(
        &mut cx,
        handle,
        "the unpinned default bot is a row",
        |window| default_is_row(window),
    );
    wait_for_profile(
        &mut cx,
        &direct,
        "default",
        "server unpin on default",
        |row| {
            row.ui_meta
                .as_ref()
                .is_some_and(|meta| meta["hermes-bot"]["pinned"] == serde_json::json!(false))
        },
    );
    cx.update_window(handle, |_, window, _| window.remove_window())
        .expect("close window before restart");
    cx.run_until_parked();

    let restarting = cx.update(|cx| {
        let ep = endpoint.clone();
        hermes_bot::open(
            ep.clone(),
            setup(&cache1, 10, move || Some(ep.clone()), &forgotten),
            cx,
        )
    });
    let handle = opened(&mut cx, restarting);
    cx.update_window(handle, |_, window, _| {
        assert!(
            default_is_row(window),
            "the cache keeps the default unpinned"
        );
    })
    .expect("window open");
    wait_until(
        &mut cx,
        handle,
        "the default bot is still a row once online",
        |window| default_is_row(window) && window.try_find("link-banner").is_none(),
    );
    wait_for_history(
        &mut cx,
        handle,
        "Bot Chat history with the default unpinned",
    );
    right_click(&mut cx, handle, "roster-row-default");
    wait_until(&mut cx, handle, "Pin on the default bot", |window| {
        window
            .try_find("ctx-bot-pin")
            .is_some_and(|el| el.label() == Some("Pin"))
    });
    click(&mut cx, handle, "ctx-bot-pin");
    wait_until(
        &mut cx,
        handle,
        "the default bot is a tile again",
        |window| !default_is_row(window),
    );
    wait_for_profile(
        &mut cx,
        &direct,
        "default",
        "server pin on default",
        |row| {
            row.ui_meta
                .as_ref()
                .is_some_and(|meta| meta["hermes-bot"]["pinned"] == serde_json::json!(true))
        },
    );

    cx.update_window(handle, |_, window, _| window.remove_window())
        .expect("close first window");
    cx.run_until_parked();

    let reopening = cx.update(|cx| {
        let ep = endpoint.clone();
        hermes_bot::open(
            ep.clone(),
            setup(&cache2, 20, move || Some(ep.clone()), &forgotten),
            cx,
        )
    });
    let handle2 = opened(&mut cx, reopening);
    wait_until(
        &mut cx,
        handle2,
        "default bot is still a pinned tile after restart",
        |window| {
            window.try_find("sidebar-pinned").is_some()
                && window
                    .within("sidebar-pinned")
                    .try_find("roster-row-default")
                    .is_some()
                && window.try_find("link-banner").is_none()
        },
    );

    wait_for_history(
        &mut cx,
        handle2,
        "Bot Chat history on a fresh cache, no click",
    );

    click(&mut cx, handle2, "sidebar-new-bot");
    wait_until(&mut cx, handle2, "new bot dialog", |window| {
        window.try_find("new-bot").is_some()
            && window.try_find("new-bot-shape-star").is_some()
            && window.try_find("new-bot-color-violet").is_some()
    });
    cx.update_window(handle2, |_, window, cx| {
        window.input("sparky", cx);
        window.click("new-bot-shape-star", cx);
        window.click("new-bot-color-violet", cx);
        window.click("new-bot-create", cx);
    })
    .expect("window open");
    wait_until(&mut cx, handle2, "created sparky bot", |window| {
        window.try_find("new-bot").is_none() && window.try_find("roster-row-sparky").is_some()
    });

    let sparky = wait_for_profile(
        &mut cx,
        &direct,
        "sparky",
        "ui_meta keys on created bot",
        |row| {
            let Some(meta) = row.ui_meta.as_ref() else {
                return false;
            };
            meta["hermes-bot"]["shape"] == serde_json::json!("star")
                && meta["hermes-bot"]["color"] == serde_json::json!("violet")
                && meta["hermes-bots"]["shape"] == serde_json::json!("blob")
                && meta["hermes-bots"]["color"] == serde_json::json!("violet")
        },
    );
    let meta = sparky.ui_meta.expect("sparky ui_meta");
    assert_eq!(meta["hermes-bot"]["shape"], serde_json::json!("star"));
    assert_eq!(meta["hermes-bot"]["color"], serde_json::json!("violet"));
    assert_eq!(meta["hermes-bots"]["shape"], serde_json::json!("blob"));
    assert_eq!(meta["hermes-bots"]["color"], serde_json::json!("violet"));

    right_click(&mut cx, handle2, "roster-row-sparky");
    wait_until(&mut cx, handle2, "Pin on sparky", |window| {
        window.try_find("ctx-bot-pin").is_some()
    });
    click(&mut cx, handle2, "ctx-bot-pin");
    wait_until(&mut cx, handle2, "sparky pinned", |window| {
        window
            .within("sidebar-pinned")
            .try_find("roster-row-sparky")
            .is_some()
    });
    wait_for_profile(&mut cx, &direct, "sparky", "server pin on sparky", |row| {
        row.ui_meta
            .as_ref()
            .is_some_and(|meta| meta["hermes-bot"]["pinned"] == serde_json::json!(true))
    });
    right_click(&mut cx, handle2, "roster-row-sparky");
    wait_until(&mut cx, handle2, "Unpin on sparky", |window| {
        window.try_find("ctx-bot-pin").is_some() && window.try_find("ctx-bot-delete").is_none()
    });
    click(&mut cx, handle2, "ctx-bot-pin");
    wait_until(&mut cx, handle2, "sparky unpinned", |window| {
        window
            .within("sidebar-pinned")
            .try_find("roster-row-sparky")
            .is_none()
    });

    right_click(&mut cx, handle2, "roster-row-sparky");
    wait_until(&mut cx, handle2, "delete bot menu item", |window| {
        window.try_find("ctx-bot-delete").is_some()
    });
    click(&mut cx, handle2, "ctx-bot-delete");
    wait_until(&mut cx, handle2, "delete bot confirm", |window| {
        window.try_find("confirm-dialog").is_some()
    });
    click(&mut cx, handle2, "confirm-accept");
    wait_until(&mut cx, handle2, "sparky deleted", |window| {
        window.try_find("roster-row-sparky").is_none()
    });

    cx.update_window(handle2, |_, window, _| window.remove_window())
        .expect("close second window");
    drop(hermes);
}
