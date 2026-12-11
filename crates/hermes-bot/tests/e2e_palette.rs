#[path = "../../../fixtures/harness.rs"]
mod harness;
mod support;

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::{
    AnyWindowHandle, ElementId, HeadlessAppContext, point, px,
    test::{TestQueryExt as _, TestWindowExt as _},
};
use harness::{DropProxy, spawn_hermes};
use hermes_net::Endpoint;
use hermes_ui::tokens;
use support::{counts, headless, opened, send, setup, wait_until};

const SCALE_2X: f32 = 2.0;

fn sample_chat_pane_bg(cx: &mut HeadlessAppContext, handle: AnyWindowHandle) -> [u8; 4] {
    let pt = cx
        .update_window(handle, |_, window, _| {
            let pane = window.find("chat-pane").bounds();
            point(pane.origin.x + px(24.0), pane.origin.y + px(24.0))
        })
        .expect("window is open");
    let shot = cx.capture_screenshot(handle).expect("screenshot renders");
    let x = (f32::from(pt.x) * SCALE_2X).round() as u32;
    let y = (f32::from(pt.y) * SCALE_2X).round() as u32;
    shot.get_pixel(x, y).0
}

fn assert_rgb_close(actual: [u8; 4], expected: [u8; 3], label: &str) {
    for ch in 0..3 {
        assert!(
            actual[ch].abs_diff(expected[ch]) <= 3,
            "{label}: expected {expected:?}, got {:?}",
            &actual[..3]
        );
    }
}

fn press(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, key: &str) {
    cx.update_window(handle, |_, window, cx| window.press(key, cx))
        .expect("window is open");
}

fn click(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, id: impl Into<ElementId>) {
    cx.update_window(handle, |_, window, cx| window.click(id, cx))
        .expect("window is open");
}

#[test]
fn e2e_palette() {
    let Some(hermes) = spawn_hermes("e2e") else {
        eprintln!("SKIPPED: e2e_palette requires HERMES_BIN, HERMES_PYTHON, and HERMES_SRC");
        return;
    };
    assert_eq!(hermes.model, "fake-model");
    let proxy = DropProxy::start(hermes.port);
    let cache_dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("e2e-palette-cache");
    let _ = std::fs::remove_dir_all(&cache_dir);
    let server = format!("ws://127.0.0.1:{}", proxy.port);
    let endpoint = Endpoint::new(&server, hermes.token.clone()).expect("endpoint builds");
    let forgotten = Rc::new(Cell::new(false));

    let mut cx = headless();
    cx.update(hermes_bot::init);

    let recall_ep = endpoint.clone();
    let opening = cx.update(|cx| {
        hermes_bot::open(
            endpoint,
            setup(&cache_dir, 7, move || Some(recall_ep.clone()), &forgotten),
            cx,
        )
    });
    let handle = opened(&mut cx, opening);
    wait_until(&mut cx, handle, "online roster", |window| {
        window.try_find("roster-row-default").is_some() && window.try_find("link-banner").is_none()
    });

    send(&mut cx, handle, "say hello");
    wait_until(&mut cx, handle, "first reply", |window| {
        window
            .try_find_by_label("Hello from the end to end test.")
            .is_some()
            && counts(window) == (1, 1)
    });

    press(&mut cx, handle, "cmd-n");
    wait_until(&mut cx, handle, "new bot dialog from cmd-n", |window| {
        window.try_find("new-bot").is_some()
    });
    cx.update_window(handle, |_, window, cx| {
        window.input("helper", cx);
        window.press("enter", cx);
    })
    .expect("window is open");
    wait_until(&mut cx, handle, "helper bot selected", |window| {
        window.try_find("new-bot").is_none()
            && window
                .try_find("roster-row-helper")
                .is_some_and(|row| row.selected() == Some(true))
    });

    press(&mut cx, handle, "cmd-k");
    wait_until(&mut cx, handle, "command palette opens", |window| {
        window.try_find("palette").is_some() && window.try_find("palette-input").is_some()
    });
    cx.update_window(handle, |_, window, cx| {
        window.input("default", cx);
    })
    .expect("window is open");
    wait_until(&mut cx, handle, "palette filters to default", |window| {
        window
            .try_find("palette-item-bot-default")
            .is_some_and(|row| row.selected() == Some(true))
            && window.try_find("palette-item-bot-helper").is_none()
    });
    press(&mut cx, handle, "enter");
    wait_until(
        &mut cx,
        handle,
        "palette selects default and closes",
        |window| {
            window.try_find("palette").is_none()
                && window
                    .try_find("roster-row-default")
                    .is_some_and(|row| row.selected() == Some(true))
        },
    );

    press(&mut cx, handle, "cmd-,");
    wait_until(&mut cx, handle, "settings modal opens", |window| {
        window.try_find("settings-modal").is_some() && window.try_find("settings-theme").is_some()
    });
    click(&mut cx, handle, "settings-theme");
    wait_until(&mut cx, handle, "theme menu opens", |window| {
        window.try_find("settings-theme-dark").is_some()
    });
    click(&mut cx, handle, "settings-theme-dark");
    press(&mut cx, handle, "escape");
    wait_until(&mut cx, handle, "settings modal closes", |window| {
        window.try_find("settings-modal").is_none()
    });
    assert_rgb_close(
        sample_chat_pane_bg(&mut cx, handle),
        [0x12, 0x12, 0x12],
        "dark surface after switching theme in settings",
    );

    press(&mut cx, handle, "cmd-,");
    wait_until(&mut cx, handle, "settings modal reopens", |window| {
        window.try_find("settings-theme").is_some()
    });
    click(&mut cx, handle, "settings-theme");
    wait_until(&mut cx, handle, "theme menu reopens", |window| {
        window.try_find("settings-theme-light").is_some()
    });
    click(&mut cx, handle, "settings-theme-light");
    click(&mut cx, handle, "settings-tab-about");
    wait_until(
        &mut cx,
        handle,
        "about tab shows server version",
        |window| window.try_find("settings-panel-about").is_some(),
    );
    cx.update_window(handle, |_, window, _| {
        assert_eq!(
            window.find("settings-app-version").label(),
            Some(env!("CARGO_PKG_VERSION"))
        );
        assert_eq!(
            window.find("settings-server-version").label(),
            Some("0.0.0")
        );
    })
    .expect("window is open");
    press(&mut cx, handle, "escape");
    wait_until(&mut cx, handle, "settings modal closes again", |window| {
        window.try_find("settings-modal").is_none()
    });
    assert_rgb_close(
        sample_chat_pane_bg(&mut cx, handle),
        [0xff, 0xff, 0xff],
        "light surface after switching back to light",
    );

    press(&mut cx, handle, "cmd-b");
    wait_until(&mut cx, handle, "sidebar collapses to rail", |window| {
        let w: f32 = window.find("sidebar").bounds().size.width.into();
        (w - tokens::SIDEBAR_RAIL_WIDTH).abs() <= 1.0
    });
    press(&mut cx, handle, "cmd-b");
    wait_until(&mut cx, handle, "sidebar expands back", |window| {
        let w: f32 = window.find("sidebar").bounds().size.width.into();
        (w - tokens::SIDEBAR_DEFAULT_WIDTH).abs() <= 1.0
    });

    press(&mut cx, handle, "cmd-shift-i");
    wait_until(
        &mut cx,
        handle,
        "details panel opens via cmd-shift-i",
        |window| window.try_find("inspector").is_some(),
    );
    press(&mut cx, handle, "cmd-shift-i");
    wait_until(
        &mut cx,
        handle,
        "details panel closes via cmd-shift-i",
        |window| window.try_find("inspector").is_none(),
    );

    press(&mut cx, handle, "cmd-/");
    wait_until(&mut cx, handle, "shortcuts sheet opens", |window| {
        window.try_find("shortcuts-sheet").is_some()
    });
    press(&mut cx, handle, "escape");
    wait_until(&mut cx, handle, "shortcuts sheet closes", |window| {
        window.try_find("shortcuts-sheet").is_none()
    });

    press(&mut cx, handle, "cmd-2");
    wait_until(&mut cx, handle, "cmd-2 selects second bot", |window| {
        window
            .try_find("roster-row-helper")
            .is_some_and(|row| row.selected() == Some(true))
    });
    press(&mut cx, handle, "cmd-[");
    wait_until(&mut cx, handle, "cmd-[ selects previous bot", |window| {
        window
            .try_find("roster-row-default")
            .is_some_and(|row| row.selected() == Some(true))
    });
    press(&mut cx, handle, "cmd-]");
    wait_until(&mut cx, handle, "cmd-] selects next bot", |window| {
        window
            .try_find("roster-row-helper")
            .is_some_and(|row| row.selected() == Some(true))
    });

    press(&mut cx, handle, "cmd-shift-f");
    wait_until(&mut cx, handle, "cmd-shift-f opens bot search", |window| {
        window
            .try_find("palette-input")
            .is_some_and(|input| input.focused() == Some(true))
    });
    cx.update_window(handle, |_, window, cx| window.input("def", cx))
        .expect("window is open");
    wait_until(&mut cx, handle, "bot search filters to default", |window| {
        window.try_find("palette-item-bot-default").is_some()
            && window.try_find("palette-item-bot-helper").is_none()
    });
    press(&mut cx, handle, "escape");
    wait_until(&mut cx, handle, "escape closes bot search", |window| {
        window.try_find("palette").is_none()
    });

    press(&mut cx, handle, "cmd-1");
    wait_until(&mut cx, handle, "cmd-1 selects default", |window| {
        window
            .try_find("roster-row-default")
            .is_some_and(|row| row.selected() == Some(true))
    });
    press(&mut cx, handle, "cmd-t");
    press(&mut cx, handle, "cmd-k");
    wait_until(&mut cx, handle, "palette shows chats group", |window| {
        window.try_find("palette-group-chats").is_some()
    });
    press(&mut cx, handle, "escape");
    wait_until(&mut cx, handle, "palette closes", |window| {
        window.try_find("palette").is_none()
    });

    proxy.drop_socket();
    wait_until(&mut cx, handle, "offline banner with retry", |window| {
        window.try_find("link-banner-retry").is_some()
    });
    click(&mut cx, handle, "link-banner-retry");
    wait_until(&mut cx, handle, "reconnected after retry", |window| {
        window.try_find("link-banner").is_none()
    });

    drop(proxy);
    drop(hermes);
    println!("E2E PALETTE PASSED");
}
