use std::collections::BTreeMap;

use serde_json::Value;

use crate::call::{
    Call, CallKind, ClientCapabilitiesParams, ClientHelloParams, Reply, decode_reply, encode,
    encode_server_error, encode_server_result,
};
use crate::event::{Envelope, Event};
use crate::frame::{Inbound, RpcError, decode};

const HEARTBEAT_INTERVAL_MS: u64 = 15_000;
const SILENCE_DEADLINE_MS: u64 = 45_000;
const BACKOFF_BASE_MS: u64 = 300;
const BACKOFF_CAP_MS: u64 = 15_000;
const RPC_ERR_CLOSED: i64 = -32000;
const RPC_ERR_METHOD_NOT_FOUND: i64 = -32601;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CallId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnState {
    Connecting,
    Handshaking,
    Ready,
    Backoff,
    Refused,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Input {
    Opened,
    Text(String),
    Closed,
    Refused,
    Tick,
    Reconnect,
    Send {
        call: Call,
    },
    ReplyServerRequest {
        id: String,
        outcome: Result<Value, RpcError>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Output {
    Open,
    Send(String),
    Close,
    RetryAfter {
        millis: u64,
    },
    State(ConnState),
    Capabilities(crate::call::ClientCapabilitiesReply),
    Event(Box<Envelope>),
    Reply {
        call_id: CallId,
        reply: Result<Reply, RpcError>,
    },
    ServerRequest {
        id: String,
        method: String,
        params: Value,
    },
}

enum InternalCall {
    HandshakeHello,
    HandshakeCapabilities,
    Ping,
}

pub struct Connection {
    state: ConnState,
    next_id: u64,
    pending_calls: BTreeMap<String, (CallId, CallKind)>,
    pending_internal: BTreeMap<String, InternalCall>,
    handshake_sent: bool,
    heartbeat_enabled: bool,
    last_inbound_millis: u64,
    last_ping_millis: u64,
    backoff_attempt: u32,
    retry_at_millis: Option<u64>,
}

impl Default for Connection {
    fn default() -> Self {
        Self::new()
    }
}

impl Connection {
    pub fn new() -> Self {
        Self {
            state: ConnState::Connecting,
            next_id: 1,
            pending_calls: BTreeMap::new(),
            pending_internal: BTreeMap::new(),
            handshake_sent: false,
            heartbeat_enabled: false,
            last_inbound_millis: 0,
            last_ping_millis: 0,
            backoff_attempt: 0,
            retry_at_millis: None,
        }
    }

    pub fn state(&self) -> ConnState {
        self.state
    }

    pub fn next_call_id(&self) -> CallId {
        CallId(self.next_id)
    }

    pub fn step(&mut self, input: Input, now_millis: u64, random: f64) -> Vec<Output> {
        match input {
            Input::Opened => self.on_opened(now_millis),
            Input::Text(text) => self.on_text(&text, now_millis, random),
            Input::Closed => self.on_closed(now_millis, random),
            Input::Refused => self.wait_to_retry(ConnState::Refused, now_millis, random),
            Input::Tick => self.on_tick(now_millis, random),
            Input::Reconnect => self.on_reconnect(),
            Input::Send { call } => self.on_send(call),
            Input::ReplyServerRequest { id, outcome } => self.on_reply_server_request(&id, outcome),
        }
    }

    fn alloc_wire_id(&mut self) -> (CallId, String) {
        let id = CallId(self.next_id);
        self.next_id += 1;
        (id, format!("c{}", id.0))
    }

    fn on_opened(&mut self, now_millis: u64) -> Vec<Output> {
        self.state = ConnState::Handshaking;
        self.handshake_sent = false;
        self.heartbeat_enabled = false;
        self.pending_internal.clear();
        self.last_inbound_millis = now_millis;
        self.last_ping_millis = now_millis;
        self.retry_at_millis = None;
        vec![Output::State(ConnState::Handshaking)]
    }

    fn on_text(&mut self, text: &str, now_millis: u64, random: f64) -> Vec<Output> {
        self.last_inbound_millis = now_millis;
        let Ok(inbound) = decode(text) else {
            return Vec::new();
        };
        match inbound {
            Inbound::Event(env) => self.on_event(env),
            Inbound::Reply { id, outcome } => self.on_reply(&id, outcome, random),
            Inbound::ServerRequest { id, method, params } => {
                vec![Output::ServerRequest { id, method, params }]
            }
        }
    }

    fn on_event(&mut self, env: Box<Envelope>) -> Vec<Output> {
        let mut out = Vec::new();
        let ready = match &env.event {
            Event::GatewayReady(r)
                if self.state == ConnState::Handshaking && !self.handshake_sent =>
            {
                Some((r.heartbeat, r.resumed_handshake))
            }
            _ => None,
        };
        out.push(Output::Event(env));
        if let Some((heartbeat, resumed_handshake)) = ready {
            self.heartbeat_enabled = heartbeat;
            self.handshake_sent = true;
            let (_, wire_id) = self.alloc_wire_id();
            let (call, tag) = if resumed_handshake {
                (
                    Call::ClientHello(ClientHelloParams::minimal()),
                    InternalCall::HandshakeHello,
                )
            } else {
                (
                    Call::ClientCapabilities(ClientCapabilitiesParams {
                        server_requests: true,
                    }),
                    InternalCall::HandshakeCapabilities,
                )
            };
            self.pending_internal.insert(wire_id.clone(), tag);
            out.push(Output::Send(encode(&wire_id, &call)));
        }
        out
    }

    fn on_reply(&mut self, id: &str, outcome: Result<Value, RpcError>, random: f64) -> Vec<Output> {
        if let Some(internal) = self.pending_internal.remove(id) {
            return self.on_internal_reply(internal, outcome, random);
        }
        let Some((call_id, kind)) = self.pending_calls.remove(id) else {
            return Vec::new();
        };
        let reply = outcome.and_then(|val| decode_reply(kind, val));
        vec![Output::Reply { call_id, reply }]
    }

    fn on_internal_reply(
        &mut self,
        internal: InternalCall,
        outcome: Result<Value, RpcError>,
        random: f64,
    ) -> Vec<Output> {
        let kind = match internal {
            InternalCall::Ping => return Vec::new(),
            InternalCall::HandshakeHello => {
                if let Err(err) = &outcome
                    && err.code == RPC_ERR_METHOD_NOT_FOUND
                {
                    let (_, wire_id) = self.alloc_wire_id();
                    let call = Call::ClientCapabilities(ClientCapabilitiesParams {
                        server_requests: true,
                    });
                    self.pending_internal
                        .insert(wire_id.clone(), InternalCall::HandshakeCapabilities);
                    return vec![Output::Send(encode(&wire_id, &call))];
                }
                CallKind::ClientHello
            }
            InternalCall::HandshakeCapabilities => CallKind::ClientCapabilities,
        };
        let capabilities = match outcome.and_then(|value| decode_reply(kind, value)) {
            Ok(Reply::ClientHello(reply)) => reply.capabilities_result,
            Ok(Reply::ClientCapabilities(reply)) => reply,
            _ => {
                let mut out = vec![Output::Close];
                out.extend(self.wait_to_retry(
                    ConnState::Refused,
                    self.last_inbound_millis,
                    random,
                ));
                return out;
            }
        };
        self.state = ConnState::Ready;
        self.backoff_attempt = 0;
        vec![
            Output::Capabilities(capabilities),
            Output::State(ConnState::Ready),
        ]
    }

    fn on_send(&mut self, call: Call) -> Vec<Output> {
        let (call_id, wire_id) = self.alloc_wire_id();
        if self.state != ConnState::Ready {
            return vec![Output::Reply {
                call_id,
                reply: Err(closed_error("connection is not ready")),
            }];
        }
        let frame = encode(&wire_id, &call);
        self.pending_calls.insert(wire_id, (call_id, call.kind()));
        vec![Output::Send(frame)]
    }

    fn on_reply_server_request(&self, id: &str, outcome: Result<Value, RpcError>) -> Vec<Output> {
        if self.state != ConnState::Ready && self.state != ConnState::Handshaking {
            return Vec::new();
        }
        let frame = match outcome {
            Ok(val) => encode_server_result(id, val),
            Err(err) => encode_server_error(id, err.code, &err.message),
        };
        vec![Output::Send(frame)]
    }

    fn on_tick(&mut self, now_millis: u64, random: f64) -> Vec<Output> {
        match self.state {
            ConnState::Backoff | ConnState::Refused => self.tick_backoff(now_millis),
            ConnState::Connecting => Vec::new(),
            ConnState::Handshaking | ConnState::Ready => self.tick_live(now_millis, random),
        }
    }

    fn tick_backoff(&mut self, now_millis: u64) -> Vec<Output> {
        if self.retry_at_millis.is_some_and(|at| now_millis >= at) {
            self.retry_at_millis = None;
            self.state = ConnState::Connecting;
            return vec![Output::State(ConnState::Connecting), Output::Open];
        }
        Vec::new()
    }

    fn tick_live(&mut self, now_millis: u64, random: f64) -> Vec<Output> {
        if now_millis.saturating_sub(self.last_inbound_millis) >= SILENCE_DEADLINE_MS {
            let mut out = vec![Output::Close];
            out.extend(self.wait_to_retry(ConnState::Backoff, now_millis, random));
            return out;
        }
        if self.state == ConnState::Ready
            && self.heartbeat_enabled
            && now_millis.saturating_sub(self.last_ping_millis) >= HEARTBEAT_INTERVAL_MS
        {
            self.last_ping_millis = now_millis;
            let (_, wire_id) = self.alloc_wire_id();
            self.pending_internal
                .insert(wire_id.clone(), InternalCall::Ping);
            return vec![Output::Send(encode(&wire_id, &Call::GatewayPing))];
        }
        Vec::new()
    }

    fn on_closed(&mut self, now_millis: u64, random: f64) -> Vec<Output> {
        if matches!(self.state, ConnState::Backoff | ConnState::Refused) {
            return Vec::new();
        }
        self.wait_to_retry(ConnState::Backoff, now_millis, random)
    }

    fn on_reconnect(&mut self) -> Vec<Output> {
        if self.state == ConnState::Connecting {
            return Vec::new();
        }
        let mut out = Vec::new();
        if matches!(self.state, ConnState::Handshaking | ConnState::Ready) {
            out.push(Output::Close);
        }
        self.pending_internal.clear();
        self.handshake_sent = false;
        self.heartbeat_enabled = false;
        self.fail_pending_calls(&mut out);
        self.backoff_attempt = 0;
        self.retry_at_millis = None;
        self.state = ConnState::Connecting;
        out.push(Output::State(ConnState::Connecting));
        out.push(Output::Open);
        out
    }

    fn fail_pending_calls(&mut self, out: &mut Vec<Output>) {
        let mut pending: Vec<CallId> = std::mem::take(&mut self.pending_calls)
            .into_values()
            .map(|(call_id, _)| call_id)
            .collect();
        pending.sort();
        for call_id in pending {
            out.push(Output::Reply {
                call_id,
                reply: Err(closed_error("connection closed")),
            });
        }
    }

    fn wait_to_retry(&mut self, waiting: ConnState, now_millis: u64, random: f64) -> Vec<Output> {
        let mut out = Vec::new();
        self.pending_internal.clear();
        self.handshake_sent = false;
        self.heartbeat_enabled = false;
        self.fail_pending_calls(&mut out);
        let millis = backoff_millis(self.backoff_attempt, random);
        self.backoff_attempt = self.backoff_attempt.saturating_add(1);
        self.retry_at_millis = Some(now_millis.saturating_add(millis));
        self.state = waiting;
        out.push(Output::State(waiting));
        out.push(Output::RetryAfter { millis });
        out
    }
}

pub fn backoff_millis(attempt: u32, random: f64) -> u64 {
    let shift = attempt.min(16);
    let cap = BACKOFF_CAP_MS.min(BACKOFF_BASE_MS.saturating_mul(1u64 << shift));
    let factor = random.clamp(0.0, 1.0);
    ((cap as f64) * factor).round() as u64
}

fn closed_error(message: &str) -> RpcError {
    RpcError {
        code: RPC_ERR_CLOSED,
        message: message.to_owned(),
        data: None,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde::Deserialize;
    use serde_json::{Value, json};

    use super::*;
    use crate::call::{
        ApprovalRespondParams, ClarifyRespondParams, CommandsCatalogParams, CronAction,
        CronListParams, CronManageParams, CronSubmitParams, FileAttachParams,
        ImageAttachBytesParams, McpServersStatusParams, MessageReactParams, ModelOptionsParams,
        ProfilesConfigureParams, ProfilesCreateParams, SessionCreateChatParams,
        SessionCreateParams, SessionEventsSinceParams, SessionInterruptParams, SessionListParams,
        SessionMutateParams, SessionResumeParams, SessionScope, SessionTranscriptParams,
    };

    const FIXTURES: [(&str, &str); 24] = [
        (
            "inspector",
            include_str!("../../../fixtures/inspector.jsonl"),
        ),
        ("inbox", include_str!("../../../fixtures/inbox.jsonl")),
        ("text", include_str!("../../../fixtures/text.jsonl")),
        (
            "reasoning",
            include_str!("../../../fixtures/reasoning.jsonl"),
        ),
        ("tool", include_str!("../../../fixtures/tool.jsonl")),
        ("approval", include_str!("../../../fixtures/approval.jsonl")),
        ("clarify", include_str!("../../../fixtures/clarify.jsonl")),
        ("queue", include_str!("../../../fixtures/queue.jsonl")),
        (
            "interrupt",
            include_str!("../../../fixtures/interrupt.jsonl"),
        ),
        (
            "reconnect",
            include_str!("../../../fixtures/reconnect.jsonl"),
        ),
        (
            "parallel_tools",
            include_str!("../../../fixtures/parallel_tools.jsonl"),
        ),
        ("error", include_str!("../../../fixtures/error.jsonl")),
        ("admin", include_str!("../../../fixtures/admin.jsonl")),
        ("chats", include_str!("../../../fixtures/chats.jsonl")),
        (
            "chat_copy",
            include_str!("../../../fixtures/chat_copy.jsonl"),
        ),
        ("models", include_str!("../../../fixtures/models.jsonl")),
        (
            "profile_look",
            include_str!("../../../fixtures/profile_look.jsonl"),
        ),
        (
            "profile_model",
            include_str!("../../../fixtures/profile_model.jsonl"),
        ),
        (
            "clarify_batch",
            include_str!("../../../fixtures/clarify_batch.jsonl"),
        ),
        (
            "masked_prompts",
            include_str!("../../../fixtures/masked_prompts.jsonl"),
        ),
        ("routines", include_str!("../../../fixtures/routines.jsonl")),
        (
            "subagent_todo_react",
            include_str!("../../../fixtures/subagent_todo_react.jsonl"),
        ),
        (
            "attachments",
            include_str!("../../../fixtures/attachments.jsonl"),
        ),
        (
            "details_rpc",
            include_str!("../../../fixtures/details_rpc.jsonl"),
        ),
    ];

    const ALLOWED_UNKNOWN_EVENTS: [&str; 3] =
        ["session.usage", "platforms.changed", "projects.changed"];

    #[derive(Deserialize)]
    struct RecordedRow {
        dir: String,
        frame: Value,
    }

    #[test]
    fn routine_receipts_round_trip_through_status_and_cancellation() {
        let rows = parse_fixture(include_str!("../../../fixtures/routine_tracking.jsonl"));
        let mut terminal = false;
        let mut stopped = false;
        let mut receipt = None;
        for row in rows {
            let frame = row.frame;
            if let Some(id) = frame["result"]["admission_id"].as_str() {
                receipt = Some(crate::CronSubmitReply {
                    session_id: req_str(&frame["result"]["session_id"]),
                    admission_id: id.to_owned(),
                });
            } else if frame["method"] == "cron.status" || frame["method"] == "cron.cancel" {
                let target = receipt.clone().expect("submit receipt");
                let call = if frame["method"] == "cron.status" {
                    Call::CronStatus(target)
                } else {
                    Call::CronCancel(target)
                };
                assert_eq!(call.params(), frame["params"]);
                assert_eq!(call.method(), frame["method"]);
            } else if frame["result"]["status"].is_string() {
                let kind = Call::CronStatus(receipt.clone().unwrap()).kind();
                let reply = crate::call::decode_reply(kind, frame["result"].clone()).unwrap();
                terminal |= matches!(reply, crate::Reply::CronStatus(r) if r.status == "terminal" && r.result.is_some());
            } else if frame["result"]["ok"].is_boolean() {
                let kind = Call::CronCancel(receipt.clone().unwrap()).kind();
                let reply = crate::call::decode_reply(kind, frame["result"].clone()).unwrap();
                stopped |= matches!(reply, crate::Reply::CronCancel { ok: true });
            }
        }
        assert!(terminal && stopped);
    }

    fn parse_fixture(body: &str) -> Vec<RecordedRow> {
        body.lines()
            .filter(|line| !line.trim().is_empty())
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    fn call_from_recorded(frame: &Value) -> Call {
        let method = frame["method"].as_str().unwrap();
        let params = &frame["params"];
        let parent = || crate::SessionRead {
            profile: req_str(&params["profile"]),
            session_id: req_str(&params["session_id"]),
        };
        match method {
            "session.info" => Call::SessionInfo(parent()),
            "session.stats" => Call::SessionStats(parent()),
            "session.context_breakdown" => Call::ContextBreakdown(parent()),
            "subagent.list" => Call::SubagentList(parent()),
            "subagent.tail" => Call::SubagentTail {
                parent: parent(),
                subagent_id: req_str(&params["subagent_id"]),
            },
            "profiles.describe" => Call::ProfilesDescribe {
                name: req_str(&params["name"]),
            },
            "client.hello" => Call::ClientHello(ClientHelloParams {
                capabilities: ClientCapabilitiesParams {
                    server_requests: params["capabilities"]["server_requests"].as_bool().unwrap(),
                },
                watermarks: map_u64(&params["watermarks"]),
                replay_epoch: opt_str(&params["replay_epoch"]),
                session_epochs: map_str(&params["session_epochs"]),
                session_profiles: map_str(&params["session_profiles"]),
            }),
            "client.capabilities" => Call::ClientCapabilities(ClientCapabilitiesParams {
                server_requests: params["server_requests"].as_bool().unwrap(),
            }),
            "gateway.ping" => Call::GatewayPing,
            "inbox.list" => Call::InboxList {
                profile: req_str(&params["profile"]),
            },
            "inbox.read" => Call::InboxRead {
                target: crate::SessionRead {
                    profile: req_str(&params["profile"]),
                    session_id: req_str(&params["session_id"]),
                },
                read: params["read"].as_bool().unwrap(),
            },
            "runtime.describe" => Call::RuntimeDescribe,
            "profiles.list" => Call::ProfilesList,
            "profiles.create" => Call::ProfilesCreate(ProfilesCreateParams {
                name: req_str(&params["name"]),
                clone_from: opt_str(&params["clone_from"]),
                description: req_str(&params["description"]),
            }),
            "profiles.configure" => Call::ProfilesConfigure(ProfilesConfigureParams {
                name: req_str(&params["name"]),
                ui_meta: params.get("ui_meta").and_then(|v| {
                    v.as_object()
                        .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
                }),
                ui_meta_expected_revisions: params.get("ui_meta_expected_revisions").map(map_u64),
                description: opt_str(&params["description"]),
                model: opt_str(&params["model"]),
                provider: opt_str(&params["provider"]),
                confirm_expensive_model: params["confirm_expensive_model"]
                    .as_bool()
                    .unwrap_or(false),
            }),
            "cron.manage" => match params["action"].as_str().unwrap() {
                "list" => Call::CronList(CronListParams {
                    profile: req_str(&params["profile"]),
                }),
                other => Call::CronManage(CronManageParams {
                    action: match other {
                        "pause" => CronAction::Pause,
                        "resume" => CronAction::Resume,
                        "remove" => CronAction::Remove,
                        _ => panic!("unexpected cron action: {other}"),
                    },
                    name: req_str(&params["name"]),
                    profile: req_str(&params["profile"]),
                }),
            },
            "cron.submit" => Call::CronSubmit(CronSubmitParams {
                job_id: req_str(&params["job_id"]),
                request_id: req_str(&params["request_id"]),
                extra_prompt: req_str(&params["extra_prompt"]),
            }),
            "plugins.list" => Call::PluginsList,
            "session.list" => Call::SessionList(SessionListParams {
                cursor: opt_str(&params["cursor"]),
                profile: req_str(&params["profile"]),
                scope: match params["scope"].as_str().unwrap() {
                    "live" => SessionScope::Live,
                    "stored" => SessionScope::Stored,
                    other => panic!("unexpected scope: {other}"),
                },
                limit: params["limit"].as_u64(),
                title: opt_str(&params["title"]),
                include_hidden: params["include_hidden"].as_bool().unwrap_or(false),
                picker: params["picker"].as_bool().unwrap_or(false),
            }),
            "session.create" if params.get("source").is_some() => {
                Call::SessionCreateChat(SessionCreateChatParams {
                    profile: req_str(&params["profile"]),
                    source: req_str(&params["source"]),
                    title: opt_str(&params["title"]),
                    model: opt_str(&params["model"]),
                    provider: opt_str(&params["provider"]),
                })
            }
            "session.create" => Call::SessionCreate(SessionCreateParams {
                profile: req_str(&params["profile"]),
                title: req_str(&params["title"]),
                hidden: params["hidden"].as_bool().unwrap(),
                follow_profile_config: params["follow_profile_config"].as_bool().unwrap(),
            }),
            "session.resume" => Call::SessionResume(SessionResumeParams {
                profile: req_str(&params["profile"]),
                session_id: req_str(&params["session_id"]),
                display_projection: params["display_projection"].as_bool().unwrap(),
                omit_messages: params["omit_messages"].as_bool(),
            }),
            "session.events.since" => Call::SessionEventsSince(SessionEventsSinceParams {
                profile: req_str(&params["profile"]),
                session_id: req_str(&params["session_id"]),
                last_seen: params["last_seen"].as_u64().unwrap(),
                replay_epoch: opt_str(&params["replay_epoch"]),
            }),
            "session.interrupt" => Call::SessionInterrupt(SessionInterruptParams {
                hold_queue: params["hold_queue"].as_bool().unwrap_or(false),
                profile: req_str(&params["profile"]),
                session_id: req_str(&params["session_id"]),
                execution_generation: params["execution_generation"].as_u64().unwrap(),
            }),
            "session.transcript" => Call::SessionTranscript(SessionTranscriptParams {
                subagent_id: opt_str(&params["subagent_id"]),
                profile: req_str(&params["profile"]),
                session_id: req_str(&params["session_id"]),
                cursor: opt_str(&params["cursor"]),
                limit: params["limit"].as_u64(),
                order: opt_str(&params["order"]),
            }),
            "session.export" => Call::SessionExport {
                profile: req_str(&params["profile"]),
                session_id: req_str(&params["session_id"]),
            },
            "session.mutate" => Call::SessionMutate(SessionMutateParams {
                profile: req_str(&params["profile"]),
                session_id: req_str(&params["session_id"]),
                request_id: req_str(&params["request_id"]),
                expected_revision: params["expected_revision"].as_u64().unwrap(),
                expected_generation: params["expected_generation"].as_u64(),
                operation: req_str(&params["operation"]),
                payload: params["payload"].clone(),
            }),
            "model.options" => Call::ModelOptions(ModelOptionsParams {
                profile: req_str(&params["profile"]),
                session_id: opt_str(&params["session_id"]),
                explicit_only: params["explicit_only"].as_bool().unwrap_or(false),
            }),
            "prompt.submit" => Call::PromptSubmit(serde_json::from_value(params.clone()).unwrap()),
            "clarify.lock" => Call::ClarifyLock(serde_json::from_value(params.clone()).unwrap()),
            "approval.respond" => Call::ApprovalRespond(ApprovalRespondParams {
                profile: req_str(&params["profile"]),
                session_id: req_str(&params["session_id"]),
                execution_generation: params["execution_generation"].as_u64().unwrap(),
                prompt_id: req_str(&params["prompt_id"]),
                choice: req_str(&params["choice"]),
            }),
            "clarify.respond" => Call::ClarifyRespond(ClarifyRespondParams {
                profile: req_str(&params["profile"]),
                session_id: req_str(&params["session_id"]),
                execution_generation: params["execution_generation"].as_u64().unwrap(),
                prompt_id: req_str(&params["prompt_id"]),
                answer: req_str(&params["answer"]),
            }),
            "message.react" => Call::MessageReact(MessageReactParams {
                profile: req_str(&params["profile"]),
                session_id: req_str(&params["session_id"]),
                row_id: params["row_id"].as_u64(),
                newest_role: opt_str(&params["newest_role"]),
                emoji: opt_str(&params["emoji"]),
                author: opt_str(&params["author"]),
            }),
            "image.attach_bytes" => Call::ImageAttachBytes(ImageAttachBytesParams {
                profile: req_str(&params["profile"]),
                session_id: req_str(&params["session_id"]),
                content_base64: req_str(&params["content_base64"]),
                filename: opt_str(&params["filename"]),
            }),
            "file.attach" => Call::FileAttach(FileAttachParams {
                profile: req_str(&params["profile"]),
                session_id: req_str(&params["session_id"]),
                path: opt_str(&params["path"]),
                data_url: opt_str(&params["data_url"]),
                name: opt_str(&params["name"]),
            }),
            "mcp.servers.status" => Call::McpServersStatus(McpServersStatusParams {
                profile: req_str(&params["profile"]),
            }),
            "commands.catalog" => Call::CommandsCatalog(CommandsCatalogParams {
                session_id: opt_str(&params["session_id"]),
                profile: opt_str(&params["profile"]),
            }),
            other => panic!("unexpected recorded outbound method: {other}"),
        }
    }

    fn req_str(v: &Value) -> String {
        v.as_str().unwrap().to_owned()
    }

    fn opt_str(v: &Value) -> Option<String> {
        v.as_str().map(str::to_owned)
    }

    fn map_u64(v: &Value) -> BTreeMap<String, u64> {
        v.as_object()
            .map(|m| {
                m.iter()
                    .map(|(k, v)| (k.clone(), v.as_u64().unwrap()))
                    .collect()
            })
            .unwrap_or_default()
    }

    fn map_str(v: &Value) -> BTreeMap<String, String> {
        v.as_object()
            .map(|m| {
                m.iter()
                    .map(|(k, v)| (k.clone(), v.as_str().unwrap().to_owned()))
                    .collect()
            })
            .unwrap_or_default()
    }

    #[test]
    fn every_inbound_frame_decodes_and_only_allowed_unknowns_exist() {
        for (name, body) in FIXTURES {
            for row in parse_fixture(body) {
                if row.dir != "in" {
                    continue;
                }
                let raw = row.frame.to_string();
                let decoded = decode(&raw).unwrap_or_else(|e| panic!("{name}: {e}"));
                if let Inbound::Event(env) = decoded
                    && let Event::Unknown(kind) = env.event
                {
                    assert!(
                        ALLOWED_UNKNOWN_EVENTS.contains(&kind.as_str()),
                        "{name}: unexpected unknown event {kind}"
                    );
                }
            }
        }
    }

    #[test]
    fn every_outbound_frame_matches_encode() {
        for (name, body) in FIXTURES {
            for row in parse_fixture(body) {
                if row.dir != "out" {
                    continue;
                }
                let id = row.frame["id"].as_str().unwrap();
                if row.frame.get("method").is_none() {
                    let encoded: Value = serde_json::from_str(&encode_server_result(
                        id,
                        row.frame["result"].clone(),
                    ))
                    .unwrap();
                    assert_eq!(encoded, row.frame, "{name}: server reply mismatch for {id}");
                    continue;
                }
                let call = call_from_recorded(&row.frame);
                let encoded: Value = serde_json::from_str(&encode(id, &call)).unwrap();
                assert_eq!(encoded, row.frame, "{name}: mismatch for {id}");
            }
        }
    }

    fn extract_sent_json(outputs: &[Output]) -> Value {
        let sent = outputs
            .iter()
            .find_map(|o| match o {
                Output::Send(s) => Some(s),
                _ => None,
            })
            .expect("expected Output::Send");
        serde_json::from_str(sent).unwrap()
    }

    fn match_handshake(conn: &mut Connection, mut sent: Value, frame: &Value, now: u64) -> String {
        if frame["method"] == "client.capabilities" && sent["method"] == "client.hello" {
            let unsupported = json!({"jsonrpc":"2.0","id":sent["id"],"error":{"code":-32601,"message":"unknown method"}});
            sent = extract_sent_json(&conn.step(Input::Text(unsupported.to_string()), now, 0.5));
        }
        assert_eq!(sent["method"], frame["method"]);
        if frame["method"] == "client.hello"
            && frame["params"]["watermarks"]
                .as_object()
                .is_some_and(|w| w.is_empty())
        {
            assert_eq!(sent["params"], frame["params"]);
        }
        sent["id"].as_str().unwrap().to_owned()
    }

    fn drive_recording(name: &str, rows: &[RecordedRow]) {
        let mut conn = Connection::new();
        let mut id_map: BTreeMap<String, String> = BTreeMap::new();
        let mut pending_handshake = None;
        let mut now = 1_000_u64;
        let mut typed_replies = 0_usize;
        conn.step(Input::Opened, now, 0.5);

        for row in rows {
            now += 10;
            if row.dir == "out" {
                let rec_id = row.frame["id"].as_str().unwrap().to_owned();
                if row.frame.get("method").is_none() {
                    let outs = conn.step(
                        Input::ReplyServerRequest {
                            id: rec_id,
                            outcome: Ok(row.frame["result"].clone()),
                        },
                        now,
                        0.5,
                    );
                    assert_eq!(extract_sent_json(&outs), row.frame, "{name}: srq reply");
                    continue;
                }
                if let Some(sent) = pending_handshake.take() {
                    id_map.insert(rec_id, match_handshake(&mut conn, sent, &row.frame, now));
                    continue;
                }
                let call = call_from_recorded(&row.frame);
                let outs = conn.step(Input::Send { call }, now, 0.5);
                let sent = extract_sent_json(&outs);
                let wire_id = sent["id"].as_str().unwrap().to_owned();
                assert!(!wire_id.starts_with("srq-"));
                id_map.insert(rec_id, wire_id);
                continue;
            }
            let mut frame = row.frame.clone();
            let is_error_frame = frame.get("error").is_some();
            let is_ready = frame["method"] == "event" && frame["params"]["type"] == "gateway.ready";
            if is_ready && conn.state() == ConnState::Ready {
                reopen_connection(&mut conn, &mut now);
                id_map.clear();
            }
            remap_id(&mut frame, &id_map);
            let outs = conn.step(Input::Text(frame.to_string()), now, 0.5);
            if is_ready {
                let sent = extract_sent_json(&outs);
                assert_eq!(sent["method"], "client.hello", "{name}: handshake method");
                pending_handshake = Some(sent);
            }
            typed_replies += count_replies(name, &outs, is_error_frame);
        }
        assert!(typed_replies > 0, "{name}: expected typed replies");
        assert_eq!(conn.state(), ConnState::Ready, "{name}: final state");
    }

    fn reopen_connection(conn: &mut Connection, now: &mut u64) {
        conn.step(Input::Closed, *now, 0.5);
        *now += 20_000;
        let outs = conn.step(Input::Tick, *now, 0.5);
        assert!(outs.contains(&Output::Open));
        conn.step(Input::Opened, *now, 0.5);
    }

    fn remap_id(frame: &mut Value, id_map: &BTreeMap<String, String>) {
        if let Some(rec_id) = frame["id"].as_str()
            && let Some(wire_id) = id_map.get(rec_id)
        {
            frame["id"] = Value::String(wire_id.clone());
        }
    }

    fn count_replies(name: &str, outs: &[Output], expect_err: bool) -> usize {
        let mut count = 0;
        for out in outs {
            if let Output::Reply { reply, .. } = out {
                if expect_err {
                    assert!(reply.is_err(), "{name}: expected rpc error: {reply:?}");
                } else {
                    assert!(reply.is_ok(), "{name}: reply failed: {reply:?}");
                }
                count += 1;
            }
        }
        count
    }

    #[test]
    fn connection_replays_all_recordings_and_types_every_reply() {
        for (name, body) in FIXTURES {
            let rows = parse_fixture(body);
            drive_recording(name, &rows);
        }
    }

    #[test]
    fn rejected_or_malformed_negotiation_closes_without_becoming_ready() {
        for resumed in [true, false] {
            for mut reply in [
                json!({"error":{"code":4001,"message":"refused"}}),
                json!({"result":null}),
            ] {
                let mut conn = Connection::new();
                conn.step(Input::Opened, 0, 0.5);
                let ready = json!({"jsonrpc":"2.0","method":"event","params":{"type":"gateway.ready","payload":{"replay_epoch":"e","resumed_handshake":resumed,"heartbeat":true}}});
                let sent = conn.step(Input::Text(ready.to_string()), 0, 0.5);
                reply["id"] = extract_sent_json(&sent)["id"].clone();
                reply["jsonrpc"] = json!("2.0");
                let outputs = conn.step(Input::Text(reply.to_string()), 10, 0.5);
                assert!(matches!(
                    outputs.as_slice(),
                    [
                        Output::Close,
                        Output::State(ConnState::Refused),
                        Output::RetryAfter { .. }
                    ]
                ));
            }
        }
    }

    #[test]
    fn client_hello_method_not_found_falls_back_to_capabilities() {
        let mut conn = Connection::new();
        conn.step(Input::Opened, 0, 0.5);
        let ready = json!({
            "jsonrpc": "2.0",
            "method": "event",
            "params": {
                "type": "gateway.ready",
                "payload": { "replay_epoch": "e1", "heartbeat": true, "resumed_handshake": true }
            }
        });
        let hs_out = conn.step(Input::Text(ready.to_string()), 0, 0.5);
        let hs = extract_sent_json(&hs_out);
        assert_eq!(hs["method"], "client.hello");
        let err_reply = json!({
            "jsonrpc": "2.0",
            "id": hs["id"],
            "error": { "code": -32601, "message": "unknown method: client.hello" }
        });
        let fb_out = conn.step(Input::Text(err_reply.to_string()), 10, 0.5);
        let fb = extract_sent_json(&fb_out);
        assert_eq!(fb["method"], "client.capabilities");
        assert_eq!(conn.state(), ConnState::Handshaking);
        let ok_reply = json!({
            "jsonrpc": "2.0",
            "id": fb["id"],
            "result": { "server_requests": [] }
        });
        conn.step(Input::Text(ok_reply.to_string()), 20, 0.5);
        assert_eq!(conn.state(), ConnState::Ready);
    }

    #[test]
    fn server_request_round_trips_and_rejects_with_32601() {
        let mut conn = Connection::new();
        conn.step(Input::Opened, 0, 0.5);
        let req = json!({
            "jsonrpc": "2.0",
            "id": "srq-7",
            "method": "vault.unlock_prompt",
            "params": { "reason": "unlock" }
        });
        let outs = conn.step(Input::Text(req.to_string()), 10, 0.5);
        assert!(matches!(
            outs.as_slice(),
            [Output::ServerRequest { id, method, .. }] if id == "srq-7" && method == "vault.unlock_prompt"
        ));
        let reply_outs = conn.step(
            Input::ReplyServerRequest {
                id: "srq-7".to_owned(),
                outcome: Err(RpcError {
                    code: -32601,
                    message: "not implemented".to_owned(),
                    data: None,
                }),
            },
            20,
            0.5,
        );
        let sent = extract_sent_json(&reply_outs);
        assert_eq!(sent["id"], "srq-7");
        assert_eq!(sent["error"]["code"], -32601);
    }

    #[test]
    fn heartbeat_fires_at_15s_and_silence_closes_at_45s() {
        let mut conn = Connection::new();
        conn.step(Input::Opened, 0, 0.5);
        let ready = json!({
            "jsonrpc": "2.0",
            "method": "event",
            "params": {
                "type": "gateway.ready",
                "payload": { "replay_epoch": "e1", "heartbeat": true, "resumed_handshake": true }
            }
        });
        let hs_out = conn.step(Input::Text(ready.to_string()), 0, 0.5);
        let hs_id = extract_sent_json(&hs_out)["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let hs_reply = json!({
            "jsonrpc": "2.0",
            "id": hs_id,
            "result": { "capabilities_result": { "server_requests": [] }, "per_session_replay": [], "open_requests": [] }
        });
        conn.step(Input::Text(hs_reply.to_string()), 0, 0.5);
        assert_eq!(conn.state(), ConnState::Ready);

        assert!(conn.step(Input::Tick, 14_999, 0.5).is_empty());
        let ping_outs = conn.step(Input::Tick, 15_000, 0.5);
        assert_eq!(extract_sent_json(&ping_outs)["method"], "gateway.ping");

        let dead_outs = conn.step(Input::Tick, 45_000, 0.5);
        assert!(matches!(dead_outs.first(), Some(Output::Close)));
        assert!(
            dead_outs
                .iter()
                .any(|o| matches!(o, Output::RetryAfter { .. }))
        );
        assert_eq!(conn.state(), ConnState::Backoff);
    }

    #[test]
    fn backoff_stays_within_full_jitter_bounds() {
        for attempt in 0..12 {
            let expected_cap = 15_000_u64.min(300_u64.saturating_mul(1u64 << attempt));
            for step in 0..=20 {
                let r = (step as f64) / 20.0;
                let ms = backoff_millis(attempt, r);
                assert!(
                    ms <= expected_cap,
                    "attempt={attempt} r={r} ms={ms} cap={expected_cap}"
                );
            }
        }
    }

    #[test]
    fn closed_fails_all_pending_calls() {
        let mut conn = Connection::new();
        conn.step(Input::Opened, 0, 0.5);
        let ready = json!({
            "jsonrpc": "2.0",
            "method": "event",
            "params": {
                "type": "gateway.ready",
                "payload": { "replay_epoch": "e1", "heartbeat": false, "resumed_handshake": false }
            }
        });
        let hs_out = conn.step(Input::Text(ready.to_string()), 0, 0.5);
        let hs = extract_sent_json(&hs_out);
        assert_eq!(hs["method"], "client.capabilities");
        let hs_reply =
            json!({ "jsonrpc": "2.0", "id": hs["id"], "result": { "server_requests": [] } });
        conn.step(Input::Text(hs_reply.to_string()), 0, 0.5);

        let id1 = conn.next_call_id();
        conn.step(
            Input::Send {
                call: Call::RuntimeDescribe,
            },
            10,
            0.5,
        );
        let id2 = conn.next_call_id();
        conn.step(
            Input::Send {
                call: Call::ProfilesList,
            },
            20,
            0.5,
        );

        let outs = conn.step(Input::Closed, 30, 0.5);
        let failed: Vec<CallId> = outs
            .iter()
            .filter_map(|o| match o {
                Output::Reply {
                    call_id,
                    reply: Err(_),
                } => Some(*call_id),
                _ => None,
            })
            .collect();
        assert_eq!(failed, vec![id1, id2]);
        assert!(outs.iter().any(|o| matches!(o, Output::RetryAfter { .. })));
    }

    #[test]
    fn a_refused_dial_says_so_and_is_retried_like_a_closed_one() {
        let mut conn = Connection::new();
        let outs = conn.step(Input::Refused, 0, 0.5);
        let Some(Output::RetryAfter { millis }) = outs.last() else {
            panic!("a refused dial schedules no retry: {outs:?}");
        };
        assert_eq!(
            outs,
            [
                Output::State(ConnState::Refused),
                Output::RetryAfter { millis: *millis }
            ]
        );
        assert!(conn.step(Input::Closed, 1, 0.5).is_empty());
        assert!(conn.step(Input::Tick, millis - 1, 0.5).is_empty());
        assert_eq!(
            conn.step(Input::Tick, *millis, 0.5),
            [Output::State(ConnState::Connecting), Output::Open]
        );
    }

    #[test]
    fn reconnect_cancels_backoff_and_reopens_live_socket() {
        let mut conn = Connection::new();
        assert!(conn.step(Input::Reconnect, 0, 0.5).is_empty());
        conn.step(Input::Closed, 0, 0.5);
        assert_eq!(conn.state(), ConnState::Backoff);
        assert_eq!(
            conn.step(Input::Reconnect, 5, 0.5),
            [Output::State(ConnState::Connecting), Output::Open]
        );
        assert_eq!(conn.state(), ConnState::Connecting);
        conn.step(Input::Opened, 10, 0.5);
        assert_eq!(
            conn.step(Input::Reconnect, 15, 0.5),
            [
                Output::Close,
                Output::State(ConnState::Connecting),
                Output::Open
            ]
        );
    }
}
