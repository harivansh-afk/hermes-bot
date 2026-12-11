use hermes_core::{Activity, Applied, ChecklistStatus, RowBody, Session, SubagentStatus};
use hermes_proto::{Envelope, Inbound, Json, decode};

const RECORDINGS: [&str; 12] = [
    include_str!("../../../fixtures/text.jsonl"),
    include_str!("../../../fixtures/reasoning.jsonl"),
    include_str!("../../../fixtures/tool.jsonl"),
    include_str!("../../../fixtures/approval.jsonl"),
    include_str!("../../../fixtures/clarify.jsonl"),
    include_str!("../../../fixtures/queue.jsonl"),
    include_str!("../../../fixtures/interrupt.jsonl"),
    include_str!("../../../fixtures/parallel_tools.jsonl"),
    include_str!("../../../fixtures/error.jsonl"),
    include_str!("../../../fixtures/models.jsonl"),
    include_str!("../../../fixtures/clarify_batch.jsonl"),
    include_str!("../../../fixtures/masked_prompts.jsonl"),
];

const SUBAGENT_TODO_REACT: &str = include_str!("../../../fixtures/subagent_todo_react.jsonl");
const ATTACHMENTS: &str = include_str!("../../../fixtures/attachments.jsonl");

fn lines(recording: &str) -> Vec<Json> {
    recording
        .lines()
        .map(|line| serde_json::from_str(line).expect("recording line is JSON"))
        .collect()
}

fn events(recording: &str) -> Vec<Envelope> {
    lines(recording)
        .into_iter()
        .filter(|line| line["dir"] == "in")
        .filter_map(|line| {
            match decode(&line["frame"].to_string()).expect("recorded frame decodes") {
                Inbound::Event(envelope) if envelope.seq.is_some() => Some(*envelope),
                _ => None,
            }
        })
        .collect()
}

fn server_transcript(recording: &str) -> Vec<(String, String)> {
    let rows = lines(recording)
        .into_iter()
        .rev()
        .find_map(|line| line["frame"]["result"]["rows"].as_array().cloned())
        .expect("recording ends with a session.transcript reply");
    rows.iter()
        .map(|row| {
            let role = row["role"].as_str().expect("row has a role").to_owned();
            let text = if role == "tool" {
                &row["name"]
            } else {
                &row["text"]
            };
            (role, text.as_str().expect("row has text").to_owned())
        })
        .collect()
}

fn projected(session: &Session) -> Vec<(String, String)> {
    session
        .rows()
        .iter()
        .flat_map(|row| match &row.body {
            RowBody::User { text, .. } => vec![("user".to_owned(), text.clone())],
            RowBody::Assistant { text, .. } => vec![("assistant".to_owned(), text.clone())],
            RowBody::Failed { text } => vec![("failed".to_owned(), text.clone())],
            RowBody::Routine { text, .. } => vec![("routine".to_owned(), text.clone())],
            RowBody::Relay { text, .. } => vec![("relay".to_owned(), text.clone())],
            RowBody::Tools { calls } => calls
                .iter()
                .map(|call| ("tool".to_owned(), call.name.clone()))
                .collect(),
            RowBody::Reasoning { .. }
            | RowBody::Ask { .. }
            | RowBody::Subagent { .. }
            | RowBody::Checklist { .. } => vec![],
        })
        .collect()
}

fn assert_matches_server(session: &Session, recording: &str, context: &str) {
    let ours = projected(session);
    let theirs = server_transcript(recording);
    assert_eq!(
        ours.len(),
        theirs.len(),
        "{context}: {ours:?} vs {theirs:?}"
    );
    for ((our_role, our_text), (their_role, their_text)) in ours.iter().zip(&theirs) {
        if our_role == "failed" {
            assert_eq!(their_role, "assistant", "{context}");
            assert!(our_text.ends_with(their_text.as_str()), "{context}");
        } else {
            assert_eq!((our_role, our_text), (their_role, their_text), "{context}");
        }
    }
}

fn replay_after_drop(events: &[Envelope], drop_at: usize, rewind: usize) -> Session {
    let mut session = Session::default();
    for envelope in &events[..drop_at] {
        session.apply(envelope);
    }
    for envelope in &events[drop_at - rewind..] {
        session.apply(envelope);
    }
    session
}

#[test]
fn live_rows_match_the_server_transcript() {
    for (index, recording) in RECORDINGS.iter().enumerate() {
        let mut session = Session::default();
        for envelope in events(recording) {
            assert_eq!(session.apply(&envelope), Applied::Changed);
        }
        assert_matches_server(&session, recording, &format!("recording {index}"));
        assert_eq!(session.activity(), Activity::Idle);
        assert!(session.pending().is_empty());
    }
}

#[test]
fn a_drop_before_any_frame_with_any_replay_overlap_gives_the_same_rows() {
    for (index, recording) in RECORDINGS.iter().enumerate() {
        let events = events(recording);
        for drop_at in 0..=events.len() {
            for rewind in 0..=drop_at {
                let session = replay_after_drop(&events, drop_at, rewind);
                let context = format!("recording {index} drop {drop_at} rewind {rewind}");
                assert_matches_server(&session, recording, &context);
            }
        }
    }
}

#[test]
fn a_skipped_event_is_reported_as_a_gap_and_changes_nothing() {
    let events = events(RECORDINGS[0]);
    let mut session = Session::default();
    session.apply(&events[0]);
    assert_eq!(session.apply(&events[2]), Applied::Gap { last_seen: 1 });
    assert_eq!(session.last_seq(), 1);
}

fn kinds(recording: &str) -> Vec<&'static str> {
    let mut session = Session::default();
    for envelope in events(recording) {
        session.apply(&envelope);
    }
    session
        .rows()
        .iter()
        .map(|row| match row.body {
            RowBody::User { .. } => "user",
            RowBody::Reasoning { .. } => "reasoning",
            RowBody::Tools { .. } => "tools",
            RowBody::Assistant { .. } => "assistant",
            RowBody::Failed { .. } => "failed",
            RowBody::Routine { .. } => "routine",
            RowBody::Relay { .. } => "relay",
            RowBody::Ask { settled: true, .. } => "answered",
            RowBody::Ask { settled: false, .. } => "asking",
            RowBody::Subagent { .. } => "subagent",
            RowBody::Checklist { .. } => "checklist",
        })
        .collect()
}

#[test]
fn row_kinds_per_recording() {
    assert_eq!(kinds(RECORDINGS[1]), ["user", "reasoning", "assistant"]);
    assert_eq!(
        kinds(RECORDINGS[5]),
        ["user", "assistant", "user", "assistant"]
    );
    assert_eq!(kinds(RECORDINGS[7]), ["user", "tools", "assistant"]);
    assert_eq!(kinds(RECORDINGS[8]), ["user", "failed"]);
    assert!(kinds(RECORDINGS[3]).contains(&"answered"));
    assert!(kinds(RECORDINGS[4]).contains(&"answered"));
}

#[test]
fn an_open_approval_blocks_until_it_is_settled() {
    let mut blocked = false;
    let mut session = Session::default();
    for envelope in events(RECORDINGS[3]) {
        session.apply(&envelope);
        blocked = blocked || session.activity() == Activity::Blocked;
    }
    assert!(blocked);
    assert_eq!(session.activity(), Activity::Idle);
}

const HELD_OUT: [&str; 4] = [
    include_str!("../../../fixtures/holdout/chain.jsonl"),
    include_str!("../../../fixtures/holdout/failing_tool.jsonl"),
    include_str!("../../../fixtures/holdout/text_before_tool.jsonl"),
    include_str!("../../../fixtures/holdout/two_turns.jsonl"),
];

#[test]
fn held_out_recordings_match_the_server_live_and_after_any_drop() {
    for (index, recording) in HELD_OUT.iter().enumerate() {
        let events = events(recording);
        let mut session = Session::default();
        for envelope in &events {
            assert_eq!(session.apply(envelope), Applied::Changed);
        }
        assert_matches_server(&session, recording, &format!("held-out {index}"));
        assert_eq!(session.activity(), Activity::Idle);
        for drop_at in 0..=events.len() {
            let session = replay_after_drop(&events, drop_at, drop_at.min(3));
            assert_matches_server(
                &session,
                recording,
                &format!("held-out {index} drop {drop_at}"),
            );
        }
    }
}

#[test]
fn subagent_todo_and_reaction_replay_goldens_and_drops() {
    let evs = events(SUBAGENT_TODO_REACT);
    let mut clean = Session::default();
    for envelope in &evs {
        assert_eq!(clean.apply(envelope), Applied::Changed);
    }
    assert_eq!(clean.activity(), Activity::Idle);
    assert!(clean.rows().iter().any(|row| {
        matches!(
            &row.body,
            RowBody::Checklist { revision: 1, items }
                if items.len() == 2
                    && items[0].status == ChecklistStatus::Completed
                    && items[1].status == ChecklistStatus::InProgress
        )
    }));
    assert!(clean.rows().iter().any(|row| {
        matches!(
            &row.body,
            RowBody::Subagent { id, title, status }
                if !id.is_empty() && title == "Check build status" && *status == SubagentStatus::Completed
        )
    }));
    assert!(clean.rows().iter().any(|row| {
        matches!(&row.body, RowBody::User { .. })
            && row
                .reactions
                .iter()
                .any(|r| r.emoji == "👍" && r.author == "agent")
    }));
    let clean_bodies: Vec<_> = clean.rows().iter().map(|r| r.body.clone()).collect();
    for drop_at in 0..=evs.len() {
        let session = replay_after_drop(&evs, drop_at, drop_at.min(3));
        let got: Vec<_> = session.rows().iter().map(|r| r.body.clone()).collect();
        assert_eq!(got, clean_bodies, "subagent drop {drop_at}");
    }
}

#[test]
fn attachments_replay_golden_and_drops() {
    let evs = events(ATTACHMENTS);
    let mut clean = Session::default();
    for envelope in &evs {
        assert_eq!(clean.apply(envelope), Applied::Changed);
    }
    assert_eq!(clean.activity(), Activity::Idle);
    let theirs = server_transcript(ATTACHMENTS);
    assert_eq!(theirs.len(), 2);
    let ours = projected(&clean);
    assert_eq!(ours.len(), 2);
    assert_eq!(ours[0].0, "user");
    assert!(theirs[0].1.starts_with(&ours[0].1));
    assert_eq!(ours[1], theirs[1]);

    let clean_bodies: Vec<_> = clean.rows().iter().map(|r| r.body.clone()).collect();
    for drop_at in 0..=evs.len() {
        let session = replay_after_drop(&evs, drop_at, drop_at.min(3));
        let got: Vec<_> = session.rows().iter().map(|r| r.body.clone()).collect();
        assert_eq!(got, clean_bodies, "attachments drop {drop_at}");
    }
}
