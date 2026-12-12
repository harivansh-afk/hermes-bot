use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct RowId(pub(crate) u64);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Row {
    pub id: RowId,
    #[serde(default)]
    pub at_unix: Option<i64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reactions: Vec<Reaction>,
    pub body: RowBody,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attachment {
    pub name: String,
    pub mime: String,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reaction {
    pub emoji: String,
    pub author: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SubagentStatus {
    Queued,
    Running,
    Completed,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChecklistStatus {
    Pending,
    InProgress,
    Completed,
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChecklistItem {
    pub id: String,
    pub content: String,
    pub status: ChecklistStatus,
    #[serde(default)]
    pub parent: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClarifyItem {
    pub qid: String,
    pub question: String,
    #[serde(default)]
    pub choices: Vec<String>,
    #[serde(default)]
    pub multi_select: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MaskedKind {
    Secret,
    Sudo,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Step {
    Reasoning { text: String },
    Tool(ToolCall),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActivityLine {
    pub label: String,
    pub since: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum RowBody {
    User {
        submission_id: String,
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        attachments: Vec<Attachment>,
    },
    Reasoning {
        text: String,
    },
    Tools {
        calls: Vec<ToolCall>,
    },
    Assistant {
        turn_id: String,
        segment: u64,
        text: String,
        streaming: bool,
    },
    Failed {
        text: String,
    },
    Routine {
        name: String,
        text: String,
    },
    Relay {
        from: String,
        text: String,
    },
    Ask {
        prompt_id: String,
        #[serde(skip)]
        attempt: u32,
        generation: u64,
        question: Question,
        settled: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        answer: Option<String>,
    },
    Subagent {
        id: String,
        title: String,
        status: SubagentStatus,
    },
    Checklist {
        revision: u64,
        items: Vec<ChecklistItem>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Question {
    Approval {
        command: String,
        description: String,
        choices: Vec<String>,
    },
    Clarify {
        question: String,
        choices: Vec<String>,
        multi_select: bool,
    },
    ClarifyBatch {
        questions: Vec<ClarifyItem>,
        #[serde(default)]
        outcome: Option<hermes_proto::BatchOutcome>,
        #[serde(default)]
        answers: BTreeMap<String, Option<String>>,
    },
    Masked {
        kind: MaskedKind,
        label: String,
        detail: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolCall {
    pub call_id: String,
    pub name: String,
    pub context: String,
    pub outcome: ToolOutcome,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum ToolOutcome {
    Running,
    Succeeded { seconds: f64 },
    Failed { seconds: f64 },
}
