use hermes_proto::{Json, RpcError};
use serde::{Deserialize, Serialize};

use crate::row::RowId;
use crate::session::Activity;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedRoster {
    pub selected: Option<String>,
    pub bots: Vec<SavedBot>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedBot {
    pub profile: String,
    pub name: String,
    pub preview: String,
    pub last_active_unix: Option<i64>,
    pub stored_session: Option<String>,
    pub unread: bool,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub look_shape: String,
    #[serde(default)]
    pub look_color: String,
    #[serde(default)]
    pub look_extras: Vec<String>,
    #[serde(default)]
    pub pinned: Option<bool>,
    #[serde(default)]
    pub pin_order: Option<u64>,
    #[serde(default)]
    pub section_id: Option<String>,
    #[serde(default)]
    pub section_name: Option<String>,
    #[serde(default)]
    pub hidden: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BotSummary {
    pub profile: String,
    pub name: String,
    pub preview: String,
    pub last_active_unix: Option<i64>,
    pub activity: Activity,
    pub attention: Attention,
    pub pinned: bool,
    pub pin_order: Option<u64>,
    pub section: Option<String>,
    pub description: String,
    pub model: String,
    pub provider: String,
    pub is_default: bool,
    pub look_shape: String,
    pub look_color: String,
    pub look_extras: Vec<String>,
    pub hidden: bool,
    pub bot_chat_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatSummary {
    pub id: String,
    pub title: String,
    pub preview: String,
    pub last_active_unix: Option<i64>,
    pub pinned: bool,
    pub unread: bool,
    pub activity: Activity,
    pub is_bot_chat: bool,
    pub model: String,
    pub source: String,
}

impl ChatSummary {
    pub fn is_chat(&self) -> bool {
        self.is_bot_chat
            || !matches!(
                self.source.as_str(),
                "cron" | "kanban" | "worker" | "subagent"
            )
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ModelChoice {
    pub model: String,
    pub provider: String,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub enum ModelCatalog {
    #[default]
    Loading,
    Ready(Vec<ModelChoice>),
    Failed,
}

impl ModelCatalog {
    pub fn choices(&self) -> &[ModelChoice] {
        match self {
            Self::Ready(choices) => choices,
            Self::Loading | Self::Failed => &[],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelConfirm {
    pub profile: String,
    pub model: String,
    pub provider: String,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RoutineState {
    #[default]
    Scheduled,
    Paused,
    Running,
    Completed,
    Error,
}

impl RoutineState {
    pub fn parse(raw: Option<&str>, enabled: bool) -> Self {
        match raw.map(str::trim) {
            Some("scheduled") => Self::Scheduled,
            Some("paused") => Self::Paused,
            Some("running") => Self::Running,
            Some("completed") => Self::Completed,
            Some("error") => Self::Error,
            _ if enabled => Self::Scheduled,
            _ => Self::Paused,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Scheduled => "scheduled",
            Self::Paused => "paused",
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Error => "error",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Scheduled => "Active",
            Self::Paused => "Paused",
            Self::Running => "Running",
            Self::Completed => "Completed",
            Self::Error => "Error",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Routine {
    pub id: String,
    pub name: String,
    pub schedule: String,
    pub enabled: bool,
    pub next_run: Option<String>,
    pub state: RoutineState,
    pub last_run: Option<String>,
    pub last_status: Option<String>,
    pub prompt_preview: String,
    pub execution: RoutineExecution,
    pub notice: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum RoutineExecution {
    #[default]
    Idle,
    Starting,
    Active {
        receipt: RoutineReceipt,
        status: String,
        stopping: bool,
    },
    Finished(String),
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RoutineReceipt {
    Admission(hermes_proto::CronSubmitReply),
    Scheduler(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpStatus {
    Connected,
    Disabled,
    Connecting,
    Failed,
    Lazy,
    Configured,
}

impl McpStatus {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Connected => "Connected",
            Self::Disabled => "Disabled",
            Self::Connecting => "Connecting",
            Self::Failed => "Failed",
            Self::Lazy => "Idle",
            Self::Configured => "Configured",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpServer {
    pub name: String,
    pub transport: String,
    pub tools: u64,
    pub status: McpStatus,
    pub needs_auth: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlashCommand {
    pub name: String,
    pub description: String,
    pub category: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plugin {
    pub name: String,
    pub version: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ServerReply {
    pub id: String,
    pub outcome: Result<Json, RpcError>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReactionTarget {
    Row(RowId),
    ServerRow(u64),
    LatestUser,
    LatestAssistant,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Creation {
    #[default]
    Idle,
    Pending {
        name: String,
    },
    Failed {
        name: String,
        message: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Attention {
    None,
    Unread,
    NeedsAnswer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    Online,
    Connecting,
    Offline,
    Refused,
}
