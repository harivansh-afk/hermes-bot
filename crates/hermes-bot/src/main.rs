use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use gpui_kit::*;
use hermes_bot::Config;
use hermes_net::Endpoint;

const EXIT_AFTER_FIRST_FRAME: &str = "HERMES_BOT_EXIT_AFTER_FIRST_FRAME";
const APP_DIR: &str = "hermes-bot";
const SERVER_FILE: &str = "server";

fn main() {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let support = home.join("Library/Application Support").join(APP_DIR);
    let config = Config {
        endpoint: endpoint(&support),
        cache_dir: home.join("Library/Caches").join(APP_DIR),
        seed: seed(),
    };
    gpui_kit::application().run(|cx| {
        gpui_kit::init(cx);
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        let opening = hermes_bot::open(config, cx);
        cx.spawn(async move |cx| {
            let Ok(handle) = opening.await else {
                return;
            };
            if std::env::var_os(EXIT_AFTER_FIRST_FRAME).is_some() {
                let _ = cx.update_window(handle, |_, window, _| {
                    window.on_next_frame(|window, _| window.on_next_frame(|_, cx| cx.quit()));
                });
            }
        })
        .detach();
    });
}

fn endpoint(support: &std::path::Path) -> Option<Endpoint> {
    let server = std::fs::read_to_string(support.join(SERVER_FILE)).ok()?;
    let server = server.trim();
    let token = session_token(server)?;
    Endpoint::new(server, token).ok()
}

#[cfg(target_os = "macos")]
fn session_token(server: &str) -> Option<String> {
    let secret = security_framework::passwords::get_generic_password(APP_DIR, server).ok()?;
    String::from_utf8(secret).ok()
}

#[cfg(not(target_os = "macos"))]
fn session_token(_server: &str) -> Option<String> {
    None
}

fn seed() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos() as u64)
}
