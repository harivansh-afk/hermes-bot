use std::env;
use std::io::{BufRead as _, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command as ProcessCommand, Stdio};
use std::thread;
use std::time::Duration;

use async_channel::{Receiver, Sender, bounded};
use async_io::Timer;
use async_net::{TcpListener, TcpStream};
use futures_lite::future::{block_on, race};
use futures_lite::io;
use hermes_net::{Command, Endpoint, run};
use hermes_proto::{
    Call, CallId, ConnState, Event, Output, PromptSubmitParams, Reply, SessionCreateParams,
    SessionResumeParams,
};
use serde_json::Value;

const EXPECTED_TURN_ONE: &str = "Hello over a real socket from the fake provider.";
const STEP_TIMEOUT: Duration = Duration::from_secs(30);

struct ChildGuard(Child);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        drop(self.0.stdin.take());
        for _ in 0..20 {
            if self.0.try_wait().ok().flatten().is_some() {
                return;
            }
            thread::sleep(Duration::from_millis(100));
        }
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct LaunchInfo {
    port: u16,
    token: String,
    model: String,
}

fn launcher_env() -> Option<(String, String, String)> {
    let bin = env::var("HERMES_BIN").ok().filter(|s| !s.is_empty())?;
    let python = env::var("HERMES_PYTHON").ok().filter(|s| !s.is_empty())?;
    let src = env::var("HERMES_SRC").ok().filter(|s| !s.is_empty())?;
    Some((bin, python, src))
}

fn spawn_hermes(bin: &str, python: &str, src: &str) -> (ChildGuard, LaunchInfo) {
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/record.py");
    let mut child = ProcessCommand::new(python)
        .arg(script)
        .arg("--serve")
        .arg("live_net")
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
    let parsed: Value = serde_json::from_str(&line).expect("parse launcher startup json");
    let info = LaunchInfo {
        port: parsed["port"].as_u64().expect("launcher port") as u16,
        token: parsed["token"].as_str().expect("launcher token").to_owned(),
        model: parsed["model"].as_str().expect("launcher model").to_owned(),
    };
    (ChildGuard(child), info)
}

fn start_drop_proxy(target_port: u16) -> (u16, Sender<()>, Sender<()>) {
    let listener = block_on(TcpListener::bind("127.0.0.1:0")).expect("bind drop proxy");
    let proxy_port = listener.local_addr().expect("proxy addr").port();
    let (drop_tx, drop_rx) = bounded::<()>(4);
    let (stop_tx, stop_rx) = bounded::<()>(1);
    thread::spawn(move || {
        block_on(run_proxy(listener, target_port, drop_rx, stop_rx));
    });
    (proxy_port, drop_tx, stop_tx)
}

async fn run_proxy(
    listener: TcpListener,
    target_port: u16,
    drop_rx: Receiver<()>,
    stop_rx: Receiver<()>,
) {
    loop {
        let accepted = race(async { Some(listener.accept().await) }, async {
            let _ = stop_rx.recv().await;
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
            let _ = drop_rx.recv().await;
        };
        let stop_signal = async {
            let _ = stop_rx.recv().await;
        };
        race(bridge, race(drop_signal, stop_signal)).await;
    }
}

async fn next_output(rx: &Receiver<Output>) -> Output {
    race(
        async { Some(rx.recv().await.expect("output channel open")) },
        async {
            Timer::after(STEP_TIMEOUT).await;
            None
        },
    )
    .await
    .expect("timed out waiting for pump output")
}

async fn send_call(cmd_tx: &Sender<Command>, call: Call) -> CallId {
    let (cmd, id_rx) = Command::send(call);
    cmd_tx.send(cmd).await.expect("send command");
    id_rx.recv().await.expect("receive call id")
}

async fn wait_reply(rx: &Receiver<Output>, target: CallId) -> Reply {
    loop {
        if let Output::Reply { call_id, reply } = next_output(rx).await
            && call_id == target
        {
            return reply.expect("rpc call succeeded");
        }
    }
}

async fn collect_states_until_ready(rx: &Receiver<Output>) -> Vec<ConnState> {
    let mut states = Vec::new();
    loop {
        if let Output::State(state) = next_output(rx).await {
            states.push(state);
            if state == ConnState::Ready {
                return states;
            }
        }
    }
}

async fn collect_turn_text(rx: &Receiver<Output>) -> String {
    let mut text = String::new();
    let mut started = false;
    loop {
        let Output::Event(env) = next_output(rx).await else {
            continue;
        };
        match env.event {
            Event::MessageDelta(delta) => text.push_str(&delta.text),
            Event::SessionInfo(info) => {
                if started && info.running == Some(false) {
                    return text;
                }
                started |= info.running == Some(true);
            }
            _ => {}
        }
    }
}

async fn wait_first_delta(rx: &Receiver<Output>) {
    loop {
        if let Output::Event(env) = next_output(rx).await
            && matches!(env.event, Event::MessageDelta(_))
        {
            return;
        }
    }
}

#[test]
fn live_socket_pump_connects_streams_reconnects_and_shuts_down() {
    let Some((bin, python, src)) = launcher_env() else {
        eprintln!("SKIPPED: live test requires HERMES_BIN, HERMES_PYTHON, and HERMES_SRC");
        return;
    };
    let (_hermes, info) = spawn_hermes(&bin, &python, &src);
    let (proxy_port, drop_tx, stop_proxy) = start_drop_proxy(info.port);

    let endpoint = Endpoint::new(&format!("ws://127.0.0.1:{proxy_port}"), info.token.clone())
        .expect("build endpoint");
    assert!(
        !format!("{endpoint:?}").contains(&info.token),
        "Endpoint Debug must redact token"
    );

    let (cmd_tx, cmd_rx) = bounded(32);
    let (out_tx, out_rx) = bounded(256);
    let pump_thread = thread::spawn(move || block_on(run(endpoint, cmd_rx, out_tx)));

    block_on(async {
        let initial_states = collect_states_until_ready(&out_rx).await;
        assert_eq!(
            initial_states,
            vec![
                ConnState::Connecting,
                ConnState::Handshaking,
                ConnState::Ready
            ]
        );

        let id = send_call(&cmd_tx, Call::ProfilesList).await;
        let Reply::ProfilesList(profiles) = wait_reply(&out_rx, id).await else {
            panic!("expected ProfilesList reply");
        };
        assert!(profiles.profiles.iter().any(|p| p.name == "default"));

        let id = send_call(
            &cmd_tx,
            Call::SessionCreate(SessionCreateParams {
                profile: "default".to_owned(),
                title: "Bot Chat".to_owned(),
                hidden: true,
                follow_profile_config: true,
            }),
        )
        .await;
        let Reply::SessionCreate(created) = wait_reply(&out_rx, id).await else {
            panic!("expected SessionCreate reply");
        };
        assert_eq!(
            created.info.model.as_deref(),
            Some(info.model.as_str()),
            "hermes is not using the fake provider"
        );
        let session_id = created.session_id;

        let id = send_call(
            &cmd_tx,
            Call::PromptSubmit(PromptSubmitParams {
                profile: "default".to_owned(),
                session_id: session_id.clone(),
                text: "hello".to_owned(),
                submission_id: "live-sub-1".to_owned(),
            }),
        )
        .await;
        assert!(matches!(
            wait_reply(&out_rx, id).await,
            Reply::PromptSubmit(_)
        ));
        assert_eq!(collect_turn_text(&out_rx).await, EXPECTED_TURN_ONE);

        let id = send_call(
            &cmd_tx,
            Call::PromptSubmit(PromptSubmitParams {
                profile: "default".to_owned(),
                session_id: session_id.clone(),
                text: "stream slowly".to_owned(),
                submission_id: "live-sub-2".to_owned(),
            }),
        )
        .await;
        assert!(matches!(
            wait_reply(&out_rx, id).await,
            Reply::PromptSubmit(_)
        ));
        wait_first_delta(&out_rx).await;

        drop_tx.send(()).await.expect("drop server side socket");
        let reconnect_states = collect_states_until_ready(&out_rx).await;
        assert_eq!(
            reconnect_states,
            vec![
                ConnState::Backoff,
                ConnState::Connecting,
                ConnState::Handshaking,
                ConnState::Ready
            ]
        );

        let id = send_call(
            &cmd_tx,
            Call::SessionResume(SessionResumeParams {
                profile: "default".to_owned(),
                session_id: session_id.clone(),
                display_projection: true,
            }),
        )
        .await;
        assert!(matches!(
            wait_reply(&out_rx, id).await,
            Reply::SessionResume(_)
        ));

        cmd_tx.send(Command::Shutdown).await.expect("send shutdown");
    });

    pump_thread.join().expect("pump thread exited cleanly");
    let _ = stop_proxy.try_send(());
    eprintln!("LIVE NET TEST PASSED");
}
