use std::collections::BTreeMap;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq)]
pub struct Envelope {
    pub session_id: Option<String>,
    pub seq: Option<u64>,
    pub replay_epoch: Option<String>,
    pub execution_generation: Option<u64>,
    pub admission_id: Option<String>,
    pub event: Event,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    GatewayReady(GatewayReady),
    SessionInfo(SessionInfo),
    SessionUsage(SessionUsage),
    SessionUpdated(SessionUpdated),
    SessionTitle(SessionTitle),
    AgentStep(AgentStep),
    MessageStart(MessageStart),
    MessageDelta(MessageDelta),
    MessageInterim(MessageInterim),
    MessageComplete(MessageComplete),
    QueueCancelled(String),
    ThinkingDelta(ThinkingDelta),
    ToolGenerating(ToolGenerating),
    ToolStart(ToolStart),
    ToolComplete(ToolComplete),
    ApprovalRequest(ApprovalRequest),
    ApprovalSettled(PromptSettled),
    ClarifyRequest(ClarifyRequest),
    ClarifySettled(PromptSettled),
    RequestCancel(RequestCancel),
    TodoUpdated(TodoUpdated),
    Subagent(SubagentEvent),
    MessageReaction(MessageReactionEvent),
    CronChanged,
    SkillsChanged,
    SessionReclaimed(String),
    SessionReplayGap(SessionReplayGap),
    SessionsChanged(SessionsChanged),
    AgentPrint(AgentPrint),
    StatusUpdate(StatusUpdate),
    Error(ErrorEvent),
    Unknown(String),
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct GatewayReady {
    pub replay_epoch: String,
    pub heartbeat: bool,
    pub resumed_handshake: bool,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SessionInfo {
    pub running: Option<bool>,
    pub revision: Option<u64>,
    pub execution_generation: Option<u64>,
    pub pending: Option<Vec<PendingPrompt>>,
    pub queue_held: Option<bool>,
    pub title: Option<String>,
    pub model: Option<String>,
    pub provider: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SessionUsage {
    pub usage: Option<TokenUsage>,
    pub context_tokens: Option<u64>,
    pub context_length: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct TokenUsage {
    pub model: String,
    pub input: u64,
    pub output: u64,
    pub total: u64,
    pub context_estimated: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SessionUpdated {
    pub session_id: Option<String>,
    pub operation: Option<String>,
    pub revision: Option<u64>,
    pub execution_generation: Option<u64>,
    pub title: Option<String>,
    pub pinned: Option<bool>,
    pub unread: Option<bool>,
    pub archived: Option<bool>,
    pub model: Option<String>,
    pub provider: Option<String>,
    pub status: Option<String>,
    pub deleted_ids: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SessionTitle {
    pub session_id: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct RequestCancel {
    pub id: String,
    pub method: String,
    #[serde(default)]
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TodoItem {
    pub id: String,
    pub content: String,
    pub status: String,
    #[serde(default)]
    pub parent: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct TodoUpdated {
    #[serde(default)]
    pub todos: Vec<TodoItem>,
    #[serde(default)]
    pub revision: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubagentEventKind {
    SpawnRequested,
    Start,
    Progress,
    Thinking,
    Tool,
    Complete,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SubagentEvent {
    pub kind: SubagentEventKind,
    pub goal: String,
    pub subagent_id: Option<String>,
    pub child_session_id: Option<String>,
    pub delegation_id: Option<String>,
    pub status: Option<String>,
    pub summary: Option<String>,
    pub tool_name: Option<String>,
    pub text: Option<String>,
    pub duration_seconds: Option<f64>,
}

#[derive(Deserialize)]
struct RawSubagentEvent {
    #[serde(default)]
    goal: String,
    subagent_id: Option<String>,
    child_session_id: Option<String>,
    delegation_id: Option<String>,
    status: Option<String>,
    summary: Option<String>,
    tool_name: Option<String>,
    text: Option<String>,
    duration_seconds: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MessageReaction {
    pub emoji: String,
    pub author: String,
    #[serde(default)]
    pub at: Option<f64>,
    #[serde(default)]
    pub seen: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct MessageReactionEvent {
    pub row_id: u64,
    #[serde(default)]
    pub reactions: Vec<MessageReaction>,
    pub role: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ClarifyBatchQuestion {
    pub qid: String,
    pub question: String,
    #[serde(default)]
    pub choices: Vec<String>,
    #[serde(default)]
    pub multi_select: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ClarifyBatchRequest {
    pub session_id: String,
    #[serde(default)]
    pub questions: Vec<ClarifyBatchQuestion>,
    #[serde(default)]
    pub answers: BTreeMap<String, Option<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct SecretRequest {
    pub session_id: String,
    pub env_var: String,
    pub prompt: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct SudoRequest {
    pub session_id: String,
    #[serde(default)]
    pub command: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct PendingPrompt {
    pub admission_id: String,
    pub status: String,
    #[serde(default)]
    pub steering: bool,
    pub input_id: String,
    pub sequence: u64,
    pub text: String,
    #[serde(default)]
    pub controls: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct AgentStep {
    pub iteration: u64,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct MessageStart {
    pub turn_id: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct MessageDelta {
    pub turn_id: String,
    pub segment: u64,
    pub offset: u64,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct MessageInterim {
    pub turn_id: String,
    pub segment: u64,
    pub text: String,
    pub already_streamed: bool,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct MessageComplete {
    pub text: String,
    pub reasoning: Option<String>,
    pub status: String,
    pub outcome: String,
    pub persisted_turn: Option<PersistedTurn>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct PersistedTurn {
    pub submission_id: Option<String>,
    pub user_row_id: Option<u64>,
    pub final_assistant_row_id: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ThinkingDelta {
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ToolGenerating {
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ToolStart {
    pub tool_call_id: String,
    pub name: String,
    pub args: Value,
    pub context: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ToolComplete {
    pub tool_call_id: String,
    pub name: String,
    pub args: Value,
    pub context: String,
    pub result: String,
    pub is_error: bool,
    pub duration_s: f64,
    pub image_path: Option<String>,
    pub inline_diff: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ApprovalRequest {
    pub prompt_id: String,
    pub execution_generation: u64,
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub choices: Vec<String>,
    pub timeout_s: Option<u64>,
    pub edit: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ClarifyRequest {
    pub prompt_id: String,
    pub execution_generation: u64,
    pub question: String,
    #[serde(default)]
    pub choices: Vec<String>,
    #[serde(default)]
    pub multi_select: bool,
    pub timeout_s: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct PromptSettled {
    pub prompt_id: String,
    pub execution_generation: u64,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SessionReplayGap {
    pub latest_seq: Option<u64>,
    pub replay_epoch: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SessionsChanged {
    pub broadcast_id: Option<String>,
    #[serde(default)]
    pub profiles: Vec<String>,
    #[serde(default)]
    pub changes: Vec<SessionChange>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SessionChange {
    pub profile: String,
    #[serde(default)]
    pub session_ids: Vec<String>,
    #[serde(default)]
    pub deleted_ids: Vec<String>,
    #[serde(default)]
    pub full_refresh: bool,
    #[serde(default)]
    pub tree_changed: bool,
    pub seq: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct AgentPrint {
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct StatusUpdate {
    pub kind: Option<String>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ErrorEvent {
    pub message: String,
    pub code: Option<String>,
    pub error_surface: Option<Value>,
}

#[derive(Deserialize)]
struct RawEnvelope {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    payload: Value,
    session_id: Option<String>,
    seq: Option<u64>,
    replay_epoch: Option<String>,
    execution_generation: Option<u64>,
    admission_id: Option<String>,
}

impl Envelope {
    pub(crate) fn from_params(params: Value) -> serde_json::Result<Self> {
        let raw: RawEnvelope = serde_json::from_value(params)?;
        Ok(Self {
            session_id: raw.session_id,
            seq: raw.seq,
            replay_epoch: raw.replay_epoch,
            execution_generation: raw.execution_generation,
            admission_id: raw.admission_id,
            event: Event::from_parts(raw.kind, raw.payload)?,
        })
    }
}

impl Event {
    fn from_parts(kind: String, payload: Value) -> serde_json::Result<Self> {
        if let Some(subagent) = subagent_kind(kind.as_str()) {
            return decode_subagent(subagent, payload).map(Self::Subagent);
        }
        match kind.as_str() {
            "gateway.ready" => typed(payload).map(Self::GatewayReady),
            "session.info" => typed(payload).map(Self::SessionInfo),
            "session.usage" => typed(payload).map(Self::SessionUsage),
            "session.updated" => typed(payload).map(Self::SessionUpdated),
            "session.title" => typed(payload).map(Self::SessionTitle),
            "agent.step" => typed(payload).map(Self::AgentStep),
            "message.start" => typed(payload).map(Self::MessageStart),
            "message.delta" => typed(payload).map(Self::MessageDelta),
            "message.interim" => typed(payload).map(Self::MessageInterim),
            "message.complete"
                if payload["outcome"] == "cancelled" && payload["status"].is_null() =>
            {
                typed(payload["admission_id"].clone()).map(Self::QueueCancelled)
            }
            "message.complete" => typed(payload).map(Self::MessageComplete),
            "thinking.delta" => typed(payload).map(Self::ThinkingDelta),
            "tool.generating" => typed(payload).map(Self::ToolGenerating),
            "tool.start" => typed(payload).map(Self::ToolStart),
            "tool.complete" => typed(payload).map(Self::ToolComplete),
            _ => extra_event(kind, payload),
        }
    }
}

fn extra_event(kind: String, payload: Value) -> serde_json::Result<Event> {
    match kind.as_str() {
        "approval.request" => typed(payload).map(Event::ApprovalRequest),
        "approval.settled" => typed(payload).map(Event::ApprovalSettled),
        "clarify.request" => typed(payload).map(Event::ClarifyRequest),
        "clarify.settled" => typed(payload).map(Event::ClarifySettled),
        "request.cancel" => typed(payload).map(Event::RequestCancel),
        "todo.updated" => typed(payload).map(Event::TodoUpdated),
        "message.reaction" => typed(payload).map(Event::MessageReaction),
        "cron.changed" => Ok(Event::CronChanged),
        "skills.changed" => Ok(Event::SkillsChanged),
        "session.reclaimed" => {
            typed(payload["stored_session_id"].clone()).map(Event::SessionReclaimed)
        }
        "session.replay_gap" => typed(payload).map(Event::SessionReplayGap),
        "sessions.changed" => typed(payload).map(Event::SessionsChanged),
        "agent.print" => typed(payload).map(Event::AgentPrint),
        "status.update" => typed(payload).map(Event::StatusUpdate),
        "error" => typed(payload).map(Event::Error),
        _ => Ok(Event::Unknown(kind)),
    }
}

fn subagent_kind(kind: &str) -> Option<SubagentEventKind> {
    match kind {
        "subagent.spawn_requested" => Some(SubagentEventKind::SpawnRequested),
        "subagent.start" => Some(SubagentEventKind::Start),
        "subagent.progress" => Some(SubagentEventKind::Progress),
        "subagent.thinking" => Some(SubagentEventKind::Thinking),
        "subagent.tool" => Some(SubagentEventKind::Tool),
        "subagent.complete" => Some(SubagentEventKind::Complete),
        _ => None,
    }
}

fn decode_subagent(kind: SubagentEventKind, payload: Value) -> serde_json::Result<SubagentEvent> {
    let raw: RawSubagentEvent = typed(payload)?;
    Ok(SubagentEvent {
        kind,
        goal: raw.goal,
        subagent_id: raw.subagent_id,
        child_session_id: raw.child_session_id,
        delegation_id: raw.delegation_id,
        status: raw.status,
        summary: raw.summary,
        tool_name: raw.tool_name,
        text: raw.text,
        duration_seconds: raw.duration_seconds,
    })
}

fn typed<T: DeserializeOwned>(payload: Value) -> serde_json::Result<T> {
    serde_json::from_value(payload)
}
