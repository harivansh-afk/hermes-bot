use std::collections::BTreeMap;

use hermes_core::{
    Activity, Attention, ChecklistStatus, Client, Creation, Effect, Input, Link, MaskedKind,
    McpStatus, Question, ReactionTarget, RoutineState, Row, RowBody, Session, Step, SubagentStatus,
};
use hermes_proto::{
    Call, CommandsCatalogReply, ConnState, CronManageReply, Envelope, Event, FileAttachReply,
    ImageAttachReply, Inbound, Json, McpServersStatusReply, MessageReactReply, ModelOptionsReply,
    ProfilesConfigureReply, ProfilesListReply, Reply, RpcError, SessionEventsSinceReply,
    SessionInfo, SessionListReply, SessionMutateReply, SessionSnapshot, SessionTitle, decode,
};
use serde_json::json;

const TEXT: &str = include_str!("../../../fixtures/text.jsonl");
const REASONING: &str = include_str!("../../../fixtures/reasoning.jsonl");
const TOOL: &str = include_str!("../../../fixtures/tool.jsonl");
const PARALLEL_TOOLS: &str = include_str!("../../../fixtures/parallel_tools.jsonl");
const APPROVAL: &str = include_str!("../../../fixtures/approval.jsonl");
const CLARIFY: &str = include_str!("../../../fixtures/clarify.jsonl");
const QUEUE: &str = include_str!("../../../fixtures/queue.jsonl");
const RECONNECT: &str = include_str!("../../../fixtures/reconnect.jsonl");
const ADMIN: &str = include_str!("../../../fixtures/admin.jsonl");
const ADMIN_REFUSED: &str = include_str!("../../../fixtures/admin_refused.jsonl");
const CHATS: &str = include_str!("../../../fixtures/chats.jsonl");
const MODELS: &str = include_str!("../../../fixtures/models.jsonl");
const PROFILE_LOOK: &str = include_str!("../../../fixtures/profile_look.jsonl");
const PROFILE_MODEL: &str = include_str!("../../../fixtures/profile_model.jsonl");
const CLARIFY_BATCH: &str = include_str!("../../../fixtures/clarify_batch.jsonl");
const MASKED_PROMPTS: &str = include_str!("../../../fixtures/masked_prompts.jsonl");
const ROUTINES: &str = include_str!("../../../fixtures/routines.jsonl");
const SUBAGENT_TODO_REACT: &str = include_str!("../../../fixtures/subagent_todo_react.jsonl");
const ATTACHMENTS: &str = include_str!("../../../fixtures/attachments.jsonl");
const DETAILS_RPC: &str = include_str!("../../../fixtures/details_rpc.jsonl");
const GLOBAL_CHANGES: &str = include_str!("../../../fixtures/global_changes.jsonl");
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

fn detail(client: &mut Client, method: &str) -> Effect {
    let profile = client.selected().unwrap().to_owned();
    client
        .step(Input::Inspect(profile), NOW)
        .into_iter()
        .find(|effect| effect.call.method() == method)
        .unwrap()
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
                data: None,
            }),
        },
        NOW,
    )
}

fn typed<T: serde::de::DeserializeOwned>(outcome: &Result<Json, RpcError>) -> T {
    let result = outcome.clone().expect("recorded call succeeded");
    serde_json::from_value(result).expect("recorded result decodes")
}

fn star() -> hermes_core::BotLook {
    hermes_core::BotLook {
        shape: "star".to_owned(),
        desktop_shape: "hexagon".to_owned(),
        color: "blue".to_owned(),
        extras: vec!["shades".to_owned(), "wings".to_owned()],
    }
}

fn create(name: &str, description: &str) -> Input {
    Input::Create {
        name: name.to_owned(),
        description: description.to_owned(),
        look: star(),
    }
}

#[test]
fn missing_created_profile_never_gives_the_selected_bot_its_look() {
    let rec = Recording::new(ADMIN);
    let mut client = Client::new(SEED);
    list_bots(&mut client, &rec);
    let before = client.bots();
    let write = one(client.step(create("helper", ""), NOW));
    let refresh = one(ok(
        &mut client,
        &write,
        Reply::ProfilesCreate(typed(&rec.calls("profiles.create")[0].1)),
    ));
    assert!(ok(&mut client, &refresh, rec.profiles()).is_empty());
    assert_eq!(client.bots(), before);
    assert!(matches!(client.creation(), Creation::Failed { .. }));
}

fn list_bots(client: &mut Client, recording: &Recording) -> Vec<Effect> {
    let listing = one(client.step(Input::Conn(ConnState::Ready), NOW));
    assert_eq!(listing.call, Call::ProfilesList);
    ok(client, &listing, recording.profiles())
}

#[test]
fn a_stop_lost_with_the_socket_is_sent_again_while_the_turn_still_runs() {
    for finished_offline in [false, true] {
        let recording = Recording::new(TEXT);
        let events = recording.events();
        let mut client = open_chat(&recording);
        let mut fed = 0;
        while client.bots()[0].activity == Activity::Idle {
            feed(&mut client, &events[fed..=fed]);
            fed += 1;
        }
        let stop = one(client.step(Input::Interrupt, NOW));
        assert_eq!(stop.call.method(), "session.interrupt");
        assert_eq!(stop.call.params()["hold_queue"], true);
        assert!(closed(&mut client, &stop).is_empty());
        assert!(client.step(Input::Conn(ConnState::Backoff), NOW).is_empty());

        let total = events.len() as u64;
        let resume = one(list_bots(&mut client, &recording));
        let after = if finished_offline {
            let since = one(ok(
                &mut client,
                &resume,
                Reply::SessionResume(recording.snapshot(total)),
            ));
            ok(&mut client, &since, replay(&events[fed..], total))
        } else {
            let mut snapshot = recording.snapshot(fed as u64);
            snapshot.running = true;
            ok(&mut client, &resume, Reply::SessionResume(snapshot))
        };
        let resent = after
            .iter()
            .filter(|effect| effect.call.method() == "session.interrupt")
            .count();
        assert_eq!(resent, usize::from(!finished_offline), "{after:?}");
    }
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
            let rows = client.rows();
            let users: Vec<&Row> = rows
                .iter()
                .filter(|row| matches!(&row.body, RowBody::User { text, .. } if *text == recording.prompt()))
                .collect();
            assert_eq!(users.len(), 1);
            assert!(
                users[0].at_unix.is_some(),
                "the prompt lost its time while queued"
            );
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
    assert!(again.is_empty());
    let items = client.queue_items();
    assert_eq!(items.len(), 2);
    for (item, original) in items.into_iter().zip(submits) {
        let retry = item
            .actions
            .into_iter()
            .find(|action| action.op == hermes_core::QueueOp::Retry)
            .unwrap();
        let retried = one(client.step(Input::Queue(retry), NOW));
        assert_eq!(retried.call, original.call);
    }
}

#[path = "client/composer.rs"]
mod composer;
#[path = "client/copy.rs"]
mod copy;
#[path = "client/history.rs"]
mod history;
#[path = "client/inspector.rs"]
mod inspector;
#[path = "client/queue.rs"]
mod queue;
#[path = "client/reactions.rs"]
mod reactions;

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

fn question_answer(id: &str, choice: &str) -> Input {
    Input::Answer {
        prompt_id: id.to_owned(),
        choice: choice.to_owned(),
    }
}

fn settled_answer(client: &Client) -> Option<String> {
    client
        .rows()
        .iter()
        .find_map(|row| match &row.body {
            RowBody::Ask {
                settled: true,
                answer,
                ..
            } => Some(answer.clone()),
            _ => None,
        })
        .expect("prompt is closed")
}

#[test]
fn canonical_answers_only_credit_the_winning_reply_in_either_order() {
    for (trace, method, choice) in [
        (APPROVAL, "approval.respond", "once"),
        (CLARIFY, "clarify.respond", "macOS"),
    ] {
        let rec = Recording::new(&trace.replace("\"default\"", "\"research\""));
        let events = rec.events();
        let end = events
            .iter()
            .position(|e| {
                matches!(
                    e.event,
                    Event::ApprovalSettled(_) | Event::ClarifySettled(_)
                )
            })
            .unwrap();
        for (event_first, accepted) in [(false, false), (false, true), (true, false), (true, true)]
        {
            let mut client = open_chat(&rec);
            feed(&mut client, &events[..end]);
            let mut result: hermes_proto::PromptResponseReply =
                serde_json::from_value(rec.result(method)).unwrap();
            let send = question_answer(&result.prompt_id, choice);
            let effect = one(client.step(send, NOW));
            assert_eq!(effect.call.params()["profile"], "research");
            if event_first {
                feed(&mut client, &events[end..=end]);
                assert_eq!(settled_answer(&client), None);
            }
            if !accepted {
                result.status = "already_resolved".to_owned();
            }
            let reply = match effect.call {
                Call::ApprovalRespond(_) => Reply::ApprovalRespond(result),
                Call::ClarifyRespond(_) => Reply::ClarifyRespond(result),
                _ => panic!("expected prompt response"),
            };
            ok(&mut client, &effect, reply);
            assert_ne!(client.bots()[0].attention, Attention::NeedsAnswer);
            let expected = accepted.then_some(choice);
            assert_eq!(settled_answer(&client).as_deref(), expected);
            if !event_first {
                feed(&mut client, &events[end..=end]);
                assert_eq!(settled_answer(&client).as_deref(), expected);
            }
        }
    }
}

fn cancel_question(sid: &str, id: &str, method: &str) -> Input {
    Input::Event(Box::new(Envelope {
        session_id: Some(sid.to_owned()),
        replay_epoch: None,
        admission_id: None,
        execution_generation: None,
        seq: None,
        event: Event::RequestCancel(hermes_proto::RequestCancel {
            id: id.to_owned(),
            method: method.to_owned(),
            reason: "resolved".to_owned(),
        }),
    }))
}

fn queued_approval(sid: &str, id: &str) -> Input {
    Input::ServerRequest {
        id: id.to_owned(),
        method: "approval".to_owned(),
        params: json!({
            "session_id": sid,
            "request_id": "queue-1",
            "choices": ["deny", "once"],
            "command": "fixture",
            "description": "Fixture approval"
        }),
    }
}

#[test]
fn server_approval_uses_rpc_id_and_only_offered_choices() {
    let (mut client, sid) = open_side_chat(&Recording::new(CLARIFY_BATCH));
    client.step(queued_approval("unattached", "other"), NOW);
    let replies = client.take_server_replies();
    assert_eq!(replies[0].outcome.as_ref().unwrap_err().code, 4404);
    for id in ["rpc", "rpc", "alias"] {
        assert!(client.step(queued_approval(&sid, id), NOW).is_empty());
    }
    assert!(matches!(bodies(&client.rows())[..], [RowBody::Ask {
        question: Question::Approval { choices, .. }, settled: false, ..
    }] if choices == &["deny", "once"]));
    for (id, choice) in [
        ("queue-1", "once"),
        ("rpc", "always"),
        ("rpc", "once"),
        ("rpc", "deny"),
    ] {
        assert!(client.step(question_answer(id, choice), NOW).is_empty());
    }
    let replies = client.take_server_replies();
    assert_eq!(replies.len(), 1);
    assert_eq!(replies[0].id, "rpc");
    assert_eq!(replies[0].outcome, Ok(json!({"choice": "once"})));
    client.server_reply_refused("rpc");
    client.step(question_answer("rpc", "deny"), NOW);
    assert_eq!(
        client.take_server_replies()[0].outcome,
        Ok(json!({"choice": "deny"}))
    );
}

#[test]
fn canonical_answers_retry_after_refusal_and_ignore_obsolete_generations() {
    for (trace, method, choice) in [
        (APPROVAL, "approval.respond", "once"),
        (CLARIFY, "clarify.respond", "macOS"),
    ] {
        let rec = Recording::new(trace);
        let mut client = open_chat(&rec);
        let id = rec.sent(method)["params"]["prompt_id"].as_str().unwrap();
        let mut events = rec.events().into_iter();
        for event in events.by_ref() {
            let asked = matches!(
                event.event,
                Event::ApprovalRequest(_) | Event::ClarifyRequest(_)
            );
            feed(&mut client, &[event]);
            if asked {
                break;
            }
        }
        let first = one(client.step(question_answer(id, choice), NOW));
        assert!(client.step(question_answer(id, choice), NOW).is_empty());
        closed(&mut client, &first);
        assert!(client.rows().iter().any(|row| matches!(
            &row.body,
            RowBody::Ask {
                settled: false,
                attempt: 1,
                answer: None,
                ..
            }
        )));
        let second = one(client.step(question_answer(id, choice), NOW));
        assert_eq!(second.call.params(), first.call.params());
        closed(&mut client, &second);
        let mut next = events.next().unwrap();
        next.execution_generation = Some(2);
        next.event = Event::RequestCancel(hermes_proto::RequestCancel {
            id: "another".to_owned(),
            method: "sudo".to_owned(),
            reason: "resolved".to_owned(),
        });
        feed(&mut client, &[next]);
        assert!(client.step(question_answer(id, choice), NOW).is_empty());
        assert!(client.take_server_replies().is_empty());
    }
}

#[test]
fn replay_merges_locks_and_retires_missing_requests() {
    let rec = Recording::new(CLARIFY_BATCH);
    let (id, params) = server_request_from(&rec, "clarify");
    let mut req = hermes_proto::OpenRequest {
        id,
        method: "clarify".to_owned(),
        params,
    };
    let mut session = Session::default();
    session.apply_open_requests(std::slice::from_ref(&req), None);
    req.params["answers"] = json!({"q1": null});
    session.apply_open_requests(std::slice::from_ref(&req), None);
    assert!(matches!(bodies(session.rows())[..], [RowBody::Ask {
        question: Question::ClarifyBatch { answers, .. }, settled: false, ..
    }] if answers.get("q1") == Some(&None)));
    session.apply_open_requests(&[], None);
    session.apply_open_requests(&[req], None);
    assert!(matches!(
        bodies(session.rows())[..],
        [RowBody::Ask { settled: true, .. }]
    ));
}

#[test]
fn resume_at_the_same_sequence_restores_only_this_sessions_open_requests() {
    let rec = Recording::new(CLARIFY_BATCH);
    let (mut client, sid) = open_side_chat(&rec);
    let (id, mut params) = server_request_from(&rec, "clarify");
    params["questions"][0]["choices"] = Json::Null;
    params["answers"] = Json::Null;
    let req = hermes_proto::OpenRequest {
        id,
        method: "clarify".to_owned(),
        params,
    };
    let mut other = req.clone();
    other.id = "other".to_owned();
    other.params["session_id"] = json!("somewhere-else");
    let prompt_id = req.id.clone();
    for requests in [vec![req.clone(), other], vec![req], Vec::new()] {
        client.step(Input::Conn(ConnState::Backoff), NOW);
        let resumes = list_bots(&mut client, &rec);
        let resume = resumes
            .iter()
            .find(|e| e.call.params()["session_id"] == sid)
            .unwrap();
        let mut snapshot: SessionSnapshot = typed(&rec.calls("session.create")[1].1);
        let empty = requests.is_empty();
        snapshot.open_requests = Some(requests);
        ok(
            &mut client,
            resume,
            Reply::SessionResume(Box::new(snapshot)),
        );
        assert!(matches!(bodies(&client.rows())[..], [RowBody::Ask {
            settled, question: Question::ClarifyBatch { questions, .. }, ..
        }] if *settled == empty && questions[0].choices.is_empty()));
        if !empty {
            client.step(
                Input::AnswerBatch {
                    prompt_id: prompt_id.clone(),
                    answers: BTreeMap::new(),
                },
                NOW,
            );
            assert_eq!(client.take_server_replies().len(), 1);
        }
    }
}

#[test]
fn batch_history_shows_the_answers_hermes_received() {
    let rec = Recording::new(CLARIFY_BATCH);
    let mut snap = rec.snapshot(0);
    snap.display_messages =
        Some(serde_json::from_value(rec.result("session.transcript")["rows"].clone()).unwrap());
    let session = Session::from_snapshot(&snap);
    assert!(session.rows().iter().any(|row| matches!(&row.body,
        RowBody::Ask { settled: true, question: Question::ClarifyBatch {
            outcome: Some(hermes_core::BatchOutcome::Submitted), answers, ..
        }, .. } if answers["q0"].as_deref() == Some("Blue") && answers["q1"].as_deref() == Some("Large"))));
}

#[test]
fn a_late_first_lock_cannot_replace_an_edited_answer_or_submit_the_batch() {
    let rec = Recording::new(CLARIFY_BATCH);
    let (mut client, _) = open_side_chat(&rec);
    let (id, params) = server_request_from(&rec, "clarify");
    client.step(
        Input::ServerRequest {
            id: id.clone(),
            method: "clarify".into(),
            params,
        },
        NOW,
    );
    let lock = |answer| Input::LockAnswer {
        prompt_id: id.clone(),
        question_id: "q0".into(),
        answer,
    };
    let first = one(client.step(lock(Some("Blue".into())), NOW));
    assert_eq!(first.call.params(), rec.sent("clarify.lock")["params"]);
    let edit = one(client.step(lock(None), NOW));
    assert!(edit.call.params()["answer"].is_null());
    let response = Reply::ClarifyLock(serde_json::from_value(rec.result("clarify.lock")).unwrap());
    ok(&mut client, &edit, response.clone());
    ok(&mut client, &first, response);
    assert!(matches!(bodies(&client.rows())[..], [RowBody::Ask {
        question: Question::ClarifyBatch { answers, .. }, settled: false, ..
    }] if answers.get("q0") == Some(&None)));
    assert!(client.take_server_replies().is_empty());
}

#[test]
fn batch_rejects_unknown_ids_and_submits_complete_edited_answers() {
    let rec = Recording::new(CLARIFY_BATCH);
    let (mut client, _) = open_side_chat(&rec);
    let (id, mut params) = server_request_from(&rec, "clarify");
    params["answers"] = json!({"q0": "Red"});
    client.step(
        Input::ServerRequest {
            id: id.clone(),
            method: "clarify".to_owned(),
            params,
        },
        NOW,
    );
    for key in ["unknown", "q0", "q1", "q1"] {
        let answer = (key != "q1").then(|| "Blue".to_owned());
        client.step(
            Input::AnswerBatch {
                prompt_id: id.clone(),
                answers: BTreeMap::from([(key.to_owned(), answer)]),
            },
            NOW,
        );
    }
    let replies = client.take_server_replies();
    assert_eq!(replies.len(), 1);
    assert_eq!(
        replies[0].outcome,
        Ok(json!({
            "answers": {"q0": "Blue", "q1": null}, "outcome": "submitted"
        }))
    );
}

#[test]
fn exhaustive_four_step_server_question_races() {
    for (trace, method) in [
        (MASKED_PROMPTS, "secret"),
        (MASKED_PROMPTS, "sudo"),
        (CLARIFY_BATCH, "clarify"),
        (CLARIFY_BATCH, "approval"),
    ] {
        let rec = Recording::new(trace);
        let (_, sid) = open_side_chat(&rec);
        let (id, request) = if method == "approval" {
            ("rpc".to_owned(), queued_approval(&sid, "rpc"))
        } else {
            let (id, params) = server_request_from(&rec, method);
            (
                id.clone(),
                Input::ServerRequest {
                    id,
                    method: method.to_owned(),
                    params,
                },
            )
        };
        let answer = match method {
            "clarify" => Input::AnswerBatch {
                prompt_id: id.clone(),
                answers: BTreeMap::new(),
            },
            "approval" => question_answer(&id, "once"),
            _ => question_answer(&id, "masked-test-value"),
        };
        let actions = [
            request,
            cancel_question(&sid, &id, method),
            answer,
            question_answer("stale", "masked-test-value"),
            Input::Conn(ConnState::Backoff),
        ];
        for path in 0..actions.len().pow(4) {
            exercise_question_path(open_side_chat(&rec).0, &actions, path, method);
        }
    }
}

fn exercise_question_path(mut client: Client, actions: &[Input], path: usize, method: &str) {
    let mut open = false;
    let mut ended = false;
    for step in 0..4 {
        let action = path / actions.len().pow(step) % actions.len();
        let valid = open && !ended && action == 2;
        open |= action == 0;
        ended |= valid || action == 1 || action == 4;
        assert!(client.step(actions[action].clone(), NOW).is_empty());
        assert_eq!(
            client.take_server_replies().len(),
            usize::from(valid),
            "{method} {path} {step}"
        );
        let rows = client.rows();
        assert!(
            rows.iter()
                .filter(|row| matches!(row.body, RowBody::Ask { .. }))
                .count()
                <= 1
        );
        assert!(
            !serde_json::to_string(&rows)
                .unwrap()
                .contains("masked-test-value")
        );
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
        (
            helper.description.as_str(),
            helper.look_shape.as_str(),
            helper.is_default,
            helper.pinned
        ),
        ("Helps with fixtures", "star", false, false)
    );
    assert!(
        bots.iter()
            .any(|bot| bot.is_default && bot.pinned && bot.model == "fake-model")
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

fn with_routines(admin: &Recording) -> Client {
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
    let inspect = detail(&mut client, "cron.manage");
    assert_eq!(inspect.call.method(), "cron.manage");
    assert_eq!(inspect.call.params(), **sent);
    ok(&mut client, &inspect, Reply::CronList(typed(listed)));
    client
}

#[test]
fn inspecting_lists_the_routines_of_the_selected_bot_only() {
    let admin = Recording::new(ADMIN);
    let crons = admin.calls("cron.manage");
    let mut client = with_routines(&admin);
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
    let again = detail(&mut client, "cron.manage");
    closed(&mut client, &again);
    assert_eq!(client.routines().map(<[_]>::len), Some(2));

    let requests = client.step(Input::Inspect("helper".into()), NOW);
    assert_eq!(requests.len(), 4);
    assert!(requests.iter().all(|effect| match &effect.call {
        Call::ProfilesDescribe { name } => name == "helper",
        call => call.params()["profile"] == "helper",
    }));
    assert_eq!(client.selected(), Some("default"));
    client.step(Input::Select("helper".to_owned()), NOW);
    assert_eq!(client.routines(), None);
    let inspect = requests
        .into_iter()
        .find(|e| e.call.method() == "cron.manage")
        .unwrap();
    assert_eq!(inspect.call.params(), *crons[1].0);
    closed(&mut client, &inspect);
    assert_eq!(client.routines(), Some(&[][..]));

    client.step(Input::Select("default".to_owned()), NOW);
    assert_eq!(client.routines().map(<[_]>::len), Some(2));

    client.step(Input::Conn(ConnState::Backoff), NOW);
    assert!(
        client
            .step(Input::Inspect("default".into()), NOW)
            .is_empty()
    );
    assert_eq!(client.routines().map(<[_]>::len), Some(2));
}

#[test]
fn switching_profiles_rejects_a_delayed_delete_of_a_known_routine() {
    let mut client = with_routines(&Recording::new(ADMIN));
    let stale = Input::DeleteRoutine {
        profile: "default".into(),
        job_id: client.routines().unwrap()[0].id.clone(),
    };
    client.step(Input::Select("helper".to_owned()), NOW);
    assert_eq!(client.selected(), Some("helper"));
    assert!(client.step(stale, NOW).is_empty());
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

fn open_side_chat(recording: &Recording) -> (Client, String) {
    let mut client = Client::new(SEED);
    assert!(list_bots(&mut client, recording).is_empty());
    let creates = recording.calls("session.create");
    let side_snap: SessionSnapshot = typed(&creates[1].1);
    let sid = side_snap.session_id.clone();
    let call = one(client.step(
        Input::CreateChat {
            profile: "default".to_owned(),
        },
        NOW,
    ));
    assert_eq!(call.call.method(), "session.create");
    assert_eq!(call.call.params()["source"], json!("gui"));
    assert!(
        ok(
            &mut client,
            &call,
            Reply::SessionCreate(Box::new(side_snap))
        )
        .is_empty()
    );
    assert_eq!(client.selected_chat(), Some(sid.as_str()));
    (client, sid)
}

fn server_request_from(recording: &Recording, target_method: &str) -> (String, Json) {
    recording
        .lines
        .iter()
        .filter(|line| line["dir"] == "in")
        .find_map(|line| {
            match decode(&line["frame"].to_string()).expect("recorded frame decodes") {
                Inbound::ServerRequest { id, method, params } if method == target_method => {
                    Some((id, params))
                }
                _ => None,
            }
        })
        .unwrap_or_else(|| panic!("recording has no {target_method} server request"))
}

fn all_events(recording: &Recording) -> Vec<Envelope> {
    recording
        .lines
        .iter()
        .filter(|line| line["dir"] == "in")
        .filter_map(|line| {
            match decode(&line["frame"].to_string()).expect("recorded frame decodes") {
                Inbound::Event(envelope) => Some(*envelope),
                _ => None,
            }
        })
        .collect()
}

fn title_of(client: &Client, session_id: &str) -> String {
    client
        .chats("default")
        .iter()
        .find(|chat| chat.id == session_id)
        .map(|chat| chat.title.clone())
        .unwrap_or_default()
}

#[test]
fn an_automatic_title_never_replaces_one_the_user_set() {
    let rec = Recording::new(CHATS);
    let (mut client, side_sid) = open_side_chat(&rec);
    let auto_title = Envelope {
        session_id: Some(side_sid.clone()),
        seq: None,
        replay_epoch: None,
        execution_generation: None,
        admission_id: None,
        event: Event::SessionTitle(SessionTitle {
            session_id: side_sid.clone(),
            title: "Auto Titled".to_owned(),
        }),
    };
    client.step(Input::Event(Box::new(auto_title.clone())), NOW);
    assert_eq!(title_of(&client, &side_sid), "Auto Titled");

    client.step(
        Input::RenameChat {
            profile: "default".to_owned(),
            session_id: side_sid.clone(),
            title: "Project Notes".to_owned(),
        },
        NOW,
    );
    client.step(Input::Event(Box::new(auto_title)), NOW);
    assert_eq!(title_of(&client, &side_sid), "Project Notes");

    let lists = rec.calls("session.list");
    let list_calls = client.step(Input::ListChats("default".to_owned()), NOW);
    let mut stale: SessionListReply = typed(&lists[2].1);
    let row = stale
        .sessions
        .iter_mut()
        .find(|row| row.id == side_sid)
        .expect("side chat is listed");
    row.title = "Auto Titled".to_owned();
    ok(&mut client, &list_calls[0], Reply::SessionList(stale));
    assert_eq!(title_of(&client, &side_sid), "Project Notes");
}

#[test]
fn randomized_same_bot_interleavings_preserve_rows_activity_and_submission_destination() {
    let recording = Recording::new(TEXT);
    let events = recording.events();
    let mut random = 0x5ece02bu64;
    for run in 0..128 {
        let mut client = open_chat(&recording);
        let first = client.selected_chat().unwrap().to_owned();
        let mut second = recording.snapshot(0);
        second.session_id = format!("side-{run}");
        let other = second.session_id.clone();
        let create = one(client.step(
            Input::CreateChat {
                profile: "default".into(),
            },
            NOW,
        ));
        let select = |id: &str| Input::SelectChat {
            profile: "default".into(),
            session_id: id.into(),
        };
        if run % 2 == 0 {
            client.step(select(&first), NOW);
        }
        ok(&mut client, &create, Reply::SessionCreate(second));
        let mut on_side = run % 2 != 0;
        let mut sent = Vec::new();
        for (index, event) in events.iter().enumerate() {
            random = random
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            if random >> 63 != 0 {
                on_side = !on_side;
                client.step(select(if on_side { &other } else { &first }), NOW);
            }
            let expected = if on_side { &other } else { &first };
            assert_eq!(
                client.selected_chat(),
                Some(expected.as_str()),
                "run {run} step {index}"
            );
            let before = client.rows();
            client.step(Input::Event(Box::new(event.clone())), NOW);
            if random & 4 != 0 {
                client.step(Input::Event(Box::new(event.clone())), NOW);
            }
            if on_side {
                assert_eq!(client.rows(), before, "run {run} step {index}");
                assert_idle_chat(&client, &other);
                if random & 8 != 0 {
                    let text = format!("side-{index}");
                    let submit = one(client.step(interrupting_draft(&client, &text), NOW));
                    assert_eq!(submit.call.params()["session_id"], other);
                    sent.push(text);
                }
            }
        }
        client.step(select(&first), NOW);
        assert_no_side_messages(&client, &sent);
        assert!(
            client
                .queue_items()
                .iter()
                .all(|item| !sent.contains(&item.text))
        );
        client.step(select(&other), NOW);
        let displayed: Vec<_> = client
            .rows()
            .into_iter()
            .filter_map(|row| match row.body {
                RowBody::User { text, .. } => Some(text),
                _ => None,
            })
            .chain(client.queue_items().into_iter().map(|item| item.text))
            .collect();
        assert_eq!(displayed, sent);
    }
}

fn assert_no_side_messages(client: &Client, sent: &[String]) {
    for row in client.rows() {
        if let RowBody::User { text, .. } = row.body {
            assert!(!sent.contains(&text));
        }
    }
}

fn assert_idle_chat(client: &Client, id: &str) {
    assert!(client.activity().is_none());
    assert!(client.current_turn().is_none());
    let chats = client.chats("default");
    assert_eq!(
        chats.iter().find(|c| c.id == id).unwrap().activity,
        Activity::Idle
    );
}

fn interrupting_draft(client: &Client, text: &str) -> Input {
    Input::Submit(hermes_core::Submission {
        profile: client.selected().unwrap().to_owned(),
        session_id: client.selected_chat().map(str::to_owned),
        attachments: client.draft_attachments(),
        text: text.to_owned(),
        interrupt: true,
    })
}

#[test]
fn navigation_before_dispatch_rejects_the_previous_chats_draft() {
    let (mut client, _) = open_side_chat(&Recording::new(CHATS));
    let draft = interrupting_draft(&client, "only for the side chat");
    client.step(
        Input::SelectChat {
            profile: "default".into(),
            session_id: "another-chat".into(),
        },
        NOW,
    );
    assert_eq!(client.selected_chat(), Some("another-chat"));
    assert!(client.step(draft, NOW).is_empty());
    assert_eq!(client.take_submission_result(), Some(false));
    assert!(client.rows().is_empty());
}

#[test]
fn offline_interrupt_waits_for_resume_and_precedes_the_new_submission() {
    let recording = Recording::new(TEXT);
    let mut client = open_chat(&recording);
    for (index, event) in recording.events().into_iter().enumerate() {
        client.step(Input::Event(Box::new(event)), NOW);
        if client.bots()[0].activity == Activity::Idle {
            continue;
        }
        client.step(Input::Conn(ConnState::Backoff), NOW);
        let input = interrupting_draft(&client, "after reconnect");
        assert!(client.step(input, NOW).is_empty());
        assert_eq!(client.take_submission_result(), Some(true));
        let resume = one(list_bots(&mut client, &recording));
        let mut snapshot = recording.snapshot(index as u64 + 1);
        snapshot.running = true;
        let effects = ok(&mut client, &resume, Reply::SessionResume(snapshot));
        let methods: Vec<_> = effects.iter().map(|effect| effect.call.method()).collect();
        assert_eq!(methods, ["session.interrupt"]);
        assert!(effects[0].call.params().get("hold_queue").is_none());
        assert!(client.queue_items().is_empty());
        return;
    }
    panic!("turn never started");
}

#[test]
fn interrupt_waits_for_the_running_turn_to_release_before_submitting_once() {
    let recording = Recording::new(TEXT);
    let mut client = open_chat(&recording);
    let mut events = recording.events().into_iter();
    while client.bots()[0].activity == Activity::Idle {
        client.step(Input::Event(Box::new(events.next().unwrap())), NOW);
    }
    let stop = one(client.step(interrupting_draft(&client, "change of plan"), NOW));
    assert_eq!(stop.call.method(), "session.interrupt");
    assert!(stop.call.params().get("hold_queue").is_none());
    assert!(client.step(Input::Interrupt, NOW).is_empty());
    let mut sends = Vec::new();
    for event in events {
        assert!(client.queue_items().is_empty());
        let effects = client.step(Input::Event(Box::new(event.clone())), NOW);
        if !effects.is_empty() {
            assert_eq!(client.bots()[0].activity, Activity::Idle);
            sends.extend(effects);
        }
        assert!(client.step(Input::Event(Box::new(event)), NOW).is_empty());
    }
    let send = one(sends);
    assert_eq!(send.call.method(), "prompt.submit");
    assert_eq!(send.call.params()["text"], "change of plan");
    assert!(client.queue_items().is_empty());
}

#[test]
fn stale_list_pages_cannot_replace_a_new_refresh() {
    let rec = Recording::new(CHATS);
    let (mut client, _) = open_side_chat(&rec);
    let lists = rec.calls("session.list");
    let mut stored: SessionListReply = typed(&lists[3].1);
    let mut first = stored.clone();
    first.sessions.clear();
    first.next_cursor = Some("older".into());
    let refresh = |client: &mut Client| client.step(Input::ListChats("default".into()), NOW);
    let initial = refresh(&mut client);
    let stale = one(ok(
        &mut client,
        &initial[1],
        Reply::SessionList(first.clone()),
    ));
    let current = refresh(&mut client);
    let page = one(ok(&mut client, &current[1], Reply::SessionList(first)));
    assert_eq!(page.call.params()["cursor"], "older");
    ok(&mut client, &page, Reply::SessionList(stored.clone()));
    let chats = client.chats("default");
    assert!(chats.len() > 1);
    stored.sessions.clear();
    ok(&mut client, &stale, Reply::SessionList(stored));
    assert_eq!(client.chats("default"), chats);
}

#[test]
fn chats_per_bot_merge_live_and_stored_crud_and_protect_bot_chat() {
    let rec = Recording::new(CHATS);
    let (mut client, side_sid) = open_side_chat(&rec);
    let lists = rec.calls("session.list");
    let live_after_restart: SessionListReply = typed(&lists[2].1);
    let stored_after_restart: SessionListReply = typed(&lists[3].1);
    assert!(!stored_after_restart.sessions.is_empty());

    let list_calls = client.step(Input::ListChats("default".to_owned()), NOW);
    assert_eq!(list_calls.len(), 2);
    ok(
        &mut client,
        &list_calls[0],
        Reply::SessionList(live_after_restart),
    );
    ok(
        &mut client,
        &list_calls[1],
        Reply::SessionList(stored_after_restart),
    );

    let listed = client.chats("default");
    assert!(listed.len() >= 3);
    assert!(listed[0].is_bot_chat);
    assert_eq!(listed[0].title, "Bot Chat");
    let bot_chat_id = listed[0].id.clone();

    assert!(
        client
            .step(
                Input::DeleteChat {
                    profile: "default".to_owned(),
                    session_id: bot_chat_id.clone(),
                },
                NOW,
            )
            .is_empty()
    );
    assert!(client.chats("default").iter().any(|c| c.id == bot_chat_id));

    let mutates = rec.calls("session.mutate");
    let rename_call = one(client.step(
        Input::RenameChat {
            profile: "default".to_owned(),
            session_id: side_sid.clone(),
            title: "Project Notes".to_owned(),
        },
        NOW,
    ));
    let rename_reply: SessionMutateReply = typed(&mutates[0].1);
    ok(
        &mut client,
        &rename_call,
        Reply::SessionMutate(rename_reply),
    );
    assert_eq!(title_of(&client, &side_sid), "Project Notes");

    let pin_call = one(client.step(
        Input::PinChat {
            profile: "default".to_owned(),
            session_id: side_sid.clone(),
            pinned: true,
        },
        NOW,
    ));
    let sidebar_reply: SessionMutateReply = typed(&mutates[1].1);
    ok(&mut client, &pin_call, Reply::SessionMutate(sidebar_reply));
    assert!(
        client
            .chats("default")
            .iter()
            .find(|c| c.id == side_sid)
            .is_some_and(|c| c.pinned && c.unread)
    );

    let select_effects = client.step(
        Input::SelectChat {
            profile: "default".to_owned(),
            session_id: side_sid.clone(),
        },
        NOW,
    );
    let read = select_effects
        .iter()
        .find(|e| {
            e.call.method() == "session.mutate"
                && e.call.params()["payload"]["unread"] == json!(false)
        })
        .expect("selecting the chat marks it read");
    ok(&mut client, read, mutated(&side_sid, "sidebar", 3));

    let changed = all_events(&rec)
        .into_iter()
        .find(|e| matches!(e.event, Event::SessionsChanged(_)))
        .expect("sessions.changed recorded");
    let refreshed = client.step(Input::Event(Box::new(changed)), NOW);
    assert_eq!(refreshed.len(), 2);

    let del_call = one(client.step(
        Input::DeleteChat {
            profile: "default".to_owned(),
            session_id: side_sid.clone(),
        },
        NOW,
    ));
    let del_reply: SessionMutateReply = typed(&mutates[2].1);
    ok(&mut client, &del_call, Reply::SessionMutate(del_reply));
    assert!(!client.chats("default").iter().any(|c| c.id == side_sid));
    assert_eq!(client.selected_chat(), Some(bot_chat_id.as_str()));
}

#[test]
fn a_mutation_refused_for_revision_conflict_is_resent_at_the_revision_hermes_reports() {
    let rec = Recording::new(CHATS);
    let (mut client, side_sid) = open_side_chat(&rec);
    let delete = one(client.step(
        Input::DeleteChat {
            profile: "default".to_owned(),
            session_id: side_sid,
        },
        NOW,
    ));
    let retry = one(client.step(
        Input::Reply {
            tag: delete.tag,
            reply: Err(RpcError {
                code: 4001,
                message: "revision_conflict".to_owned(),
                data: Some(json!({
                    "reason": "revision_conflict",
                    "revision": 7,
                    "execution_generation": 1
                })),
            }),
        },
        NOW,
    ));
    assert_eq!(retry.call.params()["operation"], json!("delete"));
    assert_eq!(retry.call.params()["expected_revision"], json!(7));
}

fn mutated(session_id: &str, operation: &str, revision: u64) -> Reply {
    Reply::SessionMutate(
        serde_json::from_value(json!({
            "session_id": session_id,
            "operation": operation,
            "revision": revision,
        }))
        .expect("mutate reply"),
    )
}

#[test]
fn changes_to_one_chat_go_out_one_at_a_time_each_at_the_revision_of_the_last_reply() {
    let rec = Recording::new(CHATS);
    let (mut client, side_sid) = open_side_chat(&rec);
    let chat = |title: &str| Input::RenameChat {
        profile: "default".to_owned(),
        session_id: side_sid.clone(),
        title: title.to_owned(),
    };
    let rename = one(client.step(chat("Plans"), NOW));
    let queued = [
        Input::PinChat {
            profile: "default".to_owned(),
            session_id: side_sid.clone(),
            pinned: true,
        },
        Input::DeleteChat {
            profile: "default".to_owned(),
            session_id: side_sid.clone(),
        },
        chat("Dropped behind the delete"),
    ];
    for input in queued {
        assert!(client.step(input, NOW).is_empty());
    }

    let pin = one(ok(&mut client, &rename, mutated(&side_sid, "rename", 3)));
    assert_eq!(pin.call.params()["payload"]["pinned"], json!(true));
    assert_eq!(pin.call.params()["expected_revision"], json!(3));

    let refused = Err(RpcError {
        code: 4001,
        message: "revision_conflict".to_owned(),
        data: Some(json!({
            "reason": "revision_conflict",
            "revision": 5,
            "execution_generation": 0
        })),
    });
    let pin_again = one(client.step(
        Input::Reply {
            tag: pin.tag,
            reply: refused,
        },
        NOW,
    ));
    assert_eq!(pin_again.call.params()["payload"]["pinned"], json!(true));
    assert_eq!(pin_again.call.params()["expected_revision"], json!(5));

    let delete = one(ok(
        &mut client,
        &pin_again,
        mutated(&side_sid, "sidebar", 6),
    ));
    assert_eq!(delete.call.params()["operation"], json!("delete"));
    assert_eq!(delete.call.params()["expected_revision"], json!(6));

    assert!(ok(&mut client, &delete, mutated(&side_sid, "delete", 7)).is_empty());
    assert!(!client.chats("default").iter().any(|c| c.id == side_sid));
}

#[test]
fn a_change_refused_while_the_session_is_busy_waits_for_it_to_settle() {
    let rec = Recording::new(CHATS);
    let (mut client, side_sid) = open_side_chat(&rec);
    let delete = one(client.step(
        Input::DeleteChat {
            profile: "default".to_owned(),
            session_id: side_sid.clone(),
        },
        NOW,
    ));
    let busy = Err(RpcError {
        code: 4001,
        message: "session_busy".to_owned(),
        data: Some(json!({"reason": "session_busy"})),
    });
    let held = client.step(
        Input::Reply {
            tag: delete.tag,
            reply: busy,
        },
        NOW,
    );
    assert!(held.is_empty(), "nothing is sent while the session is busy");
    assert!(client.chats("default").iter().any(|c| c.id == side_sid));

    let settled = Envelope {
        session_id: Some(side_sid.clone()),
        seq: None,
        replay_epoch: None,
        execution_generation: None,
        admission_id: None,
        event: Event::SessionInfo(SessionInfo {
            running: Some(false),
            revision: Some(9),
            execution_generation: None,
            pending: None,
            queue_held: None,
            title: None,
            model: None,
            provider: None,
        }),
    };
    let again = one(client.step(Input::Event(Box::new(settled)), NOW));
    assert_eq!(again.call.params()["operation"], json!("delete"));
    assert_eq!(again.call.params()["expected_revision"], json!(9));

    assert!(ok(&mut client, &again, mutated(&side_sid, "delete", 10)).is_empty());
    assert!(!client.chats("default").iter().any(|c| c.id == side_sid));
}

#[test]
fn side_chat_keeps_outbox_and_resumes_across_reconnect() {
    let rec = Recording::new(CHATS);
    let (mut client, side_sid) = open_side_chat(&rec);
    client.step(Input::Conn(ConnState::Backoff), NOW);
    assert!(
        client
            .step(Input::Send("queued offline".to_owned()), NOW)
            .is_empty()
    );
    assert_eq!(client.rows().len(), 1);

    let resumes = list_bots(&mut client, &rec);
    let side_resume = resumes
        .iter()
        .find(|e| e.call.params()["session_id"] == json!(side_sid))
        .expect("side chat resumes on reconnect");
    let mut snap: SessionSnapshot = typed(&rec.calls("session.create")[1].1);
    snap.last_sequence = 0;
    let submits = ok(
        &mut client,
        side_resume,
        Reply::SessionResume(Box::new(snap)),
    );
    let submit = one(submits);
    assert_eq!(submit.call.method(), "prompt.submit");
    assert_eq!(submit.call.params()["session_id"], json!(side_sid));
    assert_eq!(submit.call.params()["text"], json!("queued offline"));
}

#[test]
fn latest_model_request_owns_the_result_even_when_it_fails() {
    use hermes_core::ModelCatalog;

    let rec = Recording::new(MODELS);
    let (mut client, _) = open_side_chat(&rec);
    let first = one(client.step(Input::ListModels, NOW));
    let second = one(client.step(Input::ListModels, NOW));
    closed(&mut client, &second);
    let mut options: ModelOptionsReply = typed(&rec.calls("model.options")[0].1);
    ok(&mut client, &first, Reply::ModelOptions(options.clone()));
    assert_eq!(client.models(), &ModelCatalog::Failed);

    let retry = one(client.step(Input::ListModels, NOW));
    assert_eq!(client.models(), &ModelCatalog::Loading);
    options.providers.clear();
    ok(&mut client, &retry, Reply::ModelOptions(options));
    assert_eq!(client.models(), &ModelCatalog::Ready(vec![]));
}

#[test]
fn model_picker_orders_user_providers() {
    let rec = Recording::new(MODELS);
    let (mut client, _sid) = open_side_chat(&rec);
    let opts_call = one(client.step(Input::ListModels, NOW));
    assert_eq!(opts_call.call.method(), "model.options");
    let opts_reply: ModelOptionsReply = typed(&rec.calls("model.options")[0].1);
    ok(&mut client, &opts_call, Reply::ModelOptions(opts_reply));

    let choices = client.models().choices();
    assert!(!choices.is_empty());
    assert_eq!(choices[0].provider, "custom:agents-alpha");
    assert_eq!(choices[0].model, "fake-model");
    assert!(choices.iter().any(|c| c.provider == "openai-api"));
}

fn default_model(client: &Client) -> String {
    client
        .bots()
        .into_iter()
        .find(|bot| bot.profile == "default")
        .map(|bot| bot.model)
        .unwrap_or_default()
}

#[test]
fn a_picked_model_is_the_bot_default_read_back_from_hermes_after_any_confirm() {
    let rec = Recording::new(PROFILE_MODEL);
    let mut client = Client::new(SEED);
    list_bots(&mut client, &rec);
    assert_eq!(default_model(&client), "fake-model");
    let configures = rec.calls("profiles.configure");
    let describe = |model: &str| {
        let mut details = Recording::new(include_str!("../../../fixtures/inspector.jsonl"))
            .result("profiles.describe");
        details["model"]["default"] = json!(model);
        details["model"]["provider"] = json!("custom:agents-alpha");
        Reply::ProfilesDescribe(serde_json::from_value(details).unwrap())
    };
    let pick = |model: &str, provider: &str, confirmed: bool| Input::PickModel {
        profile: "default".to_owned(),
        model: model.to_owned(),
        provider: provider.to_owned(),
        confirmed,
    };

    let write = one(client.step(pick("alpha-2", "custom:agents-alpha", false), NOW));
    assert_eq!(write.call.params(), *configures[0].0);
    let refresh = one(ok(
        &mut client,
        &write,
        Reply::ProfilesConfigure(typed(&configures[0].1)),
    ));
    assert_eq!(
        refresh.call,
        Call::ProfilesDescribe {
            name: "default".into()
        }
    );
    ok(&mut client, &refresh, describe("alpha-2"));
    assert_eq!(default_model(&client), "alpha-2");
    assert!(client.take_model_error().is_none());

    let guarded = one(client.step(pick("openai/gpt-5.5-pro", "openrouter", false), NOW));
    assert_eq!(guarded.call.params(), *configures[1].0);
    assert!(
        ok(
            &mut client,
            &guarded,
            Reply::ProfilesConfigure(typed(&configures[1].1)),
        )
        .is_empty()
    );
    let confirm = client.model_confirm().expect("confirm asked");
    assert_eq!(confirm.model, "openai/gpt-5.5-pro");
    assert!(confirm.message.contains("EXPENSIVE MODEL WARNING"));
    assert_eq!(default_model(&client), "alpha-2");
    assert!(client.step(Input::DismissModelConfirm, NOW).is_empty());
    assert!(client.model_confirm().is_none());

    let confirmed = one(client.step(pick("alpha-1", "custom:agents-alpha", true), NOW));
    assert_eq!(confirmed.call.params(), *configures[2].0);
    let refresh = one(ok(
        &mut client,
        &confirmed,
        Reply::ProfilesConfigure(typed(&configures[2].1)),
    ));
    ok(&mut client, &refresh, describe("alpha-1"));
    let mut roster = rec.result("profiles.list");
    roster["profiles"][0]["model"] = json!("");
    let listing = one(client.step(Input::Conn(ConnState::Ready), NOW));
    ok(
        &mut client,
        &listing,
        Reply::ProfilesList(serde_json::from_value(roster).unwrap()),
    );
    assert_eq!(default_model(&client), "alpha-1");
}

#[test]
fn a_write_acknowledgment_does_not_override_the_actual_profile_default() {
    let rec = Recording::new(PROFILE_MODEL);
    let mut client = Client::new(SEED);
    list_bots(&mut client, &rec);
    let write = one(client.step(
        Input::PickModel {
            profile: "default".into(),
            model: "alpha-2".into(),
            provider: "custom:agents-alpha".into(),
            confirmed: false,
        },
        NOW,
    ));
    let refresh = one(ok(
        &mut client,
        &write,
        Reply::ProfilesConfigure(typed(&rec.calls("profiles.configure")[0].1)),
    ));
    assert_eq!(default_model(&client), "fake-model");
    let inspector = Recording::new(include_str!("../../../fixtures/inspector.jsonl"));
    ok(
        &mut client,
        &refresh,
        Reply::ProfilesDescribe(typed(&inspector.calls("profiles.describe")[0].1)),
    );
    assert_eq!(default_model(&client), "fake-model");
    assert!(client.take_model_error().unwrap().contains("alpha-2"));
}

#[test]
fn only_the_latest_model_write_reports_a_refusal() {
    let mut client = Client::new(SEED);
    list_bots(&mut client, &Recording::new(PROFILE_MODEL));
    let pick = |model: &str| Input::PickModel {
        profile: "default".into(),
        model: model.into(),
        provider: "custom:agents-alpha".into(),
        confirmed: false,
    };
    let old = one(client.step(pick("alpha-1"), NOW));
    let failed = one(client.step(pick("alpha-2"), NOW));
    closed(&mut client, &old);
    assert!(client.take_model_error().is_none());
    closed(&mut client, &failed);
    assert!(client.take_model_error().is_some());
    assert_eq!(default_model(&client), "fake-model");
}

#[test]
fn look_and_sidebar_state_persist_with_cas_mirror_and_conflict_retry() {
    let rec = Recording::new(PROFILE_LOOK);
    let mut client = Client::new(SEED);
    let mut initial_list = rec.calls("profiles.list")[0].1.clone().expect("profiles");
    initial_list["profiles"][0]["ui_meta"] = json!({
        "hermes-bots": { "screenAutoOpen": true, "custom": true }
    });
    initial_list["profiles"][0]["ui_meta_revisions"] = json!({ "hermes-bot": 0, "hermes-bots": 0 });
    let list_call = one(client.step(Input::Conn(ConnState::Ready), NOW));
    ok(
        &mut client,
        &list_call,
        Reply::ProfilesList(typed(&Ok(initial_list))),
    );

    let cfg_calls = rec.calls("profiles.configure");
    let ok_cfg: ProfilesConfigureReply = typed(&cfg_calls[0].1);
    let conflict_cfg: ProfilesConfigureReply = typed(&cfg_calls[1].1);
    let final_profiles: ProfilesListReply = typed(&rec.calls("profiles.list")[1].1);

    let look_call = one(client.step(
        Input::SetLook {
            profile: "default".to_owned(),
            look: star(),
        },
        NOW,
    ));
    let sent_meta = &look_call.call.params()["ui_meta"];
    assert_eq!(sent_meta["hermes-bot"]["shape"], json!("star"));
    assert_eq!(
        sent_meta["hermes-bot"]["extras"],
        json!(["shades", "wings"])
    );
    assert_eq!(sent_meta["hermes-bots"]["shape"], json!("hexagon"));
    assert_eq!(sent_meta["hermes-bots"]["screenAutoOpen"], json!(true));
    assert!(sent_meta["hermes-bots"].get("extras").is_none());
    ok(&mut client, &look_call, Reply::ProfilesConfigure(ok_cfg));
    assert_eq!(client.bots()[0].look_extras, ["shades", "wings"]);

    let pin_call = one(client.step(
        Input::PinBot {
            profile: "default".to_owned(),
            pin_order: Some(0),
        },
        NOW,
    ));
    assert_eq!(
        pin_call.call.params()["ui_meta_expected_revisions"]["hermes-bot"],
        json!(1)
    );
    let reread = one(ok(
        &mut client,
        &pin_call,
        Reply::ProfilesConfigure(conflict_cfg),
    ));
    assert_eq!(reread.call, Call::ProfilesList);
    let after_reread = ok(&mut client, &reread, Reply::ProfilesList(final_profiles));
    let reapplied = after_reread
        .into_iter()
        .find(|e| e.call.method() == "profiles.configure")
        .expect("reapplied profiles.configure");
    assert_eq!(
        reapplied.call.params()["ui_meta"]["hermes-bot"]["pinned"],
        json!(true)
    );
    assert_eq!(
        reapplied.call.params()["ui_meta"]["hermes-bot"]["pin_order"],
        json!(0)
    );
    assert_eq!(
        reapplied.call.params()["ui_meta_expected_revisions"]["hermes-bot"],
        json!(1)
    );

    client.step(
        Input::MoveBotToSection {
            profile: "default".to_owned(),
            section_id: Some("sec-work".to_owned()),
            section_name: Some("Work".to_owned()),
        },
        NOW,
    );
    client.step(
        Input::HideBot {
            profile: "default".to_owned(),
        },
        NOW,
    );
    client.step(
        Input::RenameBot {
            profile: "default".to_owned(),
            display_name: "Scout".to_owned(),
        },
        NOW,
    );
    let bot = &client.bots()[0];
    assert_eq!(
        (
            bot.look_shape.as_str(),
            bot.look_color.as_str(),
            bot.pinned,
            bot.pin_order,
            bot.section.as_deref(),
            bot.hidden,
            bot.name.as_str(),
        ),
        ("star", "blue", true, Some(0), Some("Work"), true, "Scout")
    );

    client.step(
        Input::ShowBot {
            profile: "default".to_owned(),
        },
        NOW,
    );
    client.step(
        Input::UnpinBot {
            profile: "default".to_owned(),
        },
        NOW,
    );
    let bot = &client.bots()[0];
    assert_eq!(
        (bot.hidden, bot.pinned, bot.pin_order),
        (false, false, None)
    );
}

#[test]
fn every_row_carries_at_unix_from_live_events_and_snapshots() {
    let rec = Recording::new(TOOL);
    let mut client = open_chat(&rec);
    assert_eq!(client.rows()[0].at_unix, Some(NOW));
    feed(&mut client, &rec.events());
    assert!(client.rows().iter().all(|row| row.at_unix == Some(NOW)));

    let mut snap = rec.snapshot(0);
    let tr_rows = rec.result("session.transcript")["rows"].clone();
    snap.display_messages = Some(serde_json::from_value(tr_rows).expect("transcript rows"));
    let session = Session::from_snapshot(&snap);
    assert!(session.rows().iter().all(|row| row.at_unix.is_some()));
}

#[test]
fn steps_and_activity_line_dwell_800ms_and_hide_steps() {
    let rec = Recording::new(PARALLEL_TOOLS);
    let mut client = open_chat(&rec);
    let mut now_ms = NOW * 1000;
    let mut saw_initial_thinking = false;
    let mut held_during_dwell = false;
    let mut switched_after_dwell = false;

    for envelope in rec.events() {
        now_ms += 100;
        let is_tool_start = matches!(envelope.event, Event::ToolStart(_));
        client.step_ms(Input::Event(Box::new(envelope)), now_ms);
        if let Some(line) = client.activity() {
            if line.label == "Thinking" {
                saw_initial_thinking = true;
            }
            if is_tool_start && !held_during_dwell && line.label == "Thinking" {
                held_during_dwell = true;
                now_ms += 800;
                client.step_ms(Input::Tick, now_ms);
                if let Some(after) = client.activity()
                    && after.label == "Running a command"
                {
                    switched_after_dwell = true;
                }
            }
        }
    }
    assert!(saw_initial_thinking && held_during_dwell && switched_after_dwell);
    assert_eq!(client.activity(), None);
    assert!(
        client
            .rows()
            .iter()
            .any(|r| matches!(r.body, RowBody::Tools { .. }))
    );
    assert!(
        client
            .rows_without_steps()
            .iter()
            .all(|r| !matches!(r.body, RowBody::Tools { .. } | RowBody::Reasoning { .. }))
    );
    let turn_id = client
        .rows()
        .iter()
        .find_map(|r| match &r.body {
            RowBody::Assistant { turn_id, .. } => Some(turn_id.clone()),
            _ => None,
        })
        .expect("assistant row has turn id");
    let steps = client.steps(&turn_id);
    assert_eq!(steps.len(), 2);
    assert!(steps.iter().all(|s| matches!(s, Step::Tool(_))));

    let reasoning = Recording::new(REASONING);
    let mut rclient = open_chat(&reasoning);
    feed(&mut rclient, &reasoning.events());
    assert!(
        rclient
            .rows_without_steps()
            .iter()
            .all(|r| !matches!(r.body, RowBody::Reasoning { .. }))
    );
    let rturn = rclient
        .rows()
        .iter()
        .find_map(|r| match &r.body {
            RowBody::Assistant { turn_id, .. } => Some(turn_id.clone()),
            _ => None,
        })
        .expect("reasoning assistant turn");
    assert!(
        rclient
            .steps(&rturn)
            .iter()
            .any(|s| matches!(s, Step::Reasoning { .. }))
    );
}

#[test]
fn clarify_batch_and_masked_secret_and_sudo_server_requests() {
    let batch = Recording::new(CLARIFY_BATCH);
    let (mut client, _sid) = open_side_chat(&batch);
    client.set_clarify_batch(true);
    let submit = one(client.step(Input::Send("configure options".to_owned()), NOW));
    assert_eq!(submit.call.params()["clarify_batch"], json!(true));

    let (srq_id, srq_params) = server_request_from(&batch, "clarify");
    client.step(
        Input::ServerRequest {
            id: srq_id.clone(),
            method: "clarify".to_owned(),
            params: srq_params,
        },
        NOW,
    );
    assert!(client.rows().iter().any(|r| {
        matches!(
            &r.body,
            RowBody::Ask {
                prompt_id,
                question: Question::ClarifyBatch { questions, .. },
                settled: false,
                ..
            } if prompt_id == &srq_id && questions.len() == 2
        )
    }));
    let mut answers = BTreeMap::new();
    answers.insert("q0".to_owned(), Some("Blue".to_owned()));
    answers.insert("q1".to_owned(), Some("Large".to_owned()));
    client.step(
        Input::AnswerBatch {
            prompt_id: srq_id.clone(),
            answers,
        },
        NOW,
    );
    let replies = client.take_server_replies();
    assert_eq!(replies.len(), 1);
    assert_eq!(replies[0].id, srq_id);
    assert_eq!(
        replies[0].outcome.as_ref().expect("batch reply")["outcome"],
        json!("submitted")
    );

    let masked = Recording::new(MASKED_PROMPTS);
    let (mut mclient, _msid) = open_side_chat(&masked);
    for (method, expected_kind, value) in [
        ("sudo", MaskedKind::Sudo, ""),
        ("secret", MaskedKind::Secret, "fixture-secret-value"),
    ] {
        let (id, params) = server_request_from(&masked, method);
        mclient.step(
            Input::ServerRequest {
                id: id.clone(),
                method: method.to_owned(),
                params,
            },
            NOW,
        );
        assert!(mclient.rows().iter().any(|r| {
            matches!(
                &r.body,
                RowBody::Ask {
                    prompt_id,
                    question: Question::Masked { kind, .. },
                    settled: false,
                    ..
                } if prompt_id == &id && *kind == expected_kind
            )
        }));
        mclient.step(
            Input::Answer {
                prompt_id: id.clone(),
                choice: value.to_owned(),
            },
            NOW,
        );
        let out = mclient.take_server_replies();
        assert_eq!(out.len(), 1);
        assert_eq!(
            out[0].outcome.as_ref().expect("masked")["value"],
            json!(value)
        );
    }

    mclient.step(
        Input::ServerRequest {
            id: "srq-unsupported".to_owned(),
            method: "vault.unlock_prompt".to_owned(),
            params: json!({}),
        },
        NOW,
    );
    let unsupported = mclient.take_server_replies();
    assert_eq!(
        unsupported[0].outcome.as_ref().expect_err("rejected").code,
        -32601
    );
}

#[path = "client/routines.rs"]
mod routines;

#[path = "client/inbox.rs"]
mod inbox;

#[test]
fn routines_pause_resume_delete_run_now_and_refresh_on_cron_changed() {
    let rec = Recording::new(ROUTINES);
    let mut client = Client::new(SEED);
    list_bots(&mut client, &rec);
    let crons = rec.calls("cron.manage");
    let inspect = detail(&mut client, "cron.manage");
    ok(&mut client, &inspect, Reply::CronList(typed(&crons[0].1)));

    let list = client.routines().expect("routines loaded");
    assert_eq!(
        (list.len(), list[0].state, list[0].prompt_preview.as_str()),
        (1, RoutineState::Scheduled, "Write daily digest.")
    );
    let job_id = list[0].id.clone();

    let pause = one(client.step(
        Input::PauseRoutine {
            profile: "default".into(),
            job_id: job_id.clone(),
        },
        NOW,
    ));
    assert_eq!(pause.call.params(), *crons[1].0);
    let refresh = one(ok(
        &mut client,
        &pause,
        Reply::CronManage(typed::<CronManageReply>(&crons[1].1)),
    ));
    ok(&mut client, &refresh, Reply::CronList(typed(&crons[2].1)));
    assert_eq!(
        client.routines().expect("paused")[0].state,
        RoutineState::Paused
    );

    let resume = one(client.step(
        Input::ResumeRoutine {
            profile: "default".into(),
            job_id: job_id.clone(),
        },
        NOW,
    ));
    assert_eq!(resume.call.params(), *crons[3].0);
    one(ok(
        &mut client,
        &resume,
        Reply::CronManage(typed::<CronManageReply>(&crons[3].1)),
    ));

    let owner = one(client.step(
        Input::RunRoutine {
            profile: "default".into(),
            job_id: job_id.clone(),
        },
        NOW,
    ));
    assert_eq!(owner.call, Call::RuntimeDescribe);
    let run = one(ok(
        &mut client,
        &owner,
        Reply::RuntimeDescribe(typed(&rec.calls("runtime.describe")[0].1)),
    ));
    assert_eq!(
        (
            run.call.method(),
            run.call.params()["job_id"].clone(),
            run.call.params()["extra_prompt"].clone(),
            run.call.params().get("profile").is_none(),
        ),
        ("cron.submit", json!(job_id), json!(""), true)
    );

    let changed = all_events(&rec)
        .into_iter()
        .find(|e| matches!(e.event, Event::CronChanged))
        .expect("cron.changed recorded");
    let refreshed = one(client.step(Input::Event(Box::new(changed)), NOW));
    assert_eq!(
        (
            refreshed.call.method(),
            refreshed.call.params()["action"].clone()
        ),
        ("cron.manage", json!("list"))
    );

    closed(&mut client, &run);
    let delete = one(client.step(
        Input::DeleteRoutine {
            profile: "default".into(),
            job_id,
        },
        NOW,
    ));
    assert_eq!(delete.call.params(), *crons[4].0);
    let after_del = one(ok(
        &mut client,
        &delete,
        Reply::CronManage(typed::<CronManageReply>(&crons[4].1)),
    ));
    ok(&mut client, &after_del, Reply::CronList(typed(&crons[5].1)));
    assert!(client.routines().expect("empty").is_empty());
}

#[test]
fn usage_tracks_the_latest_report_across_replay_and_model_changes() {
    let mut session = Session::default();
    let events = Recording::new(MODELS).events();
    let mut first_report = None;
    for event in &events {
        session.apply(event);
        if matches!(event.event, Event::SessionUsage(_)) && session.usage().is_some() {
            first_report.get_or_insert(event);
        }
        if let Event::SessionInfo(info) = &event.event
            && info.model.as_deref() == Some("alpha-2")
            && info.execution_generation == Some(3)
        {
            assert!(session.usage().is_none());
        }
    }
    let latest = session.usage().unwrap().clone();
    assert_eq!(latest.model, "alpha-2");
    assert_eq!((latest.input, latest.output, latest.total), (100, 20, 120));
    assert_eq!(latest.context, Some((120, 128000)));
    let mut stale = first_report.unwrap().clone();
    assert_eq!(session.apply(&stale), hermes_core::Applied::Duplicate);
    stale.seq = Some(session.last_seq() + 1);
    session.apply(&stale);
    assert_eq!(session.usage(), Some(&latest));
    assert_eq!(session.generation(), 4);
    assert_eq!(Some(session.last_seq()), stale.seq);
}

#[test]
fn streamed_interim_is_finalized_once_before_the_tool_runs() {
    let recording = Recording::new(include_str!(
        "../../../fixtures/holdout/text_before_tool.jsonl"
    ));
    let mut session = Session::default();
    for event in recording.events() {
        session.apply(&event);
        if matches!(event.event, Event::ToolGenerating(_)) {
            assert_eq!(
                session.activity_line().unwrap().label,
                "Preparing a command"
            );
        }
        if matches!(event.event, Event::MessageInterim(_)) {
            assert_eq!(session.apply(&event), hermes_core::Applied::Duplicate);
            assert!(matches!(
                &session.rows().last().unwrap().body,
                RowBody::Assistant { text, streaming: false, .. } if text == "Let me check that first."
            ));
        }
    }
    let messages: Vec<_> = session
        .rows()
        .iter()
        .filter_map(|row| match &row.body {
            RowBody::Assistant { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(
        messages,
        ["Let me check that first.", "It printed checked."]
    );
    assert_eq!(session.usage().unwrap().total, 230);
}

#[test]
fn inspection_follows_the_selected_chat_and_replayed_child_completion() {
    let rec = Recording::new(SUBAGENT_TODO_REACT);
    let (mut client, sid) = open_side_chat(&rec);
    let events = rec.events();
    feed(&mut client, &events);
    feed(&mut client, &events);
    let mut late = events
        .iter()
        .find(|event| matches!(event.event, Event::Subagent(_)))
        .unwrap()
        .clone();
    late.seq = Some(client.active_session().unwrap().last_seq() + 1);
    feed(&mut client, &[late]);
    let session = client.active_session().unwrap();
    assert_eq!(session.subagents().len(), 1);
    let child = session.subagents().values().next().unwrap();
    assert!(child.contains("Parent received the subagent summary."));
    assert!(child.contains("20261211_012540_74810f"));
    assert_eq!(session.usage().unwrap().total, 570);
    for id in ["unloaded", &sid] {
        client.step(
            Input::SelectChat {
                profile: "default".to_owned(),
                session_id: id.to_owned(),
            },
            NOW,
        );
        let session = client.active_session();
        assert_eq!(session.and_then(Session::usage).is_some(), id == sid);
        assert_eq!(
            session.is_some_and(|s| !s.subagents().is_empty()),
            id == sid
        );
    }
}

#[test]
fn subagents_checklists_and_message_reactions() {
    let rec = Recording::new(SUBAGENT_TODO_REACT);
    let (mut client, _sid) = open_side_chat(&rec);
    feed(&mut client, &rec.events());

    assert!(client.rows().iter().any(|r| {
        matches!(
            &r.body,
            RowBody::Checklist { revision: 1, items }
                if items.len() == 2 && items[0].status == ChecklistStatus::Completed
        )
    }));
    assert!(client.rows().iter().any(|r| {
        matches!(
            &r.body,
            RowBody::Subagent { title, status: SubagentStatus::Completed, .. }
                if title == "Check build status"
        )
    }));
    assert!(client.rows().iter().any(|r| {
        matches!(&r.body, RowBody::User { .. })
            && r.reactions
                .iter()
                .any(|rx| rx.emoji == "👍" && rx.author == "agent")
    }));

    let react_calls = rec.calls("message.react");
    let call = one(client.step(
        Input::React {
            target: ReactionTarget::LatestAssistant,
            emoji: Some("🔥".to_owned()),
        },
        NOW,
    ));
    assert_eq!(call.call.method(), "message.react");
    assert_eq!(call.call.params(), *react_calls[0].0);
    let reply: MessageReactReply = typed(&react_calls[0].1);
    ok(&mut client, &call, Reply::MessageReact(reply));
    assert!(client.rows().iter().any(|r| {
        matches!(&r.body, RowBody::Assistant { .. })
            && r.reactions
                .iter()
                .any(|rx| rx.emoji == "🔥" && rx.author == "user")
    }));
}

fn begin_upload(client: &mut Client, name: &str) {
    let owner = (
        client.selected().unwrap().to_owned(),
        client.selected_chat().unwrap().to_owned(),
    );
    let begin = Input::BeginUpload {
        id: name.to_owned(),
        owner,
        name: name.to_owned(),
    };
    assert!(client.step(begin, NOW).is_empty());
}

fn read_upload(client: &mut Client, name: &str, mime: &str, payload: &str) -> Effect {
    let read = Input::UploadRead {
        id: name.into(),
        attempt: client.reading_attempt(name).unwrap(),
        result: Ok((mime.into(), payload.into())),
    };
    one(client.step(read, NOW))
}

#[test]
fn attachment_read_failure_and_disconnect_keep_the_draft_blocked() {
    let rec = Recording::new(ATTACHMENTS);
    let (mut client, _) = open_side_chat(&rec);
    begin_upload(&mut client, "notes.txt");
    let failure = Input::UploadRead {
        id: "notes.txt".into(),
        attempt: 0,
        result: Err("Read failed".into()),
    };
    assert!(client.step(failure, NOW).is_empty());
    begin_upload(&mut client, "photo.png");
    client.step(Input::Conn(ConnState::Backoff), NOW);
    let chips = client.upload_chips();
    assert_eq!(chips[0].name, "Read failed: notes.txt");
    assert_eq!(chips[1].name, "Disconnected: photo.png");
    let late = Input::UploadRead {
        id: "photo.png".into(),
        attempt: 0,
        result: Ok(("image/png".into(), "YQ==".into())),
    };
    assert!(client.step(late, NOW).is_empty());
    assert!(client.step(Input::Send("hello".into()), NOW).is_empty());
}

#[test]
fn attachment_requires_gateway_confirmation_of_uploaded_bytes() {
    let rec = Recording::new(ATTACHMENTS);
    let (mut client, _) = open_side_chat(&rec);
    let files = rec.calls("file.attach");
    begin_upload(&mut client, "notes.txt");
    let payload = files[0].0["data_url"].as_str().unwrap();
    let call = read_upload(&mut client, "notes.txt", "text/plain", payload);
    let mut reply: FileAttachReply = typed(&files[0].1);
    reply.uploaded = false;
    ok(&mut client, &call, Reply::FileAttach(reply));
    assert!(client.draft_attachments().is_empty());
    assert_eq!(client.upload_chips()[0].name, "Upload failed: notes.txt");
}

#[test]
fn attachment_failure_blocks_submit_until_removed() {
    let rec = Recording::new(ATTACHMENTS);
    let (mut client, sid) = open_side_chat(&rec);
    let submit = interrupting_draft(&client, "read this");
    begin_upload(&mut client, "notes.txt");
    assert!(client.step(submit.clone(), NOW).is_empty());
    assert_eq!(client.take_submission_result(), Some(false));
    let call = read_upload(
        &mut client,
        "notes.txt",
        "text/plain",
        "data:text/plain;base64,YQ==",
    );
    assert!(client.step(submit.clone(), NOW).is_empty());
    closed(&mut client, &call);
    assert!(client.upload_chips()[0].name.contains("failed"));
    assert!(client.step(submit.clone(), NOW).is_empty());
    let remove = Input::DetachAttachment {
        owner: ("default".into(), sid),
        id: "notes.txt".into(),
    };
    client.step(remove, NOW);
    assert_eq!(one(client.step(submit, NOW)).call.method(), "prompt.submit");
    assert_eq!(client.take_submission_result(), Some(true));
}

#[test]
fn a_removed_paste_cannot_be_implicitly_attached_to_a_text_only_submit() {
    let rec = Recording::new(ATTACHMENTS);
    let (mut client, sid) = open_side_chat(&rec);
    begin_upload(&mut client, "dot.png");
    let prepare = read_upload(&mut client, "dot.png", "image/png", "YQ==");
    assert_eq!(prepare.call, Call::RuntimeDescribe);
    let described = Reply::RuntimeDescribe(typed(&rec.calls("runtime.describe")[0].1));
    let upload = one(ok(&mut client, &prepare, described));
    let reply = Reply::ImageAttachBytes(typed(&rec.calls("image.attach_bytes")[0].1));
    ok(&mut client, &upload, reply);
    let id = client.staged_upload_ids().remove(0);
    let remove = Input::DetachAttachment {
        owner: ("default".into(), sid),
        id,
    };
    assert!(client.step(remove, NOW).is_empty());
    let submit = one(client.step(Input::Send("only text".into()), NOW));
    assert!(submit.call.params().get("attachments").is_none());
}

#[test]
fn retry_accepts_only_its_owner_and_current_read_attempt() {
    let rec = Recording::new(ATTACHMENTS);
    let (mut client, sid) = open_side_chat(&rec);
    let id = "notes.txt";
    begin_upload(&mut client, id);
    let failed = Input::UploadRead {
        id: id.into(),
        attempt: 0,
        result: Err("Read failed".into()),
    };
    client.step(failed.clone(), NOW);
    let retry = |session: &str| Input::RetryUpload {
        owner: ("default".into(), session.into()),
        id: id.into(),
        attempt: 0,
    };
    client.step(retry("wrong"), NOW);
    assert_eq!(client.upload_chips()[0].retry, Some(0));
    client.step(retry(&sid), NOW);
    client.step(retry(&sid), NOW);
    client.step(failed, NOW);
    assert_eq!(client.reading_attempt(id), Some(1));
    for (attempt, percent) in [(1, 40), (0, 100), (1, 10)] {
        client.step(
            Input::UploadProgress {
                id: id.into(),
                attempt,
                percent,
            },
            NOW,
        );
    }
    assert_eq!(client.upload_chips()[0].name, "Reading 40%: notes.txt");
    let call = read_upload(&mut client, id, "text/plain", "data:text/plain;base64,YQ==");
    let reply = Reply::FileAttach(typed(&rec.calls("file.attach")[0].1));
    ok(&mut client, &call, reply);
    assert_eq!(client.draft_attachments().len(), 1);
    assert!(client.upload_chips().is_empty());
}

#[test]
fn cancellation_works_on_either_side_of_the_gateway_reply() {
    let rec = Recording::new(ATTACHMENTS);
    for cancel_first in [true, false] {
        let (mut client, sid) = open_side_chat(&rec);
        begin_upload(&mut client, "notes.txt");
        let call = read_upload(
            &mut client,
            "notes.txt",
            "text/plain",
            "data:text/plain;base64,YQ==",
        );
        let remove = |session| Input::DetachAttachment {
            owner: ("default".into(), session),
            id: "notes.txt".into(),
        };
        client.step(remove("another".into()), NOW);
        assert!(client.has_upload("notes.txt"));
        if cancel_first {
            client.step(remove(sid.clone()), NOW);
        }
        let reply = Reply::FileAttach(typed(&rec.calls("file.attach")[0].1));
        ok(&mut client, &call, reply);
        if !cancel_first {
            assert_eq!(client.draft_attachments().len(), 1);
            client.step(remove(sid), NOW);
        }
        assert!(client.upload_chips().is_empty());
        assert!(client.draft_attachments().is_empty());
    }
}

#[test]
fn attachment_read_keeps_original_chat_after_switch() {
    let rec = Recording::new(ATTACHMENTS);
    let (mut client, sid) = open_side_chat(&rec);
    begin_upload(&mut client, "dot.png");
    client.step(Input::Select("default".into()), NOW);
    assert_ne!(client.selected_chat(), Some(sid.as_str()));
    let prepare = read_upload(&mut client, "dot.png", "image/png", "YQ==");
    let described = Reply::RuntimeDescribe(typed(&rec.calls("runtime.describe")[0].1));
    let call = one(ok(&mut client, &prepare, described));
    assert_eq!(call.call.params()["session_id"], sid);
    let reply: ImageAttachReply = typed(&rec.calls("image.attach_bytes")[0].1);
    ok(&mut client, &call, Reply::ImageAttachBytes(reply));
    assert!(client.draft_attachments().is_empty());
    let select = Input::SelectChat {
        profile: "default".into(),
        session_id: sid,
    };
    client.step(select, NOW);
    assert_eq!(client.draft_attachments()[0].name, "dot.png");
}

#[test]
fn attachments_stage_submit_and_appear_on_user_row() {
    let rec = Recording::new(ATTACHMENTS);
    let (mut client, _sid) = open_side_chat(&rec);
    let img_calls = rec.calls("image.attach_bytes");
    let file_calls = rec.calls("file.attach");

    begin_upload(&mut client, "dot.png");
    let image = img_calls[0].0["content_base64"].as_str().unwrap();
    let prepare = read_upload(&mut client, "dot.png", "image/png", image);
    let described = Reply::RuntimeDescribe(typed(&rec.calls("runtime.describe")[0].1));
    let img_call = one(ok(&mut client, &prepare, described));
    assert_eq!(img_call.call.params(), *img_calls[0].0);
    let img_reply: ImageAttachReply = typed(&img_calls[0].1);
    ok(&mut client, &img_call, Reply::ImageAttachBytes(img_reply));

    let stale = interrupting_draft(&client, "only one attachment");
    begin_upload(&mut client, "notes.txt");
    let file = file_calls[0].0["data_url"].as_str().unwrap();
    let file_call = read_upload(&mut client, "notes.txt", "text/plain", file);
    assert_eq!(file_call.call.params(), *file_calls[0].0);
    let file_reply: FileAttachReply = typed(&file_calls[0].1);
    ok(&mut client, &file_call, Reply::FileAttach(file_reply));
    assert_eq!(client.draft_attachments().len(), 2);

    assert!(client.step(stale, NOW).is_empty());
    assert_eq!(client.take_submission_result(), Some(false));
    assert_eq!(client.draft_attachments().len(), 2);
    let draft = interrupting_draft(&client, "check these attachments");
    let submit = one(client.step(draft, NOW));
    assert_eq!(submit.call.method(), "prompt.submit");
    assert_eq!(submit.call.params(), rec.sent("prompt.submit")["params"]);
    assert!(client.draft_attachments().is_empty());

    feed(&mut client, &rec.events());
    let user_attachments = client
        .rows()
        .iter()
        .find_map(|r| match &r.body {
            RowBody::User { attachments, .. } => Some(attachments.clone()),
            _ => None,
        })
        .expect("user row present");
    assert_eq!(user_attachments.len(), 2);
    assert!(
        user_attachments
            .iter()
            .any(|a| a.mime == "image/png" && !a.path.is_empty())
    );
    assert!(
        user_attachments
            .iter()
            .any(|a| a.name == "notes.txt" && a.mime == "text/plain")
    );
}

#[test]
fn server_version_comes_from_recorded_snapshot() {
    let rec = Recording::new(TEXT);
    let mut client = Client::new(1);
    assert_eq!(client.server_version(), None);
    let _ = list_bots(&mut client, &rec);
    let create = one(client.step(Input::Send("fixture prompt".to_owned()), NOW));
    ok(
        &mut client,
        &create,
        Reply::SessionCreate(typed(&Ok(rec.result("session.create")))),
    );
    assert_eq!(client.server_version(), Some("0.0.0"));
}

#[test]
fn routine_state_parses_all_variants_and_fallbacks() {
    let parse_cases = [
        (Some("scheduled"), true, RoutineState::Scheduled),
        (Some("paused"), false, RoutineState::Paused),
        (Some("running"), true, RoutineState::Running),
        (Some("completed"), false, RoutineState::Completed),
        (Some("error"), false, RoutineState::Error),
        (None, true, RoutineState::Scheduled),
        (None, false, RoutineState::Paused),
        (Some("unknown"), true, RoutineState::Scheduled),
    ];
    for (raw, enabled, expected) in parse_cases {
        assert_eq!(RoutineState::parse(raw, enabled), expected);
    }
    let display_cases = [
        (RoutineState::Scheduled, "scheduled", "Active"),
        (RoutineState::Paused, "paused", "Paused"),
        (RoutineState::Running, "running", "Running"),
        (RoutineState::Completed, "completed", "Completed"),
        (RoutineState::Error, "error", "Error"),
    ];
    for (state, wire, label) in display_cases {
        assert_eq!((state.as_str(), state.label()), (wire, label));
    }
}

#[test]
fn global_reclaim_only_resumes_the_matching_chat_once() {
    let event = all_events(&Recording::new(GLOBAL_CHANGES))
        .into_iter()
        .find(|e| matches!(e.event, Event::SessionReclaimed(_)))
        .unwrap();
    let reclaim = || Input::Event(Box::new(event.clone()));
    let text = Recording::new(TEXT);
    assert!(open_chat(&text).step(reclaim(), NOW).is_empty());

    let stored_id = "20261212_032540_cb7a36";
    let recording = Recording::new(&TEXT.replace(&text.snapshot(0).session_id, stored_id));
    let mut client = open_chat(&recording);
    feed(&mut client, &recording.events());
    let before = client.rows();
    let resume = one(client.step(reclaim(), NOW));
    assert_eq!(resume.call.method(), "session.resume");
    assert_eq!(resume.call.params()["session_id"], stored_id);
    assert!(client.step(reclaim(), NOW).is_empty());
    let last = client.active_session().unwrap().last_seq();
    ok(
        &mut client,
        &resume,
        Reply::SessionResume(recording.snapshot(last)),
    );
    assert_eq!(client.selected_chat(), Some(stored_id));
    assert_eq!(client.rows(), before);
    assert_eq!(
        one(client.step(Input::Send("next".into()), NOW))
            .call
            .method(),
        "prompt.submit"
    );
}

#[test]
fn mcp_servers_and_commands_catalog_load_from_recorded_fixture() {
    let rec = Recording::new(DETAILS_RPC);
    let mut client = Client::new(SEED);
    list_bots(&mut client, &rec);

    let mcp_call = detail(&mut client, "mcp.servers.status");
    assert_eq!(mcp_call.call.method(), "mcp.servers.status");
    let mcp_pairs = rec.calls("mcp.servers.status");
    assert_eq!(mcp_call.call.params(), *mcp_pairs[0].0);
    ok(
        &mut client,
        &mcp_call,
        Reply::McpServersStatus(typed::<McpServersStatusReply>(&mcp_pairs[0].1)),
    );
    let servers = client.mcp_servers().expect("mcp servers loaded");
    assert_eq!(servers.len(), 2);
    assert_eq!(servers[0].name, "docs");
    assert_eq!(servers[0].status, McpStatus::Failed);
    assert_eq!(servers[1].name, "archived");
    assert_eq!(servers[1].status, McpStatus::Disabled);

    let cmd_call = one(client.step(Input::ListCommands, NOW));
    assert_eq!(cmd_call.call.method(), "commands.catalog");
    let cmd_pairs = rec.calls("commands.catalog");
    ok(
        &mut client,
        &cmd_call,
        Reply::CommandsCatalog(typed::<CommandsCatalogReply>(&cmd_pairs[0].1)),
    );
    let commands = client.commands();
    assert!(commands.iter().any(|c| c.name == "/help"));
    assert!(
        commands
            .iter()
            .any(|c| c.name == "/arxiv" && c.category == "Skills")
    );
}

#[test]
fn approval_records_choice_batch_skip_cancels_and_masked_never_leaks_to_rows_or_cache() {
    let approval = Recording::new(APPROVAL);
    let mut client = open_chat(&approval);
    let _ = client.step(Input::Send("run risky cleanup".to_owned()), NOW);
    let request = approval
        .events()
        .into_iter()
        .take_while(|env| !matches!(env.event, Event::ApprovalSettled(_)))
        .collect::<Vec<_>>();
    feed(&mut client, &request);
    let prompt_id = client
        .rows()
        .iter()
        .find_map(|row| match &row.body {
            RowBody::Ask { prompt_id, .. } => Some(prompt_id.clone()),
            _ => None,
        })
        .expect("approval row present");
    let reply = one(client.step(
        Input::Answer {
            prompt_id: prompt_id.clone(),
            choice: "session".to_owned(),
        },
        NOW,
    ));
    assert_eq!(reply.call.method(), "approval.respond");
    ok(
        &mut client,
        &reply,
        Reply::ApprovalRespond(
            serde_json::from_value(approval.result("approval.respond")).unwrap(),
        ),
    );
    feed(&mut client, &approval.events());
    assert_eq!(settled_answer(&client).as_deref(), Some("session"));

    let batch = Recording::new(CLARIFY_BATCH);
    let (mut bclient, _) = open_side_chat(&batch);
    let (srq_id, srq_params) = server_request_from(&batch, "clarify");
    bclient.step(
        Input::ServerRequest {
            id: srq_id.clone(),
            method: "clarify".to_owned(),
            params: srq_params,
        },
        NOW,
    );
    bclient.step(
        Input::AnswerBatch {
            prompt_id: srq_id.clone(),
            answers: BTreeMap::new(),
        },
        NOW,
    );
    let replies = bclient.take_server_replies();
    assert_eq!(replies.len(), 1);
    assert_eq!(
        replies[0].outcome.as_ref().expect("cancel reply")["outcome"],
        json!("cancelled")
    );

    let masked = Recording::new(MASKED_PROMPTS);
    let (mut mclient, _) = open_side_chat(&masked);
    let (secret_id, secret_params) = server_request_from(&masked, "secret");
    mclient.step(
        Input::ServerRequest {
            id: secret_id.clone(),
            method: "secret".to_owned(),
            params: secret_params,
        },
        NOW,
    );
    let secret_value = "never-persist-secret-xyz-999";
    mclient.step(
        Input::Answer {
            prompt_id: secret_id,
            choice: secret_value.to_owned(),
        },
        NOW,
    );
    let secret_replies = mclient.take_server_replies();
    assert_eq!(secret_replies.len(), 1);
    assert_eq!(
        secret_replies[0].outcome.as_ref().expect("secret reply")["value"],
        json!(secret_value)
    );
    let rows_debug = format!("{:?}", mclient.rows());
    assert!(
        !rows_debug.contains(secret_value),
        "masked value leaked into row Debug output"
    );
    let rows_json = serde_json::to_string(&mclient.rows()).expect("rows serialize");
    assert!(
        !rows_json.contains(secret_value),
        "masked value leaked into serialized rows"
    );
    if let Some(saved) = mclient.saved_chat("default") {
        let saved_json = serde_json::to_string(&saved).expect("saved rows serialize");
        assert!(
            !saved_json.contains(secret_value),
            "masked value leaked into saved_chat"
        );
    }
}

#[test]
fn cron_sessions_carry_source_and_are_excluded_from_chats() {
    let rec = Recording::new(CHATS);
    let (mut client, side_sid) = open_side_chat(&rec);
    let lists = rec.calls("session.list");
    let live_after_restart: SessionListReply = typed(&lists[2].1);
    let stored_after_restart: SessionListReply = typed(&lists[3].1);

    let list_calls = client.step(Input::ListChats("default".to_owned()), NOW);
    assert_eq!(list_calls.len(), 2);
    ok(
        &mut client,
        &list_calls[0],
        Reply::SessionList(live_after_restart),
    );
    ok(
        &mut client,
        &list_calls[1],
        Reply::SessionList(stored_after_restart),
    );

    let all = client.chats("default");
    let bot_chat = all.iter().find(|c| c.is_bot_chat).expect("bot chat");
    let side_chat = all.iter().find(|c| c.id == side_sid).expect("side chat");
    let cron_run = all
        .iter()
        .find(|c| c.source == "cron")
        .expect("recorded cron run");

    assert!(bot_chat.is_chat());
    assert!(side_chat.is_chat());
    assert!(!cron_run.is_chat());
    let chats_only: Vec<_> = all.iter().filter(|c| c.is_chat()).collect();
    assert_eq!(chats_only.len(), 2);

    let refresh = one(client.step(Input::RefreshProfiles, NOW));
    assert_eq!(refresh.call.method(), "profiles.list");

    client.step(
        Input::MarkBotUnread {
            profile: "default".to_owned(),
            unread: true,
        },
        NOW,
    );
    assert_eq!(client.bots()[0].attention, Attention::Unread);
    client.step(
        Input::MarkBotUnread {
            profile: "default".to_owned(),
            unread: false,
        },
        NOW,
    );
    assert_eq!(client.bots()[0].attention, Attention::None);

    let open_unlisted = one(client.step(
        Input::SelectChat {
            profile: "default".to_owned(),
            session_id: "search-hit-sid".to_owned(),
        },
        NOW,
    ));
    assert_eq!(open_unlisted.call.method(), "session.resume");
    assert_eq!(
        open_unlisted.call.params()["session_id"],
        json!("search-hit-sid")
    );
    assert_eq!(client.selected_chat(), Some("search-hit-sid"));
}

fn bot_chat_with_history() -> (String, Box<SessionSnapshot>) {
    let reconnect = Recording::new(RECONNECT);
    let snapshot: SessionSnapshot =
        serde_json::from_value(reconnect.result("session.resume")).expect("snapshot decodes");
    (snapshot.session_id.clone(), Box::new(snapshot))
}

fn profiles_with_bot_chat(sid: &str) -> Reply {
    Reply::ProfilesList(
        serde_json::from_value(json!({
            "profiles": [{
                "name": "default",
                "is_default": true,
                "model": "fake-model",
                "canonical_session": {"id": sid, "title": "Bot Chat", "message_count": 2},
            }]
        }))
        .expect("profiles decode"),
    )
}

fn chat_list(sid: &str, scope: &str) -> Reply {
    Reply::SessionList(
        serde_json::from_value(json!({
            "sessions": [{"session_id": sid, "id": sid, "title": "Bot Chat", "message_count": 2}],
            "scope": scope,
            "next_cursor": null,
        }))
        .expect("session list decodes"),
    )
}

fn resumes(effects: &[Effect], sid: &str) -> usize {
    effects
        .iter()
        .filter(|effect| {
            matches!(&effect.call, Call::SessionResume(params) if params.session_id == sid)
        })
        .count()
}

fn first_attach_fails(client: &mut Client, sid: &str) {
    let listing = one(client.step(Input::Conn(ConnState::Ready), NOW));
    let resume = one(ok(client, &listing, profiles_with_bot_chat(sid)));
    assert_eq!(resumes(std::slice::from_ref(&resume), sid), 1);
    assert!(closed(client, &resume).is_empty());
    assert!(client.rows().is_empty());
}

#[test]
fn a_failed_first_attach_retries_once_on_the_next_chat_list_and_shows_the_history() {
    let (sid, snapshot) = bot_chat_with_history();
    let mut client = Client::new(SEED);
    first_attach_fails(&mut client, &sid);

    let lists = client.step(Input::ListChats("default".to_owned()), NOW);
    assert_eq!(lists.len(), 2);
    let retry = one(ok(&mut client, &lists[0], chat_list(&sid, "live")));
    assert_eq!(resumes(std::slice::from_ref(&retry), &sid), 1);
    assert!(ok(&mut client, &lists[1], chat_list(&sid, "stored")).is_empty());

    ok(&mut client, &retry, Reply::SessionResume(snapshot));
    let rows = client.rows();
    assert!(
        matches!(bodies(&rows)[..], [RowBody::User { text, .. }] if text == "stream across reconnect"),
        "{rows:?}"
    );
}

#[test]
fn a_second_attach_failure_stops_retrying_and_shows_an_error_until_selected() {
    let (sid, _) = bot_chat_with_history();
    let mut client = Client::new(SEED);
    first_attach_fails(&mut client, &sid);

    let listing = one(client.step(Input::RefreshProfiles, NOW));
    let retry = one(ok(&mut client, &listing, profiles_with_bot_chat(&sid)));
    assert_eq!(resumes(std::slice::from_ref(&retry), &sid), 1);
    assert!(closed(&mut client, &retry).is_empty());

    let listing = one(client.step(Input::RefreshProfiles, NOW));
    assert!(ok(&mut client, &listing, profiles_with_bot_chat(&sid)).is_empty());
    let lists = client.step(Input::ListChats("default".to_owned()), NOW);
    assert!(ok(&mut client, &lists[0], chat_list(&sid, "live")).is_empty());
    assert!(ok(&mut client, &lists[1], chat_list(&sid, "stored")).is_empty());
    assert!(
        matches!(bodies(&client.rows())[..], [RowBody::Failed { text }] if text.contains("did not load")),
        "{:?}",
        client.rows()
    );

    let select = client.step(Input::Select("default".to_owned()), NOW);
    assert_eq!(resumes(&select, &sid), 1);
}

#[test]
fn selecting_a_bot_after_its_chat_failed_twice_attaches_it_again() {
    let (sid, _) = bot_chat_with_history();
    let mut client = Client::new(SEED);
    first_attach_fails(&mut client, &sid);
    let lists = client.step(Input::ListChats("default".to_owned()), NOW);
    let retry = one(ok(&mut client, &lists[0], chat_list(&sid, "live")));
    assert!(ok(&mut client, &lists[1], chat_list(&sid, "stored")).is_empty());
    assert!(closed(&mut client, &retry).is_empty());
    assert!(matches!(
        bodies(&client.rows())[..],
        [RowBody::Failed { .. }]
    ));

    let select = client.step(Input::Select("default".to_owned()), NOW);
    assert_eq!(resumes(&select, &sid), 1);
}

fn default_bot_pinned_with(stored: Json) -> bool {
    let mut client = Client::new(SEED);
    let listing = one(client.step(Input::Conn(ConnState::Ready), NOW));
    let reply = serde_json::from_value(json!({
        "profiles": [{
            "name": "default",
            "is_default": true,
            "model": "fake-model",
            "ui_meta": {"hermes-bot": stored},
        }]
    }))
    .expect("profiles decode");
    ok(&mut client, &listing, Reply::ProfilesList(reply));
    client.bots()[0].pinned
}

#[test]
fn the_default_bot_is_pinned_unless_a_stored_pin_says_otherwise() {
    assert!(default_bot_pinned_with(json!({})));
    assert!(!default_bot_pinned_with(json!({"pinned": false})));
    assert!(default_bot_pinned_with(json!({"pinned": true})));

    let mut client = Client::new(SEED);
    let listing = one(client.step(Input::Conn(ConnState::Ready), NOW));
    ok(&mut client, &listing, profiles_with_bot_chat("sid-main"));
    client.step(
        Input::UnpinBot {
            profile: "default".to_owned(),
        },
        NOW,
    );
    assert!(!client.bots()[0].pinned);
    let mut restored = Client::new(SEED);
    restored.restore(client.saved_roster());
    assert!(
        !restored.bots()[0].pinned,
        "an unpinned default stays a row from the cache"
    );
    client.step(
        Input::PinBot {
            profile: "default".to_owned(),
            pin_order: None,
        },
        NOW,
    );
    assert!(client.bots()[0].pinned);
}

fn configures(effects: &[Effect]) -> Vec<&Effect> {
    effects
        .iter()
        .filter(|effect| effect.call.method() == "profiles.configure")
        .collect()
}

#[test]
fn a_pin_made_while_not_online_is_sent_once_online_and_survives_the_listing() {
    let mut warm = Client::new(SEED);
    let listing = one(warm.step(Input::Conn(ConnState::Ready), NOW));
    ok(&mut warm, &listing, profiles_with_bot_chat("sid-main"));
    let mut client = Client::new(SEED);
    client.restore(warm.saved_roster());
    client.step(Input::Conn(ConnState::Connecting), NOW);
    let offline = client.step(
        Input::UnpinBot {
            profile: "default".to_owned(),
        },
        NOW,
    );
    assert!(configures(&offline).is_empty(), "nothing is sent offline");
    assert!(!client.bots()[0].pinned);

    let listing = one(client.step(Input::Conn(ConnState::Ready), NOW));
    let after = ok(&mut client, &listing, profiles_with_bot_chat("sid-main"));
    assert!(
        !client.bots()[0].pinned,
        "the server listing does not undo the pending unpin"
    );
    let sent = configures(&after);
    assert_eq!(sent.len(), 1, "the held unpin is sent once online");
    assert_eq!(
        sent[0].call.params()["ui_meta"]["hermes-bot"]["pinned"],
        json!(false)
    );

    client.step(Input::Conn(ConnState::Backoff), NOW);
    let listing = one(client.step(Input::Conn(ConnState::Ready), NOW));
    let resent = ok(&mut client, &listing, profiles_with_bot_chat("sid-main"));
    let resent = configures(&resent);
    assert_eq!(
        resent.len(),
        1,
        "a write lost with the connection is sent again"
    );

    let applied = serde_json::from_value(json!({"ok": true, "applied": {"ui_meta": true}}))
        .expect("configure decode");
    ok(&mut client, resent[0], Reply::ProfilesConfigure(applied));
    let listing = one(client.step(Input::Conn(ConnState::Ready), NOW));
    let settled = ok(&mut client, &listing, profiles_with_bot_chat("sid-main"));
    assert!(
        configures(&settled).is_empty(),
        "an applied write is not sent again"
    );
    assert!(
        client.bots()[0].pinned,
        "once applied, the server listing is the truth again"
    );
}
