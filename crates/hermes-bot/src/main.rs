use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use gpui_kit::*;
use hermes_bot::Config;
use hermes_net::Endpoint;
use hermes_ui::ConnectView;

const EXIT_AFTER_FIRST_FRAME: &str = "HERMES_BOT_EXIT_AFTER_FIRST_FRAME";
const APP_DIR: &str = "hermes-bot";
const SERVER_FILE: &str = "server";

#[derive(Clone)]
struct Paths {
    support: PathBuf,
    cache: PathBuf,
}

fn main() {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let paths = Paths {
        support: home.join("Library/Application Support").join(APP_DIR),
        cache: home.join("Library/Caches").join(APP_DIR),
    };
    gpui_kit::application().run(move |cx| {
        gpui_kit::init(cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let known = saved_endpoint(&paths.support);
        if known.is_none() && !paths.cache.join("roster.json").exists() {
            ask(paths, cx);
            return;
        }
        launch(known, &paths, cx);
    });
}

fn launch(endpoint: Option<Endpoint>, paths: &Paths, cx: &mut App) {
    let config = Config {
        endpoint,
        cache_dir: paths.cache.clone(),
        seed: seed(),
    };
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
}

fn ask(paths: Paths, cx: &mut App) {
    gpui_kit::open_window(hermes_bot::window_options(), cx, move |window, cx| {
        cx.new(|cx| {
            let view = cx.weak_entity();
            ConnectView::new(
                None,
                move |server, token, window, cx| match remember(&paths.support, &server, &token) {
                    Ok(endpoint) => {
                        launch(Some(endpoint), &paths, cx);
                        window.remove_window();
                    }
                    Err(message) => {
                        let _ = view.update(cx, |view: &mut ConnectView, cx| {
                            view.set_error(Some(message), cx);
                        });
                    }
                },
                window,
                cx,
            )
        })
    })
    .detach();
}

fn saved_endpoint(support: &Path) -> Option<Endpoint> {
    let server = std::fs::read_to_string(support.join(SERVER_FILE)).ok()?;
    let server = server.trim();
    Endpoint::new(server, session_token(server)?).ok()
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
