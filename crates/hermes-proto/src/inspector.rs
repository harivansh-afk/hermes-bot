use serde::Deserialize;

use crate::event::TokenUsage;

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SessionDetails {
    pub profile_name: String,
    pub model: Option<String>,
    pub provider: Option<String>,
    pub usage: Option<TokenUsage>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SessionStats {
    pub model: String,
    pub provider: String,
    pub fallback_model: Option<String>,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub total_tokens: u64,
    pub reasoning_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
    pub api_calls: u64,
    pub compression_count: u64,
    pub tokens_per_s: Option<f64>,
    pub avg_latency_s: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ContextBreakdown {
    pub context_used: u64,
    pub context_max: u64,
    pub context_estimated: bool,
    pub categories: Vec<ContextCategory>,
    pub estimated_total: u64,
    #[serde(default)]
    pub context_files: Vec<ContextFile>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ContextCategory {
    pub label: String,
    pub tokens: u64,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ContextFile {
    pub label: String,
    pub status: String,
    pub est_tokens: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ProfileDetails {
    pub name: String,
    pub description: String,
    pub soul: String,
    pub model: ProfileModel,
    pub toolsets: Vec<ProfileItem>,
    pub skills: Vec<ProfileItem>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ProfileModel {
    pub default: String,
    pub provider: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ProfileItem {
    pub name: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SubagentList {
    pub subagents: Vec<LiveSubagent>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct LiveSubagent {
    pub subagent_id: String,
    pub goal: Option<String>,
    pub model: Option<String>,
    pub status: Option<String>,
    pub last_tool: Option<String>,
    pub tool_count: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SubagentTail {
    pub subagent_id: String,
    pub available: bool,
    pub text: String,
    pub truncated: bool,
}
