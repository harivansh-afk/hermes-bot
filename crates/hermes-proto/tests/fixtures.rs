use hermes_proto::{
    ClarifyBatchRequest, Event, Inbound, Json, SecretRequest, SubagentEventKind, SudoRequest,
    decode,
};

const TEXT: &str = include_str!("../../../fixtures/text.jsonl");
const REASONING: &str = include_str!("../../../fixtures/reasoning.jsonl");
const TOOL: &str = include_str!("../../../fixtures/tool.jsonl");
const CHATS: &str = include_str!("../../../fixtures/chats.jsonl");
const MODELS: &str = include_str!("../../../fixtures/models.jsonl");
const CLARIFY_BATCH: &str = include_str!("../../../fixtures/clarify_batch.jsonl");
const MASKED_PROMPTS: &str = include_str!("../../../fixtures/masked_prompts.jsonl");
const ROUTINES: &str = include_str!("../../../fixtures/routines.jsonl");
const SUBAGENT_TODO_REACT: &str = include_str!("../../../fixtures/subagent_todo_react.jsonl");

fn events(recording: &str) -> Vec<Event> {
    recording
        .lines()
        .map(|line| serde_json::from_str::<Json>(line).expect("recording line is JSON"))
        .filter(|line| line["dir"] == "in")
        .map(|line| decode(&line["frame"].to_string()).expect("recorded frame decodes"))
        .filter_map(|inbound| match inbound {
            Inbound::Event(envelope) => Some(envelope.event),
            Inbound::Reply { .. } | Inbound::ServerRequest { .. } => None,
        })
        .collect()
}

fn streamed_text(events: &[Event]) -> String {
    events
        .iter()
        .filter_map(|event| match event {
            Event::MessageDelta(delta) => Some(delta.text.as_str()),
            _ => None,
        })
        .collect()
}

fn completed_text(events: &[Event]) -> &str {
    events
        .iter()
        .find_map(|event| match event {
            Event::MessageComplete(complete) => Some(complete.text.as_str()),
            _ => None,
        })
        .expect("recording has a message.complete")
}

#[test]
fn every_recorded_event_type_is_typed_except_usage() {
    for recording in [TEXT, REASONING, TOOL] {
        let unknown: Vec<_> = events(recording)
            .into_iter()
            .filter_map(|event| match event {
                Event::Unknown(kind) => Some(kind),
                _ => None,
            })
            .filter(|kind| kind != "session.usage")
            .collect();
        assert_eq!(unknown, Vec::<String>::new());
    }
}

#[test]
fn deltas_concatenate_to_the_completed_text() {
    for recording in [TEXT, REASONING] {
        let events = events(recording);
        assert_eq!(streamed_text(&events), completed_text(&events));
    }
}

#[test]
fn first_event_is_gateway_ready() {
    assert!(matches!(events(TEXT)[0], Event::GatewayReady(_)));
}

#[test]
fn tool_start_and_complete_share_a_call_id() {
    let events = events(TOOL);
    let started = events.iter().find_map(|event| match event {
        Event::ToolStart(start) => Some(&start.tool_call_id),
        _ => None,
    });
    let completed = events.iter().find_map(|event| match event {
        Event::ToolComplete(complete) => Some(&complete.tool_call_id),
        _ => None,
    });
    assert!(started.is_some());
    assert_eq!(started, completed);
}

#[test]
fn v2_events_decode_from_recordings() {
    let chat_events = events(CHATS);
    assert!(
        chat_events
            .iter()
            .any(|e| matches!(e, Event::SessionUpdated(_)))
    );
    assert!(
        chat_events
            .iter()
            .any(|e| matches!(e, Event::SessionsChanged(_)))
    );
    assert!(
        events(ROUTINES)
            .iter()
            .any(|e| matches!(e, Event::CronChanged))
    );

    let sub_events = events(SUBAGENT_TODO_REACT);
    assert!(
        sub_events
            .iter()
            .any(|e| matches!(e, Event::TodoUpdated(t) if t.todos.len() == 2))
    );
    assert!(
        sub_events
            .iter()
            .any(|e| matches!(e, Event::MessageReaction(r) if !r.reactions.is_empty()))
    );
    assert!(
        sub_events
            .iter()
            .any(|e| matches!(e, Event::Subagent(s) if s.kind == SubagentEventKind::Start))
    );
    assert!(
        sub_events
            .iter()
            .any(|e| matches!(e, Event::Subagent(s) if s.kind == SubagentEventKind::Complete))
    );
}

fn server_requests(recording: &str) -> Vec<(String, Json)> {
    recording
        .lines()
        .map(|line| serde_json::from_str::<Json>(line).expect("json"))
        .filter(|line| line["dir"] == "in")
        .filter_map(
            |line| match decode(&line["frame"].to_string()).expect("decodes") {
                Inbound::ServerRequest { method, params, .. } => Some((method, params)),
                _ => None,
            },
        )
        .collect()
}

#[test]
fn v2_server_requests_and_stale_generation_decode_from_recordings() {
    let clarify_req = server_requests(CLARIFY_BATCH)
        .into_iter()
        .find_map(|(method, params)| {
            (method == "clarify")
                .then(|| serde_json::from_value::<ClarifyBatchRequest>(params).expect("clarify"))
        })
        .expect("clarify server request recorded");
    assert_eq!(clarify_req.questions.len(), 2);

    let masked = server_requests(MASKED_PROMPTS);
    let sudo = masked
        .iter()
        .find(|(method, _)| method == "sudo")
        .map(|(_, p)| serde_json::from_value::<SudoRequest>(p.clone()).expect("sudo"))
        .expect("sudo recorded");
    assert!(sudo.command.contains("sudo"));
    let secret = masked
        .iter()
        .find(|(method, _)| method == "secret")
        .map(|(_, p)| serde_json::from_value::<SecretRequest>(p.clone()).expect("secret"))
        .expect("secret recorded");
    assert_eq!(secret.env_var, "FIXTURE_SECRET_KEY");

    let stale = MODELS
        .lines()
        .map(|l| serde_json::from_str::<Json>(l).expect("json"))
        .filter(|l| l["dir"] == "in")
        .find_map(
            |l| match decode(&l["frame"].to_string()).expect("decodes") {
                Inbound::Reply {
                    outcome: Err(err), ..
                } => err.stale_generation(),
                _ => None,
            },
        );
    assert!(stale.is_some());
}
