use hermes_core::{Activity, Applied, RowBody, Session};
use hermes_proto::{Envelope, Inbound, Json, decode};

const RECORDINGS: [&str; 3] = [
    include_str!("../../../fixtures/text.jsonl"),
    include_str!("../../../fixtures/reasoning.jsonl"),
    include_str!("../../../fixtures/tool.jsonl"),
];

enum Step {
    Submitted { submission_id: String, text: String },
    Event(Box<Envelope>),
}

fn lines(recording: &str) -> Vec<Json> {
    recording
        .lines()
        .map(|line| serde_json::from_str(line).expect("recording line is JSON"))
        .collect()
}

fn steps(recording: &str) -> Vec<Step> {
    lines(recording)
        .into_iter()
        .filter_map(|line| {
            let frame = &line["frame"];
            if line["dir"] == "out" {
                if frame["method"] != "prompt.submit" {
                    return None;
                }
                return Some(Step::Submitted {
                    submission_id: frame["params"]["submission_id"].as_str()?.to_owned(),
                    text: frame["params"]["text"].as_str()?.to_owned(),
                });
            }
            match decode(&frame.to_string()).expect("recorded frame decodes") {
                Inbound::Event(envelope) if envelope.seq.is_some() => Some(Step::Event(envelope)),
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
            RowBody::Tools { calls } => calls
                .iter()
                .map(|call| ("tool".to_owned(), call.name.clone()))
                .collect(),
            RowBody::Reasoning { .. } => vec![],
        })
        .collect()
}

fn feed(session: &mut Session, step: &Step) -> Applied {
    match step {
        Step::Submitted {
            submission_id,
            text,
        } => {
            session.submitted(submission_id, text);
            Applied::Changed
        }
        Step::Event(envelope) => session.apply(envelope),
    }
}

fn replay_after_drop(steps: &[Step], drop_at: usize, rewind: usize) -> Session {
    let mut session = Session::default();
    for step in &steps[..drop_at] {
        feed(&mut session, step);
    }
    let resume_from = drop_at.saturating_sub(rewind);
    for step in &steps[resume_from..] {
        if let Step::Event(envelope) = step {
            session.apply(envelope);
        } else if resume_from >= drop_at {
            feed(&mut session, step);
        }
    }
    session
}

#[test]
fn live_rows_match_the_server_transcript() {
    for recording in RECORDINGS {
        let mut session = Session::default();
        for step in steps(recording) {
            assert_eq!(feed(&mut session, &step), Applied::Changed);
        }
        assert_eq!(projected(&session), server_transcript(recording));
        assert_eq!(session.activity(), Activity::Idle);
    }
}

#[test]
fn a_drop_before_any_frame_with_any_replay_overlap_gives_the_same_rows() {
    for recording in RECORDINGS {
        let steps = steps(recording);
        let expected = server_transcript(recording);
        for drop_at in 0..=steps.len() {
            for rewind in 0..=drop_at {
                let session = replay_after_drop(&steps, drop_at, rewind);
                assert_eq!(
                    projected(&session),
                    expected,
                    "drop {drop_at} rewind {rewind}"
                );
            }
        }
    }
}

#[test]
fn a_skipped_event_is_reported_as_a_gap_and_changes_nothing() {
    let steps = steps(RECORDINGS[0]);
    let events: Vec<_> = steps
        .iter()
        .filter_map(|step| match step {
            Step::Event(envelope) => Some(envelope),
            Step::Submitted { .. } => None,
        })
        .collect();
    let mut session = Session::default();
    session.apply(events[0]);
    assert_eq!(session.apply(events[2]), Applied::Gap { last_seen: 1 });
    assert_eq!(session.last_seq(), 1);
}

#[test]
fn reasoning_precedes_its_answer() {
    let mut session = Session::default();
    for step in steps(RECORDINGS[1]) {
        feed(&mut session, &step);
    }
    let kinds: Vec<_> = session
        .rows()
        .iter()
        .map(|row| match row.body {
            RowBody::User { .. } => "user",
            RowBody::Reasoning { .. } => "reasoning",
            RowBody::Tools { .. } => "tools",
            RowBody::Assistant { .. } => "assistant",
        })
        .collect();
    assert_eq!(kinds, ["user", "reasoning", "assistant"]);
}
