use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::event::{Envelope, MessageReaction, PendingPrompt, TodoUpdated};
use crate::frame::RpcError;
use crate::inspector::{
    ContextBreakdown, ProfileDetails, SessionDetails, SessionStats, SubagentList, SubagentTail,
};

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
    ProfilesConfigure(ProfilesConfigureParams),
    CronList(CronListParams),
    CronManage(CronManageParams),
    CronSubmit(CronSubmitParams),
    CronStatus(CronSubmitReply),
    CronCancel(CronSubmitReply),
    InboxList {
        profile: String,
    },
    InboxRead {
        target: SessionRead,
        read: bool,
    },
    PluginsList,
    SessionList(SessionListParams),
    SessionCreate(SessionCreateParams),
    SessionCreateChat(SessionCreateChatParams),
    SessionResume(SessionResumeParams),
    SessionEventsSince(SessionEventsSinceParams),
    SessionInterrupt(SessionInterruptParams),
    SessionSteer(crate::SteerParams),
    ClarifyLock(ClarifyLock),
    CompleteSlash(crate::SlashParams),
    SlashExec(crate::SlashExecParams),
    CommandResolve {
        profile: String,
        name: String,
    },
    SessionTranscript(SessionTranscriptParams),
    SessionInfo(SessionRead),
    SessionStats(SessionRead),
    ContextBreakdown(SessionRead),
    SubagentList(SessionRead),
    SubagentTail {
        parent: SessionRead,
        subagent_id: String,
    },
    ProfilesDescribe {
        name: String,
    },
    SessionExport {
        profile: String,
        session_id: String,
    },
    SessionMutate(SessionMutateParams),
    ModelOptions(ModelOptionsParams),
    PromptSubmit(PromptSubmitParams),
    PromptReceipt(PromptTarget),
    PromptCancel(PromptTarget),
    PromptSteerQueued(PromptTarget),
    PromptReplaceQueued {
        target: PromptTarget,
        submission_id: String,
        text: String,
    },
    PromptResumeQueue {
        profile: String,
        session_id: String,
    },
    ApprovalRespond(ApprovalRespondParams),
    ClarifyRespond(ClarifyRespondParams),
    MessageReact(MessageReactParams),
    ImageAttachBytes(ImageAttachBytesParams),
    FileAttach(FileAttachParams),
    McpServersStatus(McpServersStatusParams),
    CommandsCatalog(CommandsCatalogParams),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CallKind {
    ClientHello,
    ClientCapabilities,
    GatewayPing,
    RuntimeDescribe,
    ProfilesList,
    ProfilesCreate,
    ProfilesConfigure,
    CronList,
    CronManage,
    CronSubmit,
    CronStatus,
    CronCancel,
    InboxList,
    InboxRead,
    PluginsList,
    SessionList,
    SessionCreate,
    SessionResume,
    SessionEventsSince,
    SessionInterrupt,
    SessionSteer,
    ClarifyLock,
    CompleteSlash,
    SlashExec,
    CommandResolve,
    SessionTranscript,
    SessionInfo,
    SessionStats,
    ContextBreakdown,
    SubagentList,
    SubagentTail,
    ProfilesDescribe,
    SessionExport,
    SessionMutate,
    ModelOptions,
    PromptSubmit,
    PromptResumeQueue,
    ApprovalRespond,
    ClarifyRespond,
    MessageReact,
    ImageAttachBytes,
    FileAttach,
    McpServersStatus,
    CommandsCatalog,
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
            Self::ProfilesConfigure(_) => "profiles.configure",
            Self::CronList(_) | Self::CronManage(_) => "cron.manage",
            Self::CronSubmit(_) => "cron.submit",
            Self::CronStatus(_) => "cron.status",
            Self::CronCancel(_) => "cron.cancel",
            Self::InboxList { .. } => "inbox.list",
            Self::InboxRead { .. } => "inbox.read",
            Self::PluginsList => "plugins.list",
            Self::SessionList(_) => "session.list",
            Self::SessionCreate(_) | Self::SessionCreateChat(_) => "session.create",
            Self::SessionResume(_) => "session.resume",
            Self::SessionEventsSince(_) => "session.events.since",
            Self::SessionInterrupt(_) => "session.interrupt",
            Self::SessionSteer(_) => "session.steer",
            Self::ClarifyLock(_) => "clarify.lock",
            Self::CompleteSlash(_) => "complete.slash",
            Self::SlashExec(_) => "slash.exec",
            Self::CommandResolve { .. } => "command.resolve",
            Self::SessionTranscript(_) => "session.transcript",
            Self::SessionInfo(_) => "session.info",
            Self::SessionStats(_) => "session.stats",
            Self::ContextBreakdown(_) => "session.context_breakdown",
            Self::SubagentList(_) => "subagent.list",
            Self::SubagentTail { .. } => "subagent.tail",
            Self::ProfilesDescribe { .. } => "profiles.describe",
            Self::SessionExport { .. } => "session.export",
            Self::SessionMutate(_) => "session.mutate",
            Self::ModelOptions(_) => "model.options",
            Self::PromptSubmit(_) => "prompt.submit",
            Self::PromptReceipt(_) => "prompt.receipt",
            Self::PromptCancel(_) => "prompt.cancel",
            Self::PromptSteerQueued(_) => "prompt.steer_queued",
            Self::PromptReplaceQueued { .. } => "prompt.replace_queued",
            Self::PromptResumeQueue { .. } => "prompt.resume_queue",
            Self::ApprovalRespond(_) => "approval.respond",
            Self::ClarifyRespond(_) => "clarify.respond",
            Self::MessageReact(_) => "message.react",
            Self::ImageAttachBytes(_) => "image.attach_bytes",
            Self::FileAttach(_) => "file.attach",
            Self::McpServersStatus(_) => "mcp.servers.status",
            Self::CommandsCatalog(_) => "commands.catalog",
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
            Self::ProfilesConfigure(p) => to_json(p),
            Self::CronList(p) => json!({
                "action": CRON_ACTION_LIST,
                "include_disabled": true,
                "profile": p.profile,
            }),
            Self::CronManage(p) => to_json(p),
            Self::CronSubmit(p) => to_json(p),
            Self::CronStatus(p) | Self::CronCancel(p) => to_json(p),
            Self::InboxList { profile } => json!({"profile": profile, "limit": 200}),
            Self::InboxRead { target, read } => json!({
                "profile": target.profile, "session_id": target.session_id, "read": read
            }),
            Self::SessionList(p) => to_json(p),
            Self::SessionCreate(p) => to_json(p),
            Self::SessionCreateChat(p) => to_json(p),
            Self::SessionResume(p) => to_json(p),
            Self::SessionEventsSince(p) => to_json(p),
            Self::SessionInterrupt(p) => to_json(p),
            Self::SessionSteer(p) => to_json(p),
            Self::ClarifyLock(p) => to_json(p),
            Self::CompleteSlash(p) => to_json(p),
            Self::SlashExec(p) => to_json(p),
            Self::CommandResolve { profile, name } => json!({"profile": profile, "name": name}),
            Self::SessionTranscript(p) => to_json(p),
            Self::SessionInfo(p)
            | Self::SessionStats(p)
            | Self::ContextBreakdown(p)
            | Self::SubagentList(p) => to_json(p),
            Self::SubagentTail {
                parent,
                subagent_id,
            } => json!({
                "profile": parent.profile, "session_id": parent.session_id, "subagent_id": subagent_id
            }),
            Self::ProfilesDescribe { name } => json!({"name": name}),
            Self::SessionExport {
                profile,
                session_id,
            } => json!({
                "profile": profile, "session_id": session_id, "format": "md", "redact": true
            }),
            Self::SessionMutate(p) => to_json(p),
            Self::ModelOptions(p) => to_json(p),
            Self::PromptSubmit(p) => to_json(p),
            Self::PromptReceipt(p) | Self::PromptCancel(p) | Self::PromptSteerQueued(p) => {
                to_json(p)
            }
            Self::PromptReplaceQueued {
                target,
                submission_id,
                text,
            } => {
                let mut params = to_json(target);
                params["submission_id"] = json!(submission_id);
                params["text"] = json!(text);
                params
            }
            Self::PromptResumeQueue {
                profile,
                session_id,
            } => {
                json!({"profile": profile, "session_id": session_id})
            }
            Self::ApprovalRespond(p) => to_json(p),
            Self::ClarifyRespond(p) => to_json(p),
            Self::MessageReact(p) => to_json(p),
            Self::ImageAttachBytes(p) => to_json(p),
            Self::FileAttach(p) => to_json(p),
            Self::McpServersStatus(p) => to_json(p),
            Self::CommandsCatalog(p) => to_json(p),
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
            Self::ProfilesConfigure(_) => CallKind::ProfilesConfigure,
            Self::CronList(_) => CallKind::CronList,
            Self::CronManage(_) => CallKind::CronManage,
            Self::CronSubmit(_) => CallKind::CronSubmit,
            Self::CronStatus(_) => CallKind::CronStatus,
            Self::CronCancel(_) => CallKind::CronCancel,
            Self::InboxList { .. } => CallKind::InboxList,
            Self::InboxRead { .. } => CallKind::InboxRead,
            Self::PluginsList => CallKind::PluginsList,
            Self::SessionList(_) => CallKind::SessionList,
            Self::SessionCreate(_) | Self::SessionCreateChat(_) => CallKind::SessionCreate,
            Self::SessionResume(_) => CallKind::SessionResume,
            Self::SessionEventsSince(_) => CallKind::SessionEventsSince,
            Self::SessionInterrupt(_) => CallKind::SessionInterrupt,
            Self::SessionSteer(_) => CallKind::SessionSteer,
            Self::ClarifyLock(_) => CallKind::ClarifyLock,
            Self::CompleteSlash(_) => CallKind::CompleteSlash,
            Self::SlashExec(_) => CallKind::SlashExec,
            Self::CommandResolve { .. } => CallKind::CommandResolve,
            Self::SessionTranscript(_) => CallKind::SessionTranscript,
            Self::SessionInfo(_) => CallKind::SessionInfo,
            Self::SessionStats(_) => CallKind::SessionStats,
            Self::ContextBreakdown(_) => CallKind::ContextBreakdown,
            Self::SubagentList(_) => CallKind::SubagentList,
            Self::SubagentTail { .. } => CallKind::SubagentTail,
            Self::ProfilesDescribe { .. } => CallKind::ProfilesDescribe,
            Self::SessionExport { .. } => CallKind::SessionExport,
            Self::SessionMutate(_) => CallKind::SessionMutate,
            Self::ModelOptions(_) => CallKind::ModelOptions,
            Self::PromptSubmit(_)
            | Self::PromptReceipt(_)
            | Self::PromptCancel(_)
            | Self::PromptSteerQueued(_)
            | Self::PromptReplaceQueued { .. } => CallKind::PromptSubmit,
            Self::PromptResumeQueue { .. } => CallKind::PromptResumeQueue,
            Self::ApprovalRespond(_) => CallKind::ApprovalRespond,
            Self::ClarifyRespond(_) => CallKind::ClarifyRespond,
            Self::MessageReact(_) => CallKind::MessageReact,
            Self::ImageAttachBytes(_) => CallKind::ImageAttachBytes,
            Self::FileAttach(_) => CallKind::FileAttach,
            Self::McpServersStatus(_) => CallKind::McpServersStatus,
            Self::CommandsCatalog(_) => CallKind::CommandsCatalog,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub omit_messages: Option<bool>,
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
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hold_queue: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SessionRead {
    pub profile: String,
    pub session_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SessionTranscriptParams {
    pub profile: String,
    pub session_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subagent_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClarifyLock {
    pub profile: String,
    pub request_id: String,
    pub question_id: String,
    pub answer: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum LockResult {
    Ok { remaining: Vec<String> },
    Expired,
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
    pub profile: String,
    pub session_id: String,
    pub execution_generation: u64,
    pub prompt_id: String,
    pub answer: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ProfilesConfigureParams {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ui_meta: Option<BTreeMap<String, Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ui_meta_expected_revisions: Option<BTreeMap<String, u64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub confirm_expensive_model: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CronAction {
    Pause,
    Resume,
    Remove,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CronManageParams {
    pub action: CronAction,
    pub name: String,
    pub profile: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CronSubmitParams {
    pub job_id: String,
    pub request_id: String,
    pub extra_prompt: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SessionScope {
    Live,
    Stored,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SessionListParams {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
    pub profile: String,
    pub scope: SessionScope,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub include_hidden: bool,
    pub picker: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SessionCreateChatParams {
    pub profile: String,
    pub source: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SessionMutateParams {
    pub profile: String,
    pub session_id: String,
    pub request_id: String,
    pub expected_revision: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_generation: Option<u64>,
    pub operation: String,
    pub payload: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ModelOptionsParams {
    pub profile: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    pub explicit_only: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PromptAttachment {
    pub path: String,
    pub mime: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PromptSubmitParams {
    pub profile: String,
    pub session_id: String,
    pub text: String,
    pub submission_id: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<PromptAttachment>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub clarify_batch: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MessageReactParams {
    pub profile: String,
    pub session_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row_id: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub newest_role: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub emoji: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ImageAttachBytesParams {
    pub profile: String,
    pub session_id: String,
    pub content_base64: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filename: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FileAttachParams {
    pub profile: String,
    pub session_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct McpServersStatusParams {
    pub profile: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CommandsCatalogParams {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
    ClientHello(ClientHelloReply),
    ClientCapabilities(ClientCapabilitiesReply),
    GatewayPing,
    RuntimeDescribe(RuntimeDescribeReply),
    ProfilesList(ProfilesListReply),
    ProfilesCreate(ProfilesCreateReply),
    ProfilesConfigure(ProfilesConfigureReply),
    CronList(CronListReply),
    CronManage(CronManageReply),
    CronSubmit(CronSubmitReply),
    CronStatus(CronStatusReply),
    CronCancel { ok: bool },
    InboxList(InboxListReply),
    InboxRead(InboxReadReply),
    PluginsList(PluginsListReply),
    SessionList(SessionListReply),
    SessionCreate(Box<SessionSnapshot>),
    SessionResume(Box<SessionSnapshot>),
    SessionEventsSince(SessionEventsSinceReply),
    SessionInterrupt(SessionHandleReply),
    SessionSteer(crate::SteerReply),
    ClarifyLock(LockResult),
    CompleteSlash(crate::SlashReply),
    SlashExec(crate::SlashExecReply),
    CommandResolve(crate::ResolvedCommand),
    SessionTranscript(SessionTranscriptReply),
    SessionInfo(SessionDetails),
    SessionStats(SessionStats),
    ContextBreakdown(ContextBreakdown),
    SubagentList(SubagentList),
    SubagentTail(SubagentTail),
    ProfilesDescribe(ProfileDetails),
    SessionExport(String),
    SessionMutate(SessionMutateReply),
    ModelOptions(ModelOptionsReply),
    PromptSubmit(PromptSubmitReply),
    PromptResumeQueue(SessionHandleReply),
    ApprovalRespond(PromptResponseReply),
    ClarifyRespond(PromptResponseReply),
    MessageReact(MessageReactReply),
    ImageAttachBytes(ImageAttachReply),
    FileAttach(FileAttachReply),
    McpServersStatus(McpServersStatusReply),
    CommandsCatalog(CommandsCatalogReply),
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ClientCapabilitiesReply {
    #[serde(default)]
    pub canonical_clarify_batch: bool,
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
    pub path: Option<String>,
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
pub struct UiMetaConflict {
    pub expected: Option<Value>,
    #[serde(default)]
    pub actual: u64,
}

#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
pub struct ProfilesConfigureApplied {
    pub ui_meta: Option<bool>,
    pub ui_meta_revisions: Option<BTreeMap<String, u64>>,
    pub ui_meta_conflicts: Option<BTreeMap<String, UiMetaConflict>>,
    pub description: Option<bool>,
    pub model: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ProfilesConfigureReply {
    pub ok: bool,
    #[serde(default)]
    pub applied: ProfilesConfigureApplied,
    #[serde(default)]
    pub confirm_required: bool,
    pub confirm_message: Option<String>,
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
    pub state: Option<String>,
    pub last_run_at: Option<String>,
    pub last_status: Option<String>,
    pub last_error: Option<String>,
    pub last_fire_error: Option<String>,
    pub last_delivery_error: Option<String>,
    pub deliver: Option<String>,
    #[serde(default)]
    pub prompt_preview: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct CronListReply {
    pub scoped: Option<String>,
    pub gateway_running: Option<bool>,
    pub jobs: Option<Vec<CronJob>>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct CronManageReply {
    pub success: Option<bool>,
    pub error: Option<String>,
    pub job: Option<Box<CronJob>>,
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CronSubmitReply {
    pub session_id: String,
    pub admission_id: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct CronStatusReply {
    pub status: String,
    pub result: Option<(bool, String, String, Option<String>)>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct InboxItem {
    pub session_id: String,
    pub job_id: String,
    pub job_name: String,
    pub delivered_at: f64,
    pub preview: String,
    pub unread: bool,
    pub running: bool,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct InboxListReply {
    pub items: Vec<InboxItem>,
    pub unread_count: usize,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct InboxReadReply {
    pub session_id: String,
    pub unread: bool,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SessionListRow {
    pub session_id: String,
    pub id: String,
    pub resolved_id: Option<String>,
    #[serde(default)]
    pub title: String,
    pub root_title: Option<String>,
    pub source: Option<String>,
    pub started_at: Option<f64>,
    #[serde(default)]
    pub message_count: u64,
    #[serde(default)]
    pub running: bool,
    pub model: Option<String>,
    pub preview: Option<String>,
    pub last_reply: Option<String>,
    pub last_active_at: Option<f64>,
    pub pinned: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SessionListReply {
    #[serde(default)]
    pub sessions: Vec<SessionListRow>,
    pub scope: SessionScope,
    pub next_cursor: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SessionMutateReply {
    pub branched_session_id: Option<String>,
    pub session_id: String,
    pub operation: String,
    pub revision: Option<u64>,
    pub execution_generation: Option<u64>,
    pub status: Option<String>,
    pub title: Option<String>,
    pub pinned: Option<bool>,
    pub unread: Option<bool>,
    pub archived: Option<bool>,
    pub model: Option<String>,
    pub provider: Option<String>,
    pub deleted_ids: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ModelOptionProvider {
    pub slug: String,
    pub name: String,
    #[serde(default)]
    pub models: Vec<String>,
    #[serde(default)]
    pub is_current: bool,
    #[serde(default)]
    pub is_user_defined: bool,
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default)]
    pub authenticated: bool,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ModelOptionsReply {
    #[serde(default)]
    pub providers: Vec<ModelOptionProvider>,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub provider: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct MessageReactReply {
    pub row_id: u64,
    #[serde(default)]
    pub reactions: Vec<MessageReaction>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ImageAttachReply {
    pub attached: bool,
    pub path: Option<String>,
    pub mime: Option<String>,
    pub name: Option<String>,
    pub bytes: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct FileAttachReply {
    pub attached: bool,
    pub name: String,
    pub path: String,
    pub ref_path: String,
    pub ref_text: String,
    #[serde(default)]
    pub uploaded: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum McpRuntimeStatus {
    Connected,
    Disabled,
    Connecting,
    Failed,
    Lazy,
    Configured,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct McpServerRow {
    pub name: String,
    #[serde(default)]
    pub transport: String,
    #[serde(default)]
    pub tools: u64,
    #[serde(default)]
    pub connected: bool,
    #[serde(default)]
    pub disabled: bool,
    pub status: McpRuntimeStatus,
    #[serde(default)]
    pub source: String,
    pub plugin: Option<String>,
    #[serde(default)]
    pub needs_auth: bool,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct McpServersStatusReply {
    #[serde(default)]
    pub servers: Vec<McpServerRow>,
    #[serde(default)]
    pub checked_at: u64,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct CommandCategory {
    pub name: String,
    #[serde(default)]
    pub pairs: Vec<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SkillCatalogEntry {
    #[serde(default)]
    pub usage: u64,
    #[serde(default)]
    pub origin: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct CommandsCatalogReply {
    #[serde(default)]
    pub pairs: Vec<Vec<String>>,
    #[serde(default)]
    pub categories: Vec<CommandCategory>,
    #[serde(default)]
    pub skills: BTreeMap<String, SkillCatalogEntry>,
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
    pub provider: Option<String>,
    pub title: Option<String>,
    pub profile_name: Option<String>,
    pub last_active_at: Option<f64>,
    #[serde(default)]
    pub version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct TranscriptRow {
    #[serde(default)]
    pub row_kind: Option<String>,
    pub role: String,
    pub row_id: Option<u64>,
    pub text: Option<String>,
    pub reasoning: Option<String>,
    pub name: Option<String>,
    pub args: Option<Value>,
    pub context: Option<String>,
    #[serde(alias = "content")]
    pub result: Option<String>,
    pub timestamp: Option<f64>,
    pub display_kind: Option<String>,
    pub display_metadata: Option<Value>,
    #[serde(default)]
    pub reactions: Option<Vec<MessageReaction>>,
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
    #[serde(default)]
    pub messages_omitted: bool,
    pub display_messages: Option<Vec<TranscriptRow>>,
    #[serde(default)]
    pub pending: Vec<PendingPrompt>,
    #[serde(default)]
    pub queue_held: bool,
    #[serde(default)]
    pub prompts: Vec<SnapshotPrompt>,
    #[serde(default)]
    pub open_requests: Option<Vec<OpenRequest>>,
    #[serde(default)]
    pub todo_state: Option<TodoUpdated>,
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
    pub subagent_id: Option<String>,
    pub available: Option<bool>,
    #[serde(default)]
    pub rows: Vec<TranscriptRow>,
    pub next_cursor: Option<String>,
    pub reset: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PromptTarget {
    pub profile: String,
    pub session_id: String,
    pub admission_id: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct PromptSubmitReply {
    pub admission_id: String,
    pub status: String,
    pub outcome: Option<String>,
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
        CallKind::ProfilesConfigure => from_value(value).map(Reply::ProfilesConfigure),
        CallKind::CronList => from_value(value).map(Reply::CronList),
        CallKind::CronManage => from_value(value).map(Reply::CronManage),
        CallKind::CronSubmit => from_value(value).map(Reply::CronSubmit),
        CallKind::CronStatus => from_value(value).map(Reply::CronStatus),
        CallKind::CronCancel => from_value(value["ok"].clone()).map(|ok| Reply::CronCancel { ok }),
        CallKind::InboxList => from_value(value).map(Reply::InboxList),
        CallKind::InboxRead => from_value(value).map(Reply::InboxRead),
        CallKind::PluginsList => from_value(value).map(Reply::PluginsList),
        CallKind::SessionList => from_value(value).map(Reply::SessionList),
        CallKind::SessionCreate => from_value(value).map(|s| Reply::SessionCreate(Box::new(s))),
        CallKind::SessionResume => from_value(value).map(|s| Reply::SessionResume(Box::new(s))),
        CallKind::SessionEventsSince => decode_events_since(value).map(Reply::SessionEventsSince),
        CallKind::SessionInterrupt => from_value(value).map(Reply::SessionInterrupt),
        CallKind::SessionSteer => from_value(value).map(Reply::SessionSteer),
        CallKind::ClarifyLock => from_value(value).map(Reply::ClarifyLock),
        CallKind::CompleteSlash => from_value(value).map(Reply::CompleteSlash),
        CallKind::SlashExec => from_value(value).map(Reply::SlashExec),
        CallKind::CommandResolve => from_value(value).map(Reply::CommandResolve),
        CallKind::SessionTranscript => from_value(value).map(Reply::SessionTranscript),
        CallKind::SessionInfo => from_value(value).map(Reply::SessionInfo),
        CallKind::SessionStats => from_value(value).map(Reply::SessionStats),
        CallKind::ContextBreakdown => from_value(value).map(Reply::ContextBreakdown),
        CallKind::SubagentList => from_value(value).map(Reply::SubagentList),
        CallKind::SubagentTail => from_value(value).map(Reply::SubagentTail),
        CallKind::ProfilesDescribe => from_value(value).map(Reply::ProfilesDescribe),
        CallKind::SessionExport => decode_export(value),
        CallKind::SessionMutate => from_value(value).map(Reply::SessionMutate),
        CallKind::ModelOptions => from_value(value).map(Reply::ModelOptions),
        CallKind::PromptSubmit => from_value(value).map(Reply::PromptSubmit),
        CallKind::PromptResumeQueue => from_value(value).map(Reply::PromptResumeQueue),
        CallKind::ApprovalRespond => from_value(value).map(Reply::ApprovalRespond),
        CallKind::ClarifyRespond => from_value(value).map(Reply::ClarifyRespond),
        CallKind::MessageReact => from_value(value).map(Reply::MessageReact),
        CallKind::ImageAttachBytes => from_value(value).map(Reply::ImageAttachBytes),
        CallKind::FileAttach => from_value(value).map(Reply::FileAttach),
        CallKind::McpServersStatus => from_value(value).map(Reply::McpServersStatus),
        CallKind::CommandsCatalog => from_value(value).map(Reply::CommandsCatalog),
    }
}

fn decode_export(value: Value) -> Result<Reply, RpcError> {
    #[derive(Deserialize)]
    struct Export {
        format: String,
        content: String,
    }
    let export: Export = from_value(value)?;
    if export.format != "md" || export.content.is_empty() {
        return Err(RpcError {
            code: RPC_ERR_DECODE,
            message: "Expected a Markdown transcript".to_owned(),
            data: None,
        });
    }
    Ok(Reply::SessionExport(export.content))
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
        data: None,
    }
}

fn to_json<T: Serialize>(value: &T) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

fn is_false(value: &bool) -> bool {
    !*value
}
