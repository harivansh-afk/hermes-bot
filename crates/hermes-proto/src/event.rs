use serde::Deserialize;
use serde::de::DeserializeOwned;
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
    AgentStep(AgentStep),
    MessageStart(MessageStart),
    MessageDelta(MessageDelta),
    MessageComplete(MessageComplete),
    ThinkingDelta(ThinkingDelta),
    ToolGenerating(ToolGenerating),
    ToolStart(ToolStart),
    ToolComplete(ToolComplete),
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
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct PendingPrompt {
    pub admission_id: String,
    pub input_id: String,
    pub sequence: u64,
    pub text: String,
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
pub struct MessageComplete {
    pub text: String,
    pub reasoning: Option<String>,
    pub status: String,
    pub outcome: String,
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
        Ok(match kind.as_str() {
            "gateway.ready" => Self::GatewayReady(typed(payload)?),
            "session.info" => Self::SessionInfo(typed(payload)?),
            "agent.step" => Self::AgentStep(typed(payload)?),
            "message.start" => Self::MessageStart(typed(payload)?),
            "message.delta" => Self::MessageDelta(typed(payload)?),
            "message.complete" => Self::MessageComplete(typed(payload)?),
            "thinking.delta" => Self::ThinkingDelta(typed(payload)?),
            "tool.generating" => Self::ToolGenerating(typed(payload)?),
            "tool.start" => Self::ToolStart(typed(payload)?),
            "tool.complete" => Self::ToolComplete(typed(payload)?),
            _ => Self::Unknown(kind),
        })
    }
}

fn typed<T: DeserializeOwned>(payload: Value) -> serde_json::Result<T> {
    serde_json::from_value(payload)
}
