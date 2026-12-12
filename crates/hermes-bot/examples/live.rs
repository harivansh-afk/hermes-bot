use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use hermes_bot::{Account, Setup};
use hermes_net::Endpoint;

const USAGE: &str = "usage: live <http://127.0.0.1:port> <fixture-token> <cache-dir>";
const LOOPBACK: &str = "127.0.0.1";

fn main() {
    let mut args = std::env::args().skip(1);
    let (Some(server), Some(token), Some(cache_dir)) = (args.next(), args.next(), args.next())
    else {
        eprintln!("{USAGE}");
        std::process::exit(2);
    };
    let endpoint = match Endpoint::new(&server, token) {
        Ok(endpoint) if endpoint.host() == LOOPBACK => endpoint,
        Ok(_) => {
            eprintln!("live only talks to an isolated fixture server on {LOOPBACK}");
            std::process::exit(2);
        }
        Err(err) => {
            eprintln!("{err}");
            std::process::exit(2);
        }
    };
    gpui_kit::application()
        .with_assets(hermes_ui::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            hermes_bot::init(cx);
            let recalled = endpoint.clone();
            let setup = Setup {
                support_dir: PathBuf::from(&cache_dir),
                cache_dir: PathBuf::from(cache_dir),
                seed: 7,
                account: Account {
                    remember: Rc::new(|server, token| {
                        Endpoint::new(server, token.to_owned()).map_err(|err| err.to_string())
                    }),
                    recall: Arc::new(move || Some(recalled.clone())),
                    forget: Rc::new(|| {}),
                },
            };
            hermes_bot::open(endpoint, setup, cx).detach();
        });
}
