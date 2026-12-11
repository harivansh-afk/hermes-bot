use std::env;
use std::io::{BufRead as _, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command as ProcessCommand, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use async_channel::{Receiver, Sender, bounded};
use async_net::{TcpListener, TcpStream};
use futures_lite::future::{block_on, race};
use futures_lite::io;

pub(crate) struct Hermes {
    child: Child,
    pub(crate) port: u16,
    pub(crate) token: String,
    pub(crate) model: String,
}

impl Drop for Hermes {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        let deadline = Instant::now() + Duration::from_secs(30);
        let status = loop {
            if let Some(status) = self.child.try_wait().expect("poll the fixture launcher") {
                break Some(status);
            }
            if Instant::now() >= deadline {
                let _ = self.child.kill();
                let _ = self.child.wait();
                break None;
            }
            thread::sleep(Duration::from_millis(100));
        };
        if !thread::panicking() {
            assert!(
                status.is_some_and(|status| status.success()),
                "the Hermes fixture did not stop cleanly: {status:?}"
            );
        }
    }
}

pub(crate) fn spawn_hermes(scenario: &str) -> Option<Hermes> {
    let bin = env::var("HERMES_BIN").ok().filter(|s| !s.is_empty())?;
    let python = env::var("HERMES_PYTHON").ok().filter(|s| !s.is_empty())?;
    let src = env::var("HERMES_SRC").ok().filter(|s| !s.is_empty())?;
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/record.py");
    let mut child = ProcessCommand::new(python)
        .arg(script)
        .arg("--serve")
        .arg(scenario)
        .env("HERMES_BIN", bin)
        .env("PYTHONPATH", src)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .expect("spawn hermes fixture launcher");
    let stdout = child.stdout.take().expect("launcher stdout");
    let mut line = String::new();
    BufReader::new(stdout)
        .read_line(&mut line)
        .expect("read launcher startup json");
    let parsed: serde_json::Value =
        serde_json::from_str(&line).expect("parse launcher startup json");
    Some(Hermes {
        child,
        port: parsed["port"].as_u64().expect("launcher port") as u16,
        token: parsed["token"].as_str().expect("launcher token").to_owned(),
        model: parsed["model"].as_str().expect("launcher model").to_owned(),
    })
}

pub(crate) struct DropProxy {
    pub(crate) port: u16,
    drop: Sender<()>,
    stop: Sender<()>,
}

impl DropProxy {
    pub(crate) fn start(target_port: u16) -> Self {
        let listener = block_on(TcpListener::bind("127.0.0.1:0")).expect("bind drop proxy");
        let port = listener.local_addr().expect("proxy addr").port();
        let (drop, dropped) = bounded::<()>(4);
        let (stop, stopped) = bounded::<()>(1);
        thread::spawn(move || {
            block_on(run_proxy(listener, target_port, dropped, stopped));
        });
        Self { port, drop, stop }
    }

    pub(crate) fn drop_socket(&self) {
        self.drop.try_send(()).expect("drop the socket");
    }
}

impl Drop for DropProxy {
    fn drop(&mut self) {
        let _ = self.stop.try_send(());
    }
}

async fn run_proxy(
    listener: TcpListener,
    target_port: u16,
    dropped: Receiver<()>,
    stopped: Receiver<()>,
) {
    loop {
        let accepted = race(async { Some(listener.accept().await) }, async {
            let _ = stopped.recv().await;
            None
        })
        .await;
        let Some(Ok((client, _))) = accepted else {
            return;
        };
        let Ok(upstream) = TcpStream::connect(("127.0.0.1", target_port)).await else {
            continue;
        };
        let c2u = io::copy(client.clone(), upstream.clone());
        let u2c = io::copy(upstream, client);
        let bridge = async {
            let _ = race(c2u, u2c).await;
        };
        let drop_signal = async {
            let _ = dropped.recv().await;
        };
        let stop_signal = async {
            let _ = stopped.recv().await;
        };
        race(bridge, race(drop_signal, stop_signal)).await;
    }
}
