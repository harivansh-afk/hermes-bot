use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::event::{Envelope, PendingPrompt};
use crate::frame::RpcError;

const JSONRPC_VERSION: &str = "2.0";
const RPC_ERR_DECODE: i64 = -32001;
const CRON_ACTION_LIST: &str = "list";

#[derive(Debug, Clone, PartialEq)]
pub enum Call {
    ClientHello(ClientHelloParams),
    ClientCapabilities(ClientCapabilitiesParams),
    GatewayPing,
    RuntimeDescribe,
    ProfilesList,
    ProfilesCreate(ProfilesCreateParams),
    CronList(CronListParams),
    PluginsList,
    SessionCreate(SessionCreateParams),
    SessionResume(SessionResumeParams),
    SessionEventsSince(SessionEventsSinceParams),
    SessionInterrupt(SessionInterruptParams),
    SessionTranscript(SessionTranscriptParams),
    PromptSubmit(PromptSubmitParams),
    ApprovalRespond(ApprovalRespondParams),
    ClarifyRespond(ClarifyRespondParams),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CallKind {
    ClientHello,
    ClientCapabilities,
    GatewayPing,
    RuntimeDescribe,
    ProfilesList,
    ProfilesCreate,
    CronList,
    PluginsList,
    SessionCreate,
    SessionResume,
    SessionEventsSince,
    SessionInterrupt,
    SessionTranscript,
    PromptSubmit,
    ApprovalRespond,
    ClarifyRespond,
}

impl Call {
    pub fn method(&self) -> &'static str {
        match self {
            Self::ClientHello(_) => "client.hello",
            Self::ClientCapabilities(_) => "client.capabilities",
            Self::GatewayPing => "gateway.ping",
            Self::RuntimeDescribe => "runtime.describe",
            Self::ProfilesList => "profiles.list",
            Self::ProfilesCreate(_) => "profiles.create",
            Self::CronList(_) => "cron.manage",
            Self::PluginsList => "plugins.list",
            Self::SessionCreate(_) => "session.create",
            Self::SessionResume(_) => "session.resume",
            Self::SessionEventsSince(_) => "session.events.since",
            Self::SessionInterrupt(_) => "session.interrupt",
            Self::SessionTranscript(_) => "session.transcript",
            Self::PromptSubmit(_) => "prompt.submit",
            Self::ApprovalRespond(_) => "approval.respond",
            Self::ClarifyRespond(_) => "clarify.respond",
        }
    }

    pub fn params(&self) -> Value {
        match self {
            Self::ClientHello(p) => to_json(p),
            Self::ClientCapabilities(p) => to_json(p),
            Self::GatewayPing | Self::RuntimeDescribe | Self::ProfilesList | Self::PluginsList => {
                json!({})
            }
            Self::ProfilesCreate(p) => to_json(p),
            Self::CronList(p) => json!({
                "action": CRON_ACTION_LIST,
                "include_disabled": true,
                "profile": p.profile,
            }),
            Self::SessionCreate(p) => to_json(p),
            Self::SessionResume(p) => to_json(p),
            Self::SessionEventsSince(p) => to_json(p),
            Self::SessionInterrupt(p) => to_json(p),
            Self::SessionTranscript(p) => to_json(p),
            Self::PromptSubmit(p) => to_json(p),
            Self::ApprovalRespond(p) => to_json(p),
            Self::ClarifyRespond(p) => to_json(p),
        }
    }

    pub(crate) fn kind(&self) -> CallKind {
        match self {
            Self::ClientHello(_) => CallKind::ClientHello,
            Self::ClientCapabilities(_) => CallKind::ClientCapabilities,
            Self::GatewayPing => CallKind::GatewayPing,
            Self::RuntimeDescribe => CallKind::RuntimeDescribe,
            Self::ProfilesList => CallKind::ProfilesList,
            Self::ProfilesCreate(_) => CallKind::ProfilesCreate,
            Self::CronList(_) => CallKind::CronList,
            Self::PluginsList => CallKind::PluginsList,
            Self::SessionCreate(_) => CallKind::SessionCreate,
            Self::SessionResume(_) => CallKind::SessionResume,
            Self::SessionEventsSince(_) => CallKind::SessionEventsSince,
            Self::SessionInterrupt(_) => CallKind::SessionInterrupt,
            Self::SessionTranscript(_) => CallKind::SessionTranscript,
            Self::PromptSubmit(_) => CallKind::PromptSubmit,
            Self::ApprovalRespond(_) => CallKind::ApprovalRespond,
            Self::ClarifyRespond(_) => CallKind::ClarifyRespond,
        }
    }
}

pub fn encode(id: &str, call: &Call) -> String {
    json!({
        "jsonrpc": JSONRPC_VERSION,
        "id": id,
        "method": call.method(),
        "params": call.params(),
    })
    .to_string()
}

pub fn encode_server_result(id: &str, result: Value) -> String {
    json!({
        "jsonrpc": JSONRPC_VERSION,
        "id": id,
        "result": result,
    })
    .to_string()
}

pub fn encode_server_error(id: &str, code: i64, message: &str) -> String {
    json!({
        "jsonrpc": JSONRPC_VERSION,
        "id": id,
        "error": { "code": code, "message": message },
    })
    .to_string()
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ClientCapabilitiesParams {
    pub server_requests: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ClientHelloParams {
    pub capabilities: ClientCapabilitiesParams,
    pub watermarks: BTreeMap<String, u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replay_epoch: Option<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub session_epochs: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub session_profiles: BTreeMap<String, String>,
}

impl ClientHelloParams {
    pub fn minimal() -> Self {
        Self {
            capabilities: ClientCapabilitiesParams {
                server_requests: true,
            },
            watermarks: BTreeMap::new(),
            replay_epoch: None,
            session_epochs: BTreeMap::new(),
            session_profiles: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ProfilesCreateParams {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clone_from: Option<String>,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CronListParams {
    pub profile: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SessionCreateParams {
    pub profile: String,
    pub title: String,
    pub hidden: bool,
    pub follow_profile_config: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SessionResumeParams {
    pub profile: String,
    pub session_id: String,
    pub display_projection: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SessionEventsSinceParams {
    pub profile: String,
    pub session_id: String,
    pub last_seen: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replay_epoch: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SessionInterruptParams {
    pub profile: String,
    pub session_id: String,
    pub execution_generation: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SessionTranscriptParams {
    pub profile: String,
    pub session_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PromptSubmitParams {
    pub profile: String,
    pub session_id: String,
    pub text: String,
    pub submission_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ApprovalRespondParams {
    pub profile: String,
    pub session_id: String,
    pub execution_generation: u64,
    pub prompt_id: String,
    pub choice: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ClarifyRespondParams {
    pub session_id: String,
    pub execution_generation: u64,
    pub prompt_id: String,
    pub answer: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
    ClientHello(ClientHelloReply),
    ClientCapabilities(ClientCapabilitiesReply),
    GatewayPing,
    RuntimeDescribe(RuntimeDescribeReply),
    ProfilesList(ProfilesListReply),
    ProfilesCreate(ProfilesCreateReply),
    CronList(CronListReply),
    PluginsList(PluginsListReply),
    SessionCreate(Box<SessionSnapshot>),
    SessionResume(Box<SessionSnapshot>),
    SessionEventsSince(SessionEventsSinceReply),
    SessionInterrupt(SessionHandleReply),
    SessionTranscript(SessionTranscriptReply),
    PromptSubmit(PromptSubmitReply),
    ApprovalRespond(PromptResponseReply),
    ClarifyRespond(PromptResponseReply),
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ClientCapabilitiesReply {
    #[serde(default)]
    pub server_requests: Vec<String>,
    #[serde(default)]
    pub client_activity: bool,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct OpenRequest {
    pub id: String,
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SessionReplayEntry {
    pub session_id: String,
    pub error: Option<String>,
    pub events: Vec<Envelope>,
    pub latest_seq: u64,
    pub replay_epoch: String,
    pub truncated: bool,
    pub snapshot_required: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ClientHelloReply {
    pub capabilities_result: ClientCapabilitiesReply,
    pub per_session_replay: Vec<SessionReplayEntry>,
    pub open_requests: Vec<OpenRequest>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct RuntimeDescribeReply {
    pub instance_id: String,
    pub profile_id: String,
    pub authority_epoch: u64,
    #[serde(default)]
    pub capabilities: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ProfileSessionSummary {
    pub id: Option<String>,
    pub resolved_id: Option<String>,
    pub title: Option<String>,
    pub preview: Option<String>,
    pub last_active: Option<f64>,
    pub message_count: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ProfileRow {
    pub name: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub description: String,
    pub model: Option<String>,
    pub provider: Option<String>,
    #[serde(default)]
    pub is_default: bool,
    #[serde(default)]
    pub has_avatar: bool,
    pub canonical_session: Option<ProfileSessionSummary>,
    pub last_session: Option<ProfileSessionSummary>,
    pub ui_meta: Option<Value>,
    #[serde(default)]
    pub ui_meta_revisions: BTreeMap<String, u64>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ProfilesListReply {
    #[serde(default)]
    pub profiles: Vec<ProfileRow>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ProfilesCreateReply {
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct CronJob {
    pub job_id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub schedule: String,
    pub enabled: bool,
    pub next_run_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct CronListReply {
    pub jobs: Option<Vec<CronJob>>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct PluginRow {
    pub name: String,
    pub version: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct PluginsListReply {
    pub plugins: Vec<PluginRow>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SnapshotPrompt {
    pub kind: String,
    pub prompt_id: String,
    pub execution_generation: u64,
    #[serde(default)]
    pub choices: Vec<String>,
    pub command: Option<String>,
    pub description: Option<String>,
    pub question: Option<String>,
    pub multi_select: Option<bool>,
    pub timeout_s: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SnapshotInfo {
    pub model: Option<String>,
    pub title: Option<String>,
    pub profile_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct TranscriptRow {
    #[serde(default)]
    pub row_kind: Option<String>,
    pub role: String,
    pub row_id: Option<u64>,
    pub text: Option<String>,
    pub name: Option<String>,
    pub args: Option<Value>,
    pub context: Option<String>,
    pub result: Option<String>,
    pub timestamp: Option<f64>,
    pub display_kind: Option<String>,
    pub display_metadata: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SessionSnapshot {
    pub session_id: String,
    pub stored_session_id: String,
    pub running: bool,
    pub authority_epoch: u64,
    pub replay_epoch: String,
    pub last_sequence: u64,
    pub revision: u64,
    pub execution_generation: u64,
    #[serde(default)]
    pub messages: Vec<TranscriptRow>,
    pub display_messages: Option<Vec<TranscriptRow>>,
    #[serde(default)]
    pub pending: Vec<PendingPrompt>,
    #[serde(default)]
    pub prompts: Vec<SnapshotPrompt>,
    #[serde(default)]
    pub open_requests: Option<Vec<OpenRequest>>,
    pub info: SnapshotInfo,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SessionEventsSinceReply {
    pub events: Vec<Envelope>,
    pub latest_seq: u64,
    pub last_sequence: u64,
    pub replay_epoch: String,
    pub truncated: bool,
    pub snapshot_required: bool,
    pub count: u64,
    pub open_requests: Vec<OpenRequest>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SessionHandleReply {
    pub authority_epoch: u64,
    pub execution_generation: u64,
    pub execution_state: String,
    pub revision: u64,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SessionTranscriptReply {
    pub session_id: String,
    #[serde(default)]
    pub rows: Vec<TranscriptRow>,
    pub next_cursor: Option<String>,
    pub reset: bool,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct PromptSubmitReply {
    pub admission_id: String,
    pub status: String,
    pub sequence: u64,
    pub authority_epoch: u64,
    pub execution_generation: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct PromptResponseReply {
    pub prompt_id: String,
    pub status: String,
}

#[derive(Deserialize)]
struct RawEventsSinceReply {
    #[serde(default)]
    events: Vec<Value>,
    #[serde(default)]
    latest_seq: u64,
    #[serde(default)]
    last_sequence: u64,
    #[serde(default)]
    replay_epoch: String,
    #[serde(default)]
    truncated: bool,
    #[serde(default)]
    snapshot_required: bool,
    #[serde(default)]
    count: u64,
    #[serde(default)]
    open_requests: Option<Vec<OpenRequest>>,
}

#[derive(Deserialize)]
struct RawSessionReplayEntry {
    session_id: String,
    error: Option<String>,
    #[serde(default)]
    events: Vec<Value>,
    #[serde(default)]
    latest_seq: u64,
    #[serde(default)]
    replay_epoch: String,
    #[serde(default)]
    truncated: bool,
    #[serde(default)]
    snapshot_required: bool,
}

#[derive(Deserialize)]
struct RawClientHelloReply {
    capabilities_result: ClientCapabilitiesReply,
    #[serde(default)]
    per_session_replay: Vec<RawSessionReplayEntry>,
    #[serde(default)]
    open_requests: Vec<OpenRequest>,
}

pub(crate) fn decode_reply(kind: CallKind, value: Value) -> Result<Reply, RpcError> {
    match kind {
        CallKind::ClientHello => decode_hello_reply(value).map(Reply::ClientHello),
        CallKind::ClientCapabilities => from_value(value).map(Reply::ClientCapabilities),
        CallKind::GatewayPing => Ok(Reply::GatewayPing),
        CallKind::RuntimeDescribe => from_value(value).map(Reply::RuntimeDescribe),
        CallKind::ProfilesList => from_value(value).map(Reply::ProfilesList),
        CallKind::ProfilesCreate => from_value(value).map(Reply::ProfilesCreate),
        CallKind::CronList => from_value(value).map(Reply::CronList),
        CallKind::PluginsList => from_value(value).map(Reply::PluginsList),
        CallKind::SessionCreate => from_value(value).map(|s| Reply::SessionCreate(Box::new(s))),
        CallKind::SessionResume => from_value(value).map(|s| Reply::SessionResume(Box::new(s))),
        CallKind::SessionEventsSince => decode_events_since(value).map(Reply::SessionEventsSince),
        CallKind::SessionInterrupt => from_value(value).map(Reply::SessionInterrupt),
        CallKind::SessionTranscript => from_value(value).map(Reply::SessionTranscript),
        CallKind::PromptSubmit => from_value(value).map(Reply::PromptSubmit),
        CallKind::ApprovalRespond => from_value(value).map(Reply::ApprovalRespond),
        CallKind::ClarifyRespond => from_value(value).map(Reply::ClarifyRespond),
    }
}

fn decode_hello_reply(value: Value) -> Result<ClientHelloReply, RpcError> {
    let raw: RawClientHelloReply = from_value(value)?;
    let mut replay = Vec::with_capacity(raw.per_session_replay.len());
    for entry in raw.per_session_replay {
        let events = decode_envelopes(entry.events)?;
        replay.push(SessionReplayEntry {
            session_id: entry.session_id,
            error: entry.error,
            events,
            latest_seq: entry.latest_seq,
            replay_epoch: entry.replay_epoch,
            truncated: entry.truncated,
            snapshot_required: entry.snapshot_required,
        });
    }
    Ok(ClientHelloReply {
        capabilities_result: raw.capabilities_result,
        per_session_replay: replay,
        open_requests: raw.open_requests,
    })
}

fn decode_events_since(value: Value) -> Result<SessionEventsSinceReply, RpcError> {
    let raw: RawEventsSinceReply = from_value(value)?;
    let events = decode_envelopes(raw.events)?;
    Ok(SessionEventsSinceReply {
        events,
        latest_seq: raw.latest_seq,
        last_sequence: raw.last_sequence,
        replay_epoch: raw.replay_epoch,
        truncated: raw.truncated,
        snapshot_required: raw.snapshot_required,
        count: raw.count,
        open_requests: raw.open_requests.unwrap_or_default(),
    })
}

fn decode_envelopes(items: Vec<Value>) -> Result<Vec<Envelope>, RpcError> {
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        out.push(Envelope::from_params(item).map_err(decode_err)?);
    }
    Ok(out)
}

fn from_value<T: for<'de> Deserialize<'de>>(value: Value) -> Result<T, RpcError> {
    serde_json::from_value(value).map_err(decode_err)
}

fn decode_err(err: serde_json::Error) -> RpcError {
    RpcError {
        code: RPC_ERR_DECODE,
        message: err.to_string(),
    }
}

fn to_json<T: Serialize>(value: &T) -> Value {
    serde_json::to_value(value).expect("call params must serialize to JSON")
}
