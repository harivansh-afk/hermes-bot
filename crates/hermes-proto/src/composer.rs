use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ResolvedCommand {
    pub canonical: String,
    pub description: String,
    pub category: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SteerParams {
    pub profile: String,
    pub session_id: String,
    pub execution_generation: u64,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SteerReply {
    pub status: String,
    pub execution_generation: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SlashExecParams {
    pub profile: String,
    pub session_id: String,
    pub command: String,
    pub ask_owner: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum SlashExecReply {
    Exec {
        output: String,
    },
    #[serde(alias = "skill")]
    Send {
        message: String,
        display: String,
        notice: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SlashParams {
    pub profile: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SlashReply {
    pub items: Vec<SlashItem>,
    pub replace_from: usize,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SlashItem {
    pub text: String,
    pub meta: String,
    pub kind: Option<String>,
}
