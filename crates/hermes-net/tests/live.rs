#[path = "../../../fixtures/harness.rs"]
mod harness;

use std::thread;
use std::time::Duration;

use async_channel::{Receiver, Sender, bounded};
use async_io::Timer;
use futures_lite::future::{block_on, race};
use harness::{DropProxy, spawn_hermes};
use hermes_net::{Command, Endpoint, run};
use hermes_proto::{
    Call, CallId, ConnState, Event, Output, PromptSubmitParams, Reply, SessionCreateParams,
    SessionResumeParams,
};

const EXPECTED_TURN_ONE: &str = "Hello over a real socket from the fake provider.";
const STEP_TIMEOUT: Duration = Duration::from_secs(30);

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
    let Some(info) = spawn_hermes("live_net") else {
        eprintln!("SKIPPED: live test requires HERMES_BIN, HERMES_PYTHON, and HERMES_SRC");
        return;
    };
    let proxy = DropProxy::start(info.port);

    let endpoint = Endpoint::new(
        &format!("ws://127.0.0.1:{}", proxy.port),
        info.token.clone(),
    )
    .expect("build endpoint");
    assert!(
        !format!("{endpoint:?}").contains(&info.token),
        "Endpoint Debug must redact token"
    );

    let stranger = Endpoint::new(
        &format!("ws://127.0.0.1:{}", proxy.port),
        format!("{}-wrong", info.token),
    )
    .expect("build endpoint");
    let (stranger_tx, stranger_rx) = bounded::<Command>(1);
    let (refused_tx, refused_rx) = bounded(16);
    let stranger_thread = thread::spawn(move || block_on(run(stranger, stranger_rx, refused_tx)));
    block_on(async {
        let mut states = Vec::new();
        while states.len() < 2 {
            if let Output::State(state) = next_output(&refused_rx).await {
                states.push(state);
            }
        }
        assert_eq!(states, [ConnState::Connecting, ConnState::Refused]);
    });
    drop(stranger_tx);
    stranger_thread.join().expect("refused pump exited cleanly");

    let (cmd_tx, cmd_rx) = bounded(32);
    let (out_tx, out_rx) = bounded(256);
    let pump_thread = thread::spawn(move || block_on(run(endpoint, cmd_rx, out_tx)));

    block_on(async {
        let initial_states = race(collect_states_until_ready(&out_rx), async {
            Timer::after(STEP_TIMEOUT).await;
            panic!("gateway did not become ready: startup deadline exceeded")
        })
        .await;
        let retries = initial_states
            .strip_suffix(&[
                ConnState::Connecting,
                ConnState::Handshaking,
                ConnState::Ready,
            ])
            .expect("expected a complete handshake");
        for attempt in retries.chunks(3) {
            assert_eq!(
                attempt,
                [
                    ConnState::Connecting,
                    ConnState::Handshaking,
                    ConnState::Backoff
                ]
            );
        }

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
                attachments: Vec::new(),
                clarify_batch: false,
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
                attachments: Vec::new(),
                clarify_batch: false,
            }),
        )
        .await;
        assert!(matches!(
            wait_reply(&out_rx, id).await,
            Reply::PromptSubmit(_)
        ));
        wait_first_delta(&out_rx).await;

        proxy.drop_socket();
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
                omit_messages: None,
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
    eprintln!("LIVE NET TEST PASSED");
}
