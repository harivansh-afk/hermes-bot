use hermes_proto::{Event, Inbound, Json, decode};

const TEXT: &str = include_str!("../../../fixtures/text.jsonl");
const REASONING: &str = include_str!("../../../fixtures/reasoning.jsonl");
const TOOL: &str = include_str!("../../../fixtures/tool.jsonl");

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
