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
    pub pinned: bool,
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
    pub is_default: bool,
    pub look_shape: String,
    pub look_color: String,
    pub hidden: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatSummary {
    pub id: String,
    pub title: String,
    pub preview: String,
    pub last_active_unix: Option<i64>,
    pub pinned: bool,
    pub unread: bool,
    pub running: bool,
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelChoice {
    pub label: String,
    pub model: String,
    pub provider: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Routine {
    pub id: String,
    pub name: String,
    pub schedule: String,
    pub enabled: bool,
    pub next_run: Option<String>,
    pub state: String,
    pub last_run: Option<String>,
    pub last_status: Option<String>,
    pub prompt_preview: String,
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
