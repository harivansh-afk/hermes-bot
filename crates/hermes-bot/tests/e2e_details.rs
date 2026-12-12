#[allow(dead_code)]
#[path = "../../../fixtures/harness.rs"]
mod harness;
mod support;

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use futures_lite::future::block_on;
use gpui_kit::{
    test::{TestQueryExt as _, TestWindowExt as _},
    *,
};
use harness::spawn_hermes;
use hermes_net::{Endpoint, HttpClient};
use support::{counts, headless, opened, screenshot, send, setup, wait_until};

const STOPPED: &str = "This slow stream will be stopped before it finishes talking.";
const PNG_1X1: [u8; 67] = [
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4,
    0x89, 0x00, 0x00, 0x00, 0x0a, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0d, 0x0a, 0x2d, 0xb4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae,
    0x42, 0x60, 0x82,
];

fn shows(window: &Window, label: &str) -> bool {
    window.try_find_by_label(label).is_some()
}

fn click(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, id: impl Into<ElementId>) {
    cx.update_window(handle, |_, window, cx| window.click(id, cx))
        .expect("window is open");
}

fn verify_model_picker(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, http: &HttpClient) {
    click(cx, handle, "chat-header-identity");
    wait_until(
        cx,
        handle,
        "initial model label on a settled panel",
        |window| {
            window
                .try_find("inspector")
                .is_some_and(|el| el.bounds().size.width >= px(319.0))
                && window
                    .try_find("inspector-model-button")
                    .is_some_and(|el| el.visible() && el.label() == Some("fake-model"))
        },
    );
    click(cx, handle, "inspector-model-button");
    wait_until(cx, handle, "model menu populated", |window| {
        window.try_find("model-menu").is_some()
            && window.try_find(("model-menu-item", 0usize)).is_some()
    });
    cx.update_window(handle, |_, window, cx| {
        window.click("model-menu-filter", cx);
        window.input("alpha-1", cx);
        window.press("enter", cx);
    })
    .expect("window is open");
    wait_until(cx, handle, "picked model applied", |window| {
        window.try_find("model-menu").is_none()
            && window
                .try_find("inspector-model-button")
                .and_then(|el| el.label().map(str::to_owned))
                .is_some_and(|label| label == "a1" || label == "alpha-1")
    });
    click(cx, handle, "inspector-close");

    send(cx, handle, "verify picked model on server");
    wait_until(cx, handle, "reply on picked model", |window| {
        shows(window, "Reply on the picked model.") && counts(window) == (1, 1)
    });
    let search = block_on(http.session_search("default", "verify picked model", 5))
        .expect("session search succeeds");
    assert!(
        search
            .results
            .iter()
            .any(|hit| hit.model.as_deref() == Some("alpha-1")),
        "expected server session model to be alpha-1, got {:?}",
        search.results
    );
}

fn verify_send_and_stop(cx: &mut HeadlessAppContext, handle: AnyWindowHandle) {
    send(cx, handle, "stream and stop");
    wait_until(cx, handle, "stop button while streaming", |window| {
        let streaming = window.find_all("transcript-assistant").iter().any(|row| {
            row.label()
                .is_some_and(|text| !text.is_empty() && STOPPED.starts_with(text))
        });
        streaming
            && window.try_find("composer-stop").is_some()
            && window.try_find("composer-state-stop").is_some()
    });
    click(cx, handle, "composer-stop");
    wait_until(cx, handle, "turn stopped", |window| {
        window.try_find("composer-stop").is_none()
            && window.try_find("composer-send").is_some()
            && window.try_find("composer-state-send-disabled").is_some()
            && window.try_find("transcript-working").is_none()
    });
    cx.update_window(handle, |_, window, _| {
        assert!(!shows(window, STOPPED));
    })
    .expect("window is open");
}

fn verify_details_routines_skills_and_tools(cx: &mut HeadlessAppContext, handle: AnyWindowHandle) {
    click(cx, handle, "chat-header-identity");
    wait_until(cx, handle, "details sections loaded", |window| {
        window
            .try_find("inspector")
            .is_some_and(|el| el.bounds().size.width >= px(319.0))
            && window.try_find(("inspector-routine", 0usize)).is_some()
            && window.try_find(("inspector-agent-skill", 0usize)).is_some()
            && window.try_find(("inspector-mcp-server", 0usize)).is_some()
    });

    cx.update_window(handle, |_, window, _| {
        assert_eq!(
            window.find(("inspector-agent-skill", 0usize)).label(),
            Some("e2e-agent-skill")
        );
        assert!(
            window
                .find(("inspector-mcp-server", 0usize))
                .label()
                .is_some_and(|l| l.contains("docs"))
        );
        assert_eq!(
            window.find(("inspector-routine-switch", 0usize)).selected(),
            Some(true)
        );
    })
    .expect("window is open");

    click(cx, handle, ("inspector-agent-skill", 0usize));
    wait_until(cx, handle, "agent skill content loaded", |window| {
        window
            .try_find("inspector-skill-content")
            .and_then(|el| el.label().map(str::to_owned))
            .is_some_and(|text| text.contains("Always check the isolated fixture."))
    });

    click(cx, handle, ("inspector-routine-switch", 0usize));
    wait_until(cx, handle, "routine paused", |window| {
        window
            .try_find(("inspector-routine-switch", 0usize))
            .and_then(|el| el.selected())
            == Some(false)
    });

    click(cx, handle, ("inspector-routine-switch", 0usize));
    wait_until(cx, handle, "routine resumed", |window| {
        window
            .try_find(("inspector-routine-switch", 0usize))
            .and_then(|el| el.selected())
            == Some(true)
    });

    click(cx, handle, ("inspector-routine", 0usize));
    wait_until(cx, handle, "routine dialog opened", |window| {
        window.try_find("routine-dialog").is_some()
    });
    click(cx, handle, "routine-dialog-run");
    wait_until(
        cx,
        handle,
        "routine run and automatic history refresh",
        |window| {
            window
                .try_find("routine-dialog-result")
                .is_some_and(|result| result.label() == Some("Routine run finished."))
                && window
                    .try_find(("routine-run-row", 0usize))
                    .is_some_and(|el| el.label().is_some_and(|label| !label.contains("Running")))
        },
    );
    click(cx, handle, "routine-dialog-close");
    verify_routine_editor(cx, handle);
    click(cx, handle, "inspector-close");
}

fn verify_routine_editor(cx: &mut HeadlessAppContext, handle: AnyWindowHandle) {
    click(cx, handle, "inspector-new-routine");
    wait_until(cx, handle, "new routine", |window| {
        window.try_find("routine-name").is_some()
    });
    cx.update_window(handle, |_, window, cx| {
        for (field, value) in [
            ("routine-name", "Evening summary"),
            ("routine-schedule", "0 17"),
            ("routine-prompt", "List today's highlights."),
        ] {
            window.click(field, cx);
            window.input(value, cx);
        }
        window.click("routine-editor-save", cx);
    })
    .expect("window is open");
    wait_until(cx, handle, "rejected routine retains draft", |window| {
        window.try_find("routine-editor-error").is_some()
            && window.find("routine-name").value() == Some("Evening summary")
    });
    cx.update_window(handle, |_, window, cx| {
        window.click("routine-schedule", cx);
        window.input(" * * *", cx);
        window.click("routine-editor-save", cx);
    })
    .expect("window is open");
    let row = |window: &Window, name: &str| {
        (0..2usize).find(|index| {
            window
                .try_find(("inspector-routine", *index))
                .is_some_and(|row| row.label().is_some_and(|label| label.starts_with(name)))
        })
    };
    wait_until(cx, handle, "routine created", |window| {
        window.try_find("routine-editor").is_none() && row(window, "Evening summary").is_some()
    });
    cx.update_window(handle, |_, window, cx| {
        let index = row(window, "Evening summary").unwrap();
        window.click(("inspector-routine", index), cx);
    })
    .expect("window is open");
    wait_until(cx, handle, "routine detail", |window| {
        window.try_find("routine-dialog-edit").is_some()
    });
    click(cx, handle, "routine-dialog-edit");
    wait_until(cx, handle, "routine loaded", |window| {
        window
            .try_find("routine-prompt")
            .is_some_and(|field| field.value() == Some("List today's highlights."))
    });
    cx.update_window(handle, |_, window, cx| {
        window.input(" revised", cx);
        window.click("routine-editor-save", cx);
    })
    .expect("window is open");
    wait_until(cx, handle, "routine updated", |window| {
        window.try_find("routine-editor").is_none()
            && row(window, "Evening summary revised").is_some()
    });
}

fn verify_image_attachment(cx: &mut HeadlessAppContext, handle: AnyWindowHandle) {
    let image_path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("e2e-attach.png");
    std::fs::write(&image_path, PNG_1X1).expect("write test png");

    cx.update_window(handle, |_, window, cx| {
        cx.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(
            ImageFormat::Png,
            PNG_1X1.to_vec(),
        )));
        window.click("composer-input", cx);
        window.press("cmd-v", cx);
    })
    .expect("window is open");

    wait_until(cx, handle, "staged image attachment chip", |window| {
        window.try_find(("composer-attachment", 0usize)).is_some()
            && window.try_find("composer-state-send-ready").is_some()
            && window.find("composer").bounds().size.height == px(120.0)
    });

    cx.update_window(handle, |_, window, cx| {
        window.click("composer-input", cx);
        window.input("check attached image", cx);
        window.click("composer-send", cx);
    })
    .expect("window is open");

    wait_until(cx, handle, "reply to image message", |window| {
        shows(window, "Received your attached image.")
    });

    click(cx, handle, "chat-header-identity");
    wait_until(cx, handle, "inspector open for library", |window| {
        window
            .try_find("inspector")
            .is_some_and(|el| el.bounds().size.width >= px(319.0))
            && window.try_find("inspector-tab-library").is_some()
    });
    click(cx, handle, "inspector-tab-library");
    wait_until(cx, handle, "attached image in user row library", |window| {
        window
            .try_find(("inspector-library-image", 0usize))
            .is_some()
    });
    cx.update_window(handle, |_, window, _| {
        assert!(
            window
                .find(("inspector-library-image", 0usize))
                .label()
                .is_some_and(|name| name.ends_with(".png"))
        );
    })
    .expect("window is open");
    screenshot(cx, handle, "e2e-details.png");
}

fn main() {
    let Some(hermes) = spawn_hermes("e2e_details") else {
        eprintln!("SKIPPED: e2e_details requires HERMES_BIN, HERMES_PYTHON, and HERMES_SRC");
        return;
    };
    assert_eq!(hermes.model, "fake-model");
    let cache_dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("e2e-details-cache");
    let _ = std::fs::remove_dir_all(&cache_dir);
    let server = format!("ws://127.0.0.1:{}", hermes.port);
    let endpoint = Endpoint::new(&server, hermes.token.clone()).expect("endpoint builds");
    let http = HttpClient::new(endpoint.clone());
    let forgotten = Rc::new(Cell::new(false));

    let mut cx = headless();
    let setup = setup(&cache_dir, 42, move || Some(endpoint.clone()), &forgotten);
    let opening = cx.update(|cx| {
        hermes_bot::open(
            Endpoint::new(&server, hermes.token.clone()).expect("endpoint"),
            setup,
            cx,
        )
    });
    let handle = opened(&mut cx, opening);

    wait_until(&mut cx, handle, "roster online", |window| {
        window.try_find("roster-row-default").is_some() && window.try_find("link-banner").is_none()
    });

    verify_model_picker(&mut cx, handle, &http);
    verify_send_and_stop(&mut cx, handle);
    verify_details_routines_skills_and_tools(&mut cx, handle);
    verify_image_attachment(&mut cx, handle);

    drop(hermes);
    println!("E2E DETAILS PASSED");
}
