#[allow(dead_code)]
#[path = "../../../fixtures/harness.rs"]
mod harness;
mod support;

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::thread;
use std::time::Instant;

use gpui_kit::{
    test::{TestQueryExt as _, TestWindowExt as _},
    *,
};
use harness::spawn_hermes;
use hermes_net::Endpoint;
use support::{POLL, STEP_TIMEOUT, counts, headless, opened, send, setup, wait_until};

const SECRET_CANARY: &str = "e2e-card-secret-never-cached-98765";

fn shows(window: &Window, label: &str) -> bool {
    window.try_find_by_label(label).is_some()
}

fn cache_contains(dir: &Path, needle: &str) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if cache_contains(&path, needle) {
                return true;
            }
        } else if std::fs::read_to_string(&path)
            .ok()
            .is_some_and(|text| text.contains(needle))
        {
            return true;
        }
    }
    false
}

fn open_against(
    cx: &mut HeadlessAppContext,
    port: u16,
    token: &str,
    cache_dir: &Path,
    seed: u64,
) -> AnyWindowHandle {
    let _ = std::fs::remove_dir_all(cache_dir);
    let url = format!("ws://127.0.0.1:{port}");
    let endpoint = Endpoint::new(&url, token.to_owned()).expect("endpoint builds");
    let forgotten = Rc::new(Cell::new(false));
    let opening = cx.update(|cx| {
        let cfg = setup(cache_dir, seed, || None, &forgotten);
        hermes_bot::open(endpoint, cfg, cx)
    });
    let handle = opened(cx, opening);
    wait_until(cx, handle, "online roster", |window| {
        window.try_find("roster-row-default").is_some() && window.try_find("link-banner").is_none()
    });
    handle
}

fn close_window(cx: &mut HeadlessAppContext, handle: AnyWindowHandle) {
    cx.update_window(handle, |_, window, _| window.remove_window())
        .expect("window closes");
    cx.run_until_parked();
}

fn test_approval_e2e(cx: &mut HeadlessAppContext, base_cache: &Path) {
    let Some(hermes) = spawn_hermes("approval") else {
        return;
    };
    assert_eq!(hermes.model, "fake-model");
    let cache = base_cache.join("approval");
    let handle = open_against(cx, hermes.port, &hermes.token, &cache, 101);

    send(cx, handle, "run risky cleanup");
    wait_until(cx, handle, "approval card", |window| {
        window.try_find(("transcript-ask-choice", 0usize)).is_some()
    });
    cx.update_window(handle, |_, window, cx| {
        let once = window.find(("transcript-ask-choice", 0usize)).bounds();
        let deny = window.find(("transcript-ask-choice", 1usize)).bounds();
        let session = window.find(("transcript-ask-choice", 2usize)).bounds();
        let always = window.find(("transcript-ask-choice", 3usize)).bounds();
        assert!(once.origin.x < session.origin.x);
        assert!(session.origin.x < always.origin.x);
        assert!(always.origin.x < deny.origin.x);
        window.click(("transcript-ask-choice", 0usize), cx);
    })
    .expect("window is open");
    wait_until(cx, handle, "approved turn settled", |window| {
        shows(window, "The approved command finished.")
            && window
                .try_find("transcript-ask-settled")
                .is_some_and(|s| s.label() == Some("Allowed once"))
    });
    cx.update_window(handle, |_, window, _| {
        assert_eq!(counts(window), (1, 1));
    })
    .expect("window is open");
    close_window(cx, handle);
}

fn test_clarify_batch_e2e(cx: &mut HeadlessAppContext, base_cache: &Path) {
    let Some(hermes) = spawn_hermes("clarify_batch") else {
        return;
    };
    assert_eq!(hermes.model, "fake-model");
    let cache = base_cache.join("clarify-batch");
    let handle = open_against(cx, hermes.port, &hermes.token, &cache, 102);

    send(cx, handle, "configure options");
    wait_until(cx, handle, "clarify batch step 1", |window| {
        window
            .try_find("card-batch-progress")
            .is_some_and(|p| p.label() == Some("Question 1 of 2"))
    });
    cx.update_window(handle, |_, window, cx| {
        assert_eq!(window.find("card-batch-skip-all").label(), Some("Skip all"));
        window.click(("card-batch-choice", 1usize), cx);
        window.click("card-batch-skip", cx);
    })
    .expect("window is open");
    wait_until(cx, handle, "clarify batch step 2", |window| {
        window
            .try_find("card-batch-progress")
            .is_some_and(|p| p.label() == Some("Question 2 of 2"))
            && window.try_find("card-batch-submit").is_some()
    });
    cx.update_window(handle, |_, window, cx| {
        window.click(("card-batch-choice", 1usize), cx);
        window.click("card-batch-back", cx);
    })
    .expect("window is open");
    wait_until(cx, handle, "skipped color cleared", |window| {
        window.find("card-batch-progress").label() == Some("Question 1 of 2")
            && window.find(("card-batch-choice", 1usize)).selected() != Some(true)
    });
    cx.update_window(handle, |_, window, cx| {
        window.click("card-batch-input", cx);
        window.input("custom", cx);
        window.press("escape", cx);
    })
    .expect("window is open");
    wait_until(cx, handle, "escape preserves size", |window| {
        window.find("card-batch-progress").label() == Some("Question 2 of 2")
            && window.find(("card-batch-choice", 1usize)).selected() == Some(true)
    });
    cx.update_window(handle, |_, window, cx| {
        window.click("card-batch-back", cx);
        window.render_frame(cx);
        assert_ne!(window.find("card-batch-input").value(), Some("custom"));
        window.click(("card-batch-choice", 0usize), cx);
        window.click("card-batch-next", cx);
        window.render_frame(cx);
        window.click("card-batch-submit", cx);
    })
    .expect("window is open");
    wait_until(cx, handle, "clarify batch reply", |window| {
        shows(window, "Using Blue and Large.")
            && window
                .try_find("transcript-ask-settled")
                .is_some_and(|s| s.label() == Some("Submitted"))
    });
    close_window(cx, handle);
}

fn test_masked_secret_e2e(cx: &mut HeadlessAppContext, base_cache: &Path) {
    let Some(hermes) = spawn_hermes("masked_prompts") else {
        return;
    };
    assert_eq!(hermes.model, "fake-model");
    let cache = base_cache.join("masked");
    let handle = open_against(cx, hermes.port, &hermes.token, &cache, 103);

    send(cx, handle, "run sudo command");
    wait_until(cx, handle, "sudo masked card", |window| {
        window.try_find("card-masked-cancel").is_some()
    });
    cx.update_window(handle, |_, window, cx| {
        window.click("card-masked-input", cx);
        window.input(SECRET_CANARY, cx);
        window.click("card-masked-reveal", cx);
        assert_eq!(window.find("card-masked-input").value(), None);
        window.click("card-masked-cancel", cx);
    })
    .expect("window is open");
    wait_until(cx, handle, "sudo turn done", |window| {
        shows(window, "Sudo prompt handled.")
    });

    send(cx, handle, "load secret skill");
    wait_until(cx, handle, "secret masked card", |window| {
        window.try_find("card-masked-input").is_some()
    });
    cx.update_window(handle, |_, window, cx| {
        window.click("card-masked-input", cx);
        window.input(SECRET_CANARY, cx);
        assert_eq!(window.find("card-masked-input").value(), None);
        window.press("enter", cx);
    })
    .expect("window is open");
    wait_until(cx, handle, "secret turn done", |window| {
        shows(window, "Secret prompt handled.")
    });

    let deadline = Instant::now() + STEP_TIMEOUT;
    while !cache_contains(&cache, "Secret prompt handled.") {
        cx.run_until_parked();
        assert!(Instant::now() < deadline, "cache was never written");
        thread::sleep(POLL);
    }
    assert!(
        !cache_contains(&cache, SECRET_CANARY),
        "secret value leaked into cache directory"
    );
    close_window(cx, handle);
}

fn test_checklist_and_subagent_e2e(cx: &mut HeadlessAppContext, base_cache: &Path) {
    let Some(hermes) = spawn_hermes("subagent_todo_react") else {
        return;
    };
    assert_eq!(hermes.model, "fake-model");
    let cache = base_cache.join("subagent-todo");
    let handle = open_against(cx, hermes.port, &hermes.token, &cache, 104);

    send(cx, handle, "plan and react");
    wait_until(cx, handle, "checklist card", |window| {
        shows(window, "Checklist updated and reacted.")
            && window
                .try_find("card-checklist-count")
                .is_some_and(|c| c.label() == Some("1 / 2"))
    });

    send(cx, handle, "delegate verification");
    wait_until(cx, handle, "subagent card completed", |window| {
        window
            .try_find("card-subagent-status")
            .is_some_and(|s| s.label() == Some("Done"))
    });
    cx.update_window(handle, |_, window, cx| {
        assert_eq!(window.find("card-subagent-toggle").expanded(), Some(false));
        window.click("card-subagent-toggle", cx);
    })
    .expect("window is open");
    wait_until(cx, handle, "subagent expanded detail", |window| {
        window.try_find("card-subagent-detail").is_some()
    });
    close_window(cx, handle);

    let Some(hermes_cl) = spawn_hermes("cards_checklist") else {
        return;
    };
    assert_eq!(hermes_cl.model, "fake-model");
    let cache_cl = base_cache.join("checklist-update");
    let handle_cl = open_against(cx, hermes_cl.port, &hermes_cl.token, &cache_cl, 105);
    send(cx, handle_cl, "update checklist");
    wait_until(cx, handle_cl, "checklist updated in place", |window| {
        shows(window, "All checklist tasks finished.")
            && window.find_all("card-checklist").len() == 1
            && window
                .try_find("card-checklist-count")
                .is_some_and(|c| c.label() == Some("2 / 2"))
    });
    close_window(cx, handle_cl);
}

fn main() {
    if std::env::var("HERMES_BIN")
        .ok()
        .filter(|s| !s.is_empty())
        .is_none()
    {
        eprintln!("SKIPPED: e2e_cards requires HERMES_BIN, HERMES_PYTHON, and HERMES_SRC");
        return;
    }
    let base_cache = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("e2e-cards-cache");
    let mut cx = headless();
    test_approval_e2e(&mut cx, &base_cache);
    test_clarify_batch_e2e(&mut cx, &base_cache);
    test_masked_secret_e2e(&mut cx, &base_cache);
    test_checklist_and_subagent_e2e(&mut cx, &base_cache);
    println!("E2E CARDS PASSED");
}
