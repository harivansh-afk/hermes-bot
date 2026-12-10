use hermes_core::{
    Activity, Attention, Client, Creation, Effect, Input, Link, Row, RowBody, Session,
};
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
const ADMIN: &str = include_str!("../../../fixtures/admin.jsonl");
const ADMIN_REFUSED: &str = include_str!("../../../fixtures/admin_refused.jsonl");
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

    fn calls(&self, method: &str) -> Vec<(&Json, Result<Json, RpcError>)> {
        self.lines
            .iter()
            .filter(|line| line["dir"] == "out" && line["frame"]["method"] == method)
            .map(|sent| {
                let answer = self
                    .lines
                    .iter()
                    .find(|line| line["dir"] == "in" && line["frame"]["id"] == sent["frame"]["id"])
                    .unwrap_or_else(|| panic!("recording has no reply to a {method} call"));
                match decode(&answer["frame"].to_string()).expect("recorded frame decodes") {
                    Inbound::Reply { outcome, .. } => (&sent["frame"]["params"], outcome),
                    other => panic!("expected a reply, got {other:?}"),
                }
            })
            .collect()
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

fn typed<T: serde::de::DeserializeOwned>(outcome: &Result<Json, RpcError>) -> T {
    let result = outcome.clone().expect("recorded call succeeded");
    serde_json::from_value(result).expect("recorded result decodes")
}

fn create(name: &str, description: &str) -> Input {
    Input::Create {
        name: name.to_owned(),
        description: description.to_owned(),
    }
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
        let mut undisturbed = open_chat(&recording);
        feed(&mut undisturbed, &events);
        let preview = undisturbed.bots()[0].preview.clone();
        assert!(!preview.is_empty());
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
            assert_eq!(client.bots()[0].preview, preview);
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
    assert_eq!(client.bots()[0].preview, "stream across reconnect");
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
    assert_eq!(second.bots()[0].model, "fake-model");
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

#[test]
fn a_created_bot_is_cloned_from_the_default_and_selected_once_listed() {
    let admin = Recording::new(ADMIN);
    let creates = admin.calls("profiles.create");
    let (sent, created) = &creates[0];
    let lists = admin.calls("profiles.list");
    let mut client = Client::new(SEED);
    assert!(list_bots(&mut client, &admin).is_empty());

    let call = one(client.step(create("helper", "Helps with fixtures"), NOW));
    assert_eq!(call.call.method(), "profiles.create");
    assert_eq!(call.call.params(), **sent);
    let pending = Creation::Pending {
        name: "helper".to_owned(),
    };
    assert_eq!(client.creation(), &pending);
    assert!(client.step(create("second", ""), NOW).is_empty());
    assert_eq!(client.creation(), &pending);

    let relist = one(ok(
        &mut client,
        &call,
        Reply::ProfilesCreate(typed(created)),
    ));
    assert_eq!(relist.call, Call::ProfilesList);
    assert_eq!(client.creation(), &pending);
    assert_eq!(client.selected(), Some("default"));

    ok(
        &mut client,
        &relist,
        Reply::ProfilesList(typed(&lists[1].1)),
    );
    assert_eq!(client.creation(), &Creation::Idle);
    assert_eq!(client.selected(), Some("helper"));
    let bots = client.bots();
    let helper = bots
        .iter()
        .find(|bot| bot.profile == "helper")
        .expect("the roster lists the new bot");
    assert_eq!(
        (helper.description.as_str(), helper.is_default),
        ("Helps with fixtures", false)
    );
    assert!(
        bots.iter()
            .any(|bot| bot.is_default && bot.model == "fake-model")
    );
    assert!(client.rows().is_empty());
}

#[test]
fn a_refused_name_fails_with_the_words_hermes_sent() {
    let refused = Recording::new(ADMIN_REFUSED);
    let mut client = Client::new(SEED);
    list_bots(&mut client, &refused);
    for (sent, outcome) in refused.calls("profiles.create") {
        let name = sent["name"].as_str().expect("create names the bot");
        let error = outcome.expect_err("hermes refused this name");
        let call = one(client.step(create(name, ""), NOW));
        assert_eq!(call.call.params(), *sent);
        let after = client.step(
            Input::Reply {
                tag: call.tag,
                reply: Err(error.clone()),
            },
            NOW,
        );
        assert!(after.is_empty(), "{after:?}");
        let Creation::Failed {
            name: failed,
            message,
        } = client.creation()
        else {
            panic!("the refused create did not fail: {:?}", client.creation());
        };
        assert_eq!(failed, name);
        assert!(message.contains(name) && error.message.starts_with(message.as_str()));
        assert!(
            message.ends_with('.') && !message.contains('`'),
            "{message}"
        );
        assert_eq!(client.selected(), Some("default"));
    }
}

#[test]
fn a_create_without_a_connection_fails_instead_of_waiting() {
    let admin = Recording::new(ADMIN);
    let mut client = Client::new(SEED);
    assert!(client.step(create("helper", ""), NOW).is_empty());
    assert!(matches!(
        client.creation(),
        Creation::Failed { name, message } if name == "helper" && !message.is_empty()
    ));

    list_bots(&mut client, &admin);
    one(client.step(create("helper", ""), NOW));
    client.step(Input::Conn(ConnState::Backoff), NOW);
    assert!(matches!(
        client.creation(),
        Creation::Failed { name, message } if name == "helper" && !message.is_empty()
    ));
}

#[test]
fn a_refused_token_stays_refused_through_retries_until_hermes_accepts_one() {
    let mut client = Client::new(SEED);
    assert_eq!(client.link(), Link::Connecting);
    let retries = [
        ConnState::Refused,
        ConnState::Connecting,
        ConnState::Backoff,
        ConnState::Connecting,
        ConnState::Handshaking,
    ];
    for state in retries {
        assert!(client.step(Input::Conn(state), NOW).is_empty());
        assert_eq!(client.link(), Link::Refused, "{state:?}");
    }
    one(client.step(Input::Conn(ConnState::Ready), NOW));
    assert_eq!(client.link(), Link::Online);
    client.step(Input::Conn(ConnState::Backoff), NOW);
    assert_eq!(client.link(), Link::Offline);
}

#[test]
fn inspecting_lists_the_routines_of_the_selected_bot_only() {
    let admin = Recording::new(ADMIN);
    let lists = admin.calls("profiles.list");
    let crons = admin.calls("cron.manage");
    let mut client = Client::new(SEED);
    let listing = one(client.step(Input::Conn(ConnState::Ready), NOW));
    ok(
        &mut client,
        &listing,
        Reply::ProfilesList(typed(&lists[1].1)),
    );
    assert_eq!(client.selected(), Some("default"));
    assert_eq!(client.routines(), None);

    let (sent, listed) = &crons[0];
    let inspect = one(client.step(Input::Inspect, NOW));
    assert_eq!(inspect.call.method(), "cron.manage");
    assert_eq!(inspect.call.params(), **sent);
    ok(&mut client, &inspect, Reply::CronList(typed(listed)));
    let seen: Vec<_> = client
        .routines()
        .expect("routines arrived")
        .iter()
        .map(|routine| {
            (
                routine.name.as_str(),
                routine.schedule.as_str(),
                routine.enabled,
                routine.next_run.is_some(),
            )
        })
        .collect();
    assert_eq!(
        seen,
        [
            ("morning brief", "Every day at 9:00 AM", true, true),
            ("weekly review", "Every Friday at 5:00 PM", false, true),
        ]
    );
    let again = one(client.step(Input::Inspect, NOW));
    closed(&mut client, &again);
    assert_eq!(client.routines().map(<[_]>::len), Some(2));

    client.step(Input::Select("helper".to_owned()), NOW);
    assert_eq!(client.routines(), None);
    let inspect = one(client.step(Input::Inspect, NOW));
    assert_eq!(inspect.call.params(), *crons[1].0);
    closed(&mut client, &inspect);
    assert_eq!(client.routines(), Some(&[][..]));

    client.step(Input::Select("default".to_owned()), NOW);
    assert_eq!(client.routines().map(<[_]>::len), Some(2));

    client.step(Input::Conn(ConnState::Backoff), NOW);
    assert!(client.step(Input::Inspect, NOW).is_empty());
    assert_eq!(client.routines().map(<[_]>::len), Some(2));
}

#[test]
fn plugins_are_listed_once_asked_while_online() {
    let admin = Recording::new(ADMIN);
    let plugins = admin.calls("plugins.list");
    let (sent, listed) = &plugins[0];
    let mut client = Client::new(SEED);
    assert!(client.step(Input::Plugins, NOW).is_empty());
    list_bots(&mut client, &admin);
    assert_eq!(client.plugins(), None);

    let call = one(client.step(Input::Plugins, NOW));
    assert_eq!(call.call, Call::PluginsList);
    assert_eq!(call.call.params(), **sent);
    ok(&mut client, &call, Reply::PluginsList(typed(listed)));
    let rows = client.plugins().expect("plugins arrived");
    let recorded = listed.as_ref().expect("recorded call succeeded")["plugins"]
        .as_array()
        .expect("plugins is a list")
        .len();
    assert_eq!(rows.len(), recorded);
    assert!(
        rows.iter()
            .any(|row| row.name == "disk-cleanup" && row.version == "2.0.0" && !row.enabled)
    );
    assert!(rows.iter().any(|row| row.enabled));
}

#[test]
fn previews_are_one_plain_line_from_the_server_and_from_live_rows() {
    let admin = Recording::new(ADMIN);
    let mut listed = admin.calls("profiles.list")[1]
        .1
        .clone()
        .expect("recorded call succeeded");
    listed["profiles"][0]["canonical_session"]["preview"] =
        json!("- **Fri Dec 11, 1pm:** Dex x `Bu");
    let mut client = Client::new(SEED);
    let listing = one(client.step(Input::Conn(ConnState::Ready), NOW));
    ok(
        &mut client,
        &listing,
        Reply::ProfilesList(typed(&Ok(listed))),
    );
    assert_eq!(client.bots()[0].preview, "Fri Dec 11, 1pm: Dex x Bu");
    assert_eq!(
        client.saved_roster().bots[0].preview,
        "Fri Dec 11, 1pm: Dex x Bu"
    );

    let mut long = admin.calls("profiles.list")[1]
        .1
        .clone()
        .expect("recorded call succeeded");
    long["profiles"][0]["canonical_session"]["preview"] = json!("word ".repeat(500));
    let listing = one(client.step(Input::Conn(ConnState::Ready), NOW));
    ok(&mut client, &listing, Reply::ProfilesList(typed(&Ok(long))));
    let shown = client.bots()[0].preview.chars().count();
    assert!((1..=400).contains(&shown), "{shown}");

    let text = Recording::new(TEXT);
    let mut client = open_chat(&text);
    feed(&mut client, &text.events());
    assert_eq!(
        client.bots()[0].preview,
        "Hello from the fixture provider. This reply has markdown and two sentences."
    );
}
