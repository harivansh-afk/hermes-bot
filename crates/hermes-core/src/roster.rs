use serde::{Deserialize, Serialize};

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
    pub section: Option<String>,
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
}
