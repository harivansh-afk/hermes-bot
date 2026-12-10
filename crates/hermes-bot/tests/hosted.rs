mod support;

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::{
    test::{TestQueryExt as _, TestWindowExt as _},
    *,
};
use hermes_net::Endpoint;
use support::{counts, headless, opened, screenshot, send, setup, wait_until};

const URL: &str = "HERMES_BOT_HOSTED_URL";
const TOKEN_FILE: &str = "HERMES_BOT_HOSTED_TOKEN_FILE";
const BOTS: &str = "HERMES_BOT_HOSTED_BOTS";
const PROMPT: &str = "Reply with exactly: hermes-bot online";

fn main() {
    let (Ok(url), Ok(token_file), Ok(bots)) = (
        std::env::var(URL),
        std::env::var(TOKEN_FILE),
        std::env::var(BOTS),
    ) else {
        eprintln!("SKIPPED: hosted test requires {URL}, {TOKEN_FILE} and {BOTS}");
        return;
    };
    let token = std::fs::read_to_string(token_file).expect("token file reads");
    let endpoint = Endpoint::new(&url, token.trim().to_owned()).expect("endpoint builds");
    let expected: Vec<&str> = bots.split(',').collect();
    let cache_dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("hosted-cache");
    let _ = std::fs::remove_dir_all(&cache_dir);

    let mut cx = headless();
    let setup = setup(
        &cache_dir,
        std::process::id().into(),
        || None,
        &Rc::new(Cell::new(false)),
    );
    let opening = cx.update(|cx| hermes_bot::open(endpoint, setup, cx));
    let handle = opened(&mut cx, opening);
    wait_until(&mut cx, handle, "the hosted roster", |window| {
        window.try_find("link-banner").is_none()
            && expected
                .iter()
                .all(|bot| window.try_find(format!("roster-row-{bot}")).is_some())
    });
    let roster = cx
        .update_window(handle, |_, window, _| {
            window.find_all_by_role(Role::ListItem).len()
        })
        .expect("window is open");
    assert_eq!(roster, expected.len());
    screenshot(&mut cx, handle, "hosted-roster.png");

    let before = cx
        .update_window(handle, |_, window, _| counts(window))
        .expect("window is open");
    send(&mut cx, handle, PROMPT);
    wait_until(&mut cx, handle, "the hosted reply", |window| {
        window.find_all("transcript-assistant").iter().any(|row| {
            row.label()
                .is_some_and(|text| text.contains("hermes-bot online"))
        })
    });
    let after = cx
        .update_window(handle, |_, window, _| counts(window))
        .expect("window is open");
    assert!(after.0 >= before.0 && after.1 >= 1, "{before:?} {after:?}");
    screenshot(&mut cx, handle, "hosted.png");
    println!("HOSTED PASSED");
}
