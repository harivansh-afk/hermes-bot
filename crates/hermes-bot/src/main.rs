use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use gpui_kit::*;
use hermes_bot::{Account, Setup};
use hermes_net::Endpoint;

const EXIT_AFTER_FIRST_FRAME: &str = "HERMES_BOT_EXIT_AFTER_FIRST_FRAME";
const APP_DIR: &str = "hermes-bot";
const SERVER_FILE: &str = "server";

fn main() {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let support = home.join("Library/Application Support").join(APP_DIR);
    let cache_dir = home.join("Library/Caches").join(APP_DIR);
    gpui_kit::application()
        .with_assets(hermes_ui::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            hermes_bot::init(cx);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            let host = saved_server(&support).and_then(|server| Endpoint::host_of(&server).ok());
            let setup = Setup {
                support_dir: support.clone(),
                cache_dir,
                seed: seed(),
                account: Account {
                    remember: Rc::new({
                        let support = support.clone();
                        move |server, token| remember(&support, server, token)
                    }),
                    recall: Arc::new({
                        let support = support.clone();
                        move || saved_endpoint(&support)
                    }),
                    forget: Rc::new(move || forget(&support)),
                },
            };
            let opening = match host {
                Some(host) => hermes_bot::reopen(host, setup, cx),
                None => hermes_bot::ask(setup, cx),
            };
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

fn saved_server(support: &Path) -> Option<String> {
    let server = std::fs::read_to_string(support.join(SERVER_FILE)).ok()?;
    Some(server.trim().to_owned())
}

fn saved_endpoint(support: &Path) -> Option<Endpoint> {
    let server = saved_server(support)?;
    Endpoint::new(&server, session_token(&server)?).ok()
}

fn remember(support: &Path, server: &str, token: &str) -> Result<Endpoint, String> {
    let server = server.trim();
    let endpoint = Endpoint::new(server, token.trim().to_owned()).map_err(|err| err.to_string())?;
    store_token(server, token.trim())?;
    std::fs::create_dir_all(support)
        .and_then(|()| std::fs::write(support.join(SERVER_FILE), server))
        .map_err(|err| format!("could not save the server address: {err}"))?;
    Ok(endpoint)
}

fn forget(support: &Path) {
    if let Some(server) = saved_server(support) {
        delete_token(&server);
    }
    let _ = std::fs::remove_file(support.join(SERVER_FILE));
}

#[cfg(target_os = "macos")]
fn session_token(server: &str) -> Option<String> {
    let secret = security_framework::passwords::get_generic_password(APP_DIR, server).ok()?;
    String::from_utf8(secret).ok()
}

#[cfg(target_os = "macos")]
fn store_token(server: &str, token: &str) -> Result<(), String> {
    security_framework::passwords::set_generic_password(APP_DIR, server, token.as_bytes())
        .map_err(|err| format!("could not save the token in the Keychain: {err}"))
}

#[cfg(target_os = "macos")]
fn delete_token(server: &str) {
    let _ = security_framework::passwords::delete_generic_password(APP_DIR, server);
}

#[cfg(not(target_os = "macos"))]
fn delete_token(_server: &str) {}

#[cfg(not(target_os = "macos"))]
fn session_token(_server: &str) -> Option<String> {
    None
}

#[cfg(not(target_os = "macos"))]
fn store_token(_server: &str, _token: &str) -> Result<(), String> {
    Err("the Keychain is only available on macOS".to_owned())
}

fn seed() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos() as u64)
}
