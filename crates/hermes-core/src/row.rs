#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RowId(pub(crate) u64);

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub id: RowId,
    pub body: RowBody,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RowBody {
    User {
        submission_id: String,
        text: String,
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
    Ask {
        prompt_id: String,
        generation: u64,
        question: Question,
        settled: bool,
    },
}

#[derive(Debug, Clone, PartialEq)]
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
}

#[derive(Debug, Clone, PartialEq)]
pub struct ToolCall {
    pub call_id: String,
    pub name: String,
    pub context: String,
    pub outcome: ToolOutcome,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ToolOutcome {
    Running,
    Succeeded { seconds: f64 },
    Failed { seconds: f64 },
}
