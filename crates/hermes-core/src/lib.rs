mod chat;
mod client;
mod meta;
mod partial;
mod plain;
mod roster;
mod row;
mod schedule;
mod session;
mod spoken;
mod working;

pub use client::queue::{QueueAction, QueueItem, QueueOp};
pub use client::routines::{RoutineHttp, RoutineOperation};
pub use client::{ChatCopy, Client, Effect, Input, Tag};
pub use hermes_proto::{decode_multi_answer, encode_multi_answer};
pub use partial::close_open_markdown;
pub use plain::plain_text;
pub use roster::{
    Attention, BotSummary, ChatSummary, Creation, Link, McpServer, McpStatus, ModelChoice,
    ModelConfirm, Plugin, ReactionTarget, Routine, RoutineExecution, RoutineReceipt, RoutineState,
    SavedBot, SavedRoster, ServerReply, SlashCommand,
};
pub use row::{
    ActivityLine, Attachment, ChecklistItem, ChecklistStatus, ClarifyItem, MaskedKind, Question,
    Reaction, Row, RowBody, RowId, Step, SubagentStatus, ToolCall, ToolOutcome,
};
pub use schedule::schedule_words;
pub use session::{Activity, Applied, Session};
pub use working::{THINKING_PHRASE, working_phrase};
