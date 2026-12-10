use hermes_core::{Activity, Attention, Client, Effect, Input, Link, Row, RowBody, Session};
use hermes_proto::{
    Call, ConnState, Envelope, Inbound, Json, ProfilesListReply, Reply, RpcError,
    SessionEventsSinceReply, SessionSnapshot, decode,
};
use serde_json::json;

const TEXT: &str = include_str!("../../../fixtures/text.jsonl");
const TOOL: &str = include_str!("../../../fixtures/tool.jsonl");
const APPROVAL: &str = include_str!("../../../fixtures/approval.jsonl");
const CLARIFY: &str = include_str!("../../../fixtures/clarify.jsonl");
const QUEUE: &str = include_str!("../../../fixtures/queue.jsonl");
const RECONNECT: &str = include_str!("../../../fixtures/reconnect.jsonl");
const NOW: i64 = 1_796_930_000;
const SEED: u64 = 7;
const FIRST_SUBMISSION: &str = "hb-0000000000000007-1";

struct Recording {
    lines: Vec<Json>,
}

impl Recording {
    fn new(text: &str) -> Self {
        let text = text.replace("\"sub-1\"", &format!("\"{FIRST_SUBMISSION}\""));
        Self {
            lines: text
                .lines()
                .map(|line| serde_json::from_str(line).expect("recording line is JSON"))
                .collect(),
        }
    }

    fn sent(&self, method: &str) -> &Json {
        self.lines
            .iter()
            .find(|line| line["dir"] == "out" && line["frame"]["method"] == method)
            .map(|line| &line["frame"])
            .unwrap_or_else(|| panic!("recording has no {method} call"))
    }

    fn result(&self, method: &str) -> Json {
        let id = &self.sent(method)["id"];
        self.lines
            .iter()
            .find(|line| line["dir"] == "in" && line["frame"]["id"] == *id)
            .map(|line| line["frame"]["result"].clone())
            .unwrap_or_else(|| panic!("recording has no {method} reply"))
    }

    fn events(&self) -> Vec<Envelope> {
        self.lines
            .iter()
            .filter(|line| line["dir"] == "in")
            .filter_map(|line| {
                match decode(&line["frame"].to_string()).expect("recorded frame decodes") {
                    Inbound::Event(envelope) if envelope.seq.is_some() => Some(*envelope),
                    _ => None,
                }
            })
            .collect()
    }

    fn profiles(&self) -> Reply {
        let list: ProfilesListReply =
            serde_json::from_value(self.result("profiles.list")).expect("profiles decode");
        Reply::ProfilesList(list)
    }

    fn snapshot(&self, last_sequence: u64) -> Box<SessionSnapshot> {
        let mut result = self.result("session.create");
        result["last_sequence"] = json!(last_sequence);
        Box::new(serde_json::from_value(result).expect("snapshot decodes"))
    }

    fn prompt(&self) -> String {
        self.sent("prompt.submit")["params"]["text"]
            .as_str()
            .expect("prompt has text")
            .to_owned()
    }
}

fn replay(envelopes: &[Envelope], last_sequence: u64) -> Reply {
    Reply::SessionEventsSince(SessionEventsSinceReply {
        events: envelopes.to_vec(),
        latest_seq: last_sequence,
        last_sequence,
        replay_epoch: String::new(),
        truncated: false,
        snapshot_required: false,
        count: envelopes.len() as u64,
        open_requests: Vec::new(),
    })
}

fn one(effects: Vec<Effect>) -> Effect {
    assert_eq!(effects.len(), 1, "{effects:?}");
    effects.into_iter().next().expect("one effect")
}

fn ok(client: &mut Client, effect: &Effect, reply: Reply) -> Vec<Effect> {
    client.step(
        Input::Reply {
            tag: effect.tag,
            reply: Ok(reply),
        },
        NOW,
    )
}

fn closed(client: &mut Client, effect: &Effect) -> Vec<Effect> {
    client.step(
        Input::Reply {
            tag: effect.tag,
            reply: Err(RpcError {
                code: -32000,
                message: "connection closed".to_owned(),
            }),
        },
        NOW,
    )
}

fn list_bots(client: &mut Client, recording: &Recording) -> Vec<Effect> {
    let listing = one(client.step(Input::Conn(ConnState::Ready), NOW));
    assert_eq!(listing.call, Call::ProfilesList);
    ok(client, &listing, recording.profiles())
}

fn open_chat(recording: &Recording) -> Client {
    let mut client = Client::new(SEED);
    assert!(list_bots(&mut client, recording).is_empty());
    let create = one(client.step(Input::Send(recording.prompt()), NOW));
    assert!(matches!(create.call, Call::SessionCreate(_)));
    let submit = one(ok(
        &mut client,
        &create,
        Reply::SessionCreate(recording.snapshot(0)),
    ));
    assert_eq!(
        submit.call.params(),
        recording.sent("prompt.submit")["params"]
    );
    client
}

fn reduced(envelopes: &[Envelope]) -> Vec<Row> {
    let mut session = Session::default();
    for envelope in envelopes {
        session.apply(envelope);
    }
    session.rows().to_vec()
}

fn bodies(rows: &[Row]) -> Vec<&RowBody> {
    rows.iter().map(|row| &row.body).collect()
}

fn feed(client: &mut Client, envelopes: &[Envelope]) {
    for envelope in envelopes {
        let effects = client.step(Input::Event(Box::new(envelope.clone())), NOW);
        assert!(effects.is_empty(), "{effects:?}");
    }
}

#[test]
fn a_prompt_shows_once_from_typing_to_the_finished_turn() {
    for text in [TEXT, TOOL, CLARIFY, QUEUE] {
        let recording = Recording::new(text);
        let mut client = open_chat(&recording);
        assert_eq!(client.link(), Link::Online);
        assert_eq!(client.selected(), Some("default"));
        let typed = client.rows();
        assert!(
            matches!(bodies(&typed)[..], [RowBody::User { text, .. }] if *text == recording.prompt())
        );
        for envelope in recording.events() {
            client.step(Input::Event(Box::new(envelope)), NOW);
            let users = client
                .rows()
                .iter()
                .filter(|row| matches!(&row.body, RowBody::User { text, .. } if *text == recording.prompt()))
                .count();
            assert_eq!(users, 1);
        }
        assert_eq!(
            bodies(&client.rows()),
            bodies(&reduced(&recording.events()))
        );
        let bot = &client.bots()[0];
        assert_eq!(bot.activity, Activity::Idle);
        assert_eq!(bot.attention, Attention::None);
        assert_eq!(bot.last_active_unix, Some(NOW));
    }
}

#[test]
fn a_drop_before_any_frame_ends_in_the_same_rows() {
    for text in [TEXT, TOOL, APPROVAL, CLARIFY, QUEUE] {
        let recording = Recording::new(text);
        let events = recording.events();
        let total = events.len() as u64;
        for drop_at in 0..=events.len() {
            let mut client = open_chat(&recording);
            feed(&mut client, &events[..drop_at]);
            assert!(client.step(Input::Conn(ConnState::Backoff), NOW).is_empty());
            assert_eq!(client.link(), Link::Offline);

            let resume = one(list_bots(&mut client, &recording));
            assert!(matches!(resume.call, Call::SessionResume(_)));
            let after = ok(
                &mut client,
                &resume,
                Reply::SessionResume(recording.snapshot(total)),
            );
            let missed = &events[drop_at..];
            if missed.is_empty() {
                assert!(after.is_empty(), "{after:?}");
            } else {
                let since = one(after);
                assert_eq!(since.call.method(), "session.events.since");
                assert_eq!(since.call.params()["last_seen"], json!(drop_at));
                let later = ok(&mut client, &since, replay(missed, total));
                assert!(later.is_empty(), "{later:?}");
            }
            assert_eq!(bodies(&client.rows()), bodies(&reduced(&events)));
        }
    }
}

#[test]
fn a_stale_epoch_rebuilds_the_chat_from_the_snapshot() {
    let recording = Recording::new(TEXT);
    let events = recording.events();
    let mut client = open_chat(&recording);
    feed(&mut client, &events[..3]);
    client.step(Input::Conn(ConnState::Backoff), NOW);
    let resume = one(list_bots(&mut client, &recording));

    let reconnect = Recording::new(RECONNECT);
    let snapshot: SessionSnapshot =
        serde_json::from_value(reconnect.result("session.resume")).expect("snapshot decodes");
    let after = ok(
        &mut client,
        &resume,
        Reply::SessionResume(Box::new(snapshot)),
    );
    assert!(after.is_empty(), "{after:?}");
    let rows = client.rows();
    assert!(
        matches!(bodies(&rows)[..], [RowBody::User { text, .. }] if text == "stream across reconnect")
    );
    assert!(matches!(
        client.bots()[0].activity,
        Activity::Thinking { .. }
    ));
}

#[test]
fn prompts_typed_offline_are_sent_once_in_order_after_reconnect() {
    let recording = Recording::new(TEXT);
    let mut client = Client::new(SEED);
    list_bots(&mut client, &recording);
    let create = one(client.step(Input::Send("first".to_owned()), NOW));
    client.step(Input::Conn(ConnState::Backoff), NOW);
    assert!(closed(&mut client, &create).is_empty());
    assert!(
        client
            .step(Input::Send("second".to_owned()), NOW)
            .is_empty()
    );
    assert_eq!(client.rows().len(), 2);

    let create = one(list_bots(&mut client, &recording));
    let submits = ok(
        &mut client,
        &create,
        Reply::SessionCreate(recording.snapshot(0)),
    );
    let texts: Vec<_> = submits
        .iter()
        .map(|effect| effect.call.params()["text"].clone())
        .collect();
    assert_eq!(texts, [json!("first"), json!("second")]);

    assert!(closed(&mut client, &submits[1]).is_empty());
    client.step(Input::Conn(ConnState::Backoff), NOW);
    let resume = one(list_bots(&mut client, &recording));
    let again = ok(
        &mut client,
        &resume,
        Reply::SessionResume(recording.snapshot(0)),
    );
    let texts: Vec<_> = again
        .iter()
        .map(|effect| effect.call.params()["text"].clone())
        .collect();
    assert_eq!(texts, [json!("first"), json!("second")]);
}

#[test]
fn a_restored_client_shows_the_saved_roster_and_rows_before_the_socket_connects() {
    let recording = Recording::new(TOOL);
    let mut first = open_chat(&recording);
    feed(&mut first, &recording.events());
    let roster = first.saved_roster();
    let rows = first.saved_chat("default").expect("chat is attached");

    let mut second = Client::new(SEED);
    second.restore(roster);
    second.restore_chat("default", rows);
    assert_eq!(second.link(), Link::Connecting);
    assert_eq!(second.selected(), Some("default"));
    assert_eq!(second.bots()[0].preview, "The command printed fixture.");
    assert_eq!(bodies(&second.rows()), bodies(&first.rows()));
}

#[test]
fn answers_go_out_as_the_recorded_calls() {
    for (text, request, respond, choice) in [
        (APPROVAL, "approval.request", "approval.respond", "once"),
        (CLARIFY, "clarify.request", "clarify.respond", "macOS"),
    ] {
        let recording = Recording::new(text);
        let mut client = open_chat(&recording);
        let mut prompt_id = String::new();
        for line in recording.lines.iter().filter(|line| line["dir"] == "in") {
            let frame = &line["frame"];
            if let Inbound::Event(envelope) = decode(&frame.to_string()).expect("frame decodes")
                && envelope.seq.is_some()
            {
                client.step(Input::Event(envelope), NOW);
            }
            if frame["params"]["type"] == request {
                prompt_id = frame["params"]["payload"]["prompt_id"]
                    .as_str()
                    .expect("prompt id")
                    .to_owned();
                break;
            }
        }
        assert_eq!(client.bots()[0].activity, Activity::Blocked);
        assert_eq!(client.bots()[0].attention, Attention::NeedsAnswer);
        let answer = one(client.step(
            Input::Answer {
                prompt_id,
                choice: choice.to_owned(),
            },
            NOW,
        ));
        assert_eq!(answer.call.method(), respond);
        assert_eq!(answer.call.params(), recording.sent(respond)["params"]);
    }
}
