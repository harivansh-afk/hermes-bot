use hermes_core::{Applied, Row, RowBody, Session};
use hermes_proto::{Envelope, Inbound, decode};

const RECORDINGS: [&str; 18] = [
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
    include_str!("../../../fixtures/subagent_todo_react.jsonl"),
    include_str!("../../../fixtures/attachments.jsonl"),
    include_str!("../../../fixtures/holdout/chain.jsonl"),
    include_str!("../../../fixtures/holdout/failing_tool.jsonl"),
    include_str!("../../../fixtures/holdout/text_before_tool.jsonl"),
    include_str!("../../../fixtures/holdout/two_turns.jsonl"),
];
const RUNS_PER_RECORDING: u64 = 300;
const MULTIPLIER: u64 = 6_364_136_223_846_793_005;
const INCREMENT: u64 = 1_442_695_040_888_963_407;

struct Random(u64);

impl Random {
    fn below(&mut self, bound: usize) -> usize {
        self.0 = self.0.wrapping_mul(MULTIPLIER).wrapping_add(INCREMENT);
        ((self.0 >> 33) as usize) % bound
    }
}

fn events(recording: &str) -> Vec<Envelope> {
    recording
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).expect("line is JSON"))
        .filter(|line| line["dir"] == "in")
        .filter_map(|line| {
            match decode(&line["frame"].to_string()).expect("recorded frame decodes") {
                Inbound::Event(envelope) if envelope.seq.is_some() => Some(*envelope),
                _ => None,
            }
        })
        .collect()
}

fn bodies(rows: &[Row]) -> Vec<&RowBody> {
    rows.iter().map(|row| &row.body).collect()
}

fn disturbed(events: &[Envelope], random: &mut Random) -> Session {
    let mut session = Session::default();
    let mut next = 0;
    while next < events.len() {
        let delivered = match random.below(4) {
            0 => random.below(next + 1),
            1 => (next + 1 + random.below(3)).min(events.len() - 1),
            _ => next,
        };
        let expected = match delivered.cmp(&next) {
            std::cmp::Ordering::Less => Applied::Duplicate,
            std::cmp::Ordering::Equal => Applied::Changed,
            std::cmp::Ordering::Greater => Applied::Gap {
                last_seen: next as u64,
            },
        };
        assert_eq!(session.apply(&events[delivered]), expected);
        if delivered == next {
            next += 1;
        }
    }
    session
}

#[test]
fn duplicates_and_skips_in_any_order_never_change_the_rows() {
    for (index, recording) in RECORDINGS.iter().enumerate() {
        let events = events(recording);
        let mut clean = Session::default();
        for envelope in &events {
            clean.apply(envelope);
        }
        let mut random = Random(index as u64 + 1);
        for run in 0..RUNS_PER_RECORDING {
            let session = disturbed(&events, &mut random);
            assert_eq!(
                bodies(session.rows()),
                bodies(clean.rows()),
                "recording {index} run {run}"
            );
            assert_eq!(session.activity(), clean.activity());
        }
    }
}
