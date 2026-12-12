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

pub use client::inbox::Inbox;
pub use hermes_proto::{BatchOutcome, InboxItem};

pub use client::history::History;
pub use client::queue::{QueueAction, QueueItem, QueueOp};
pub use client::routines::{
    RoutineEdit, RoutineEditRequest, RoutineEditResult, RoutineHttp, RoutineOperation,
};
pub use client::{ChatCopy, Client, Effect, Input, MAX_ATTACHMENTS, Submission, Tag, UploadChip};
pub use client::{ComposerAction, TurnTarget};
pub use client::{InspectTarget, Inspection};
pub use hermes_proto::{RoutineDetail, RoutineDraft};
pub use hermes_proto::{decode_multi_answer, encode_multi_answer};
pub use meta::BotLook;
pub use partial::close_open_markdown;
pub use plain::plain_text;
pub use roster::{
    Attention, BotSummary, ChatSummary, Creation, Link, McpServer, McpStatus, ModelCatalog,
    ModelChoice, ModelConfirm, Plugin, ReactionTarget, Routine, RoutineExecution, RoutineReceipt,
    RoutineState, SavedBot, SavedRoster, ServerReply, SlashCommand,
};
pub use row::{
    ActivityLine, Attachment, ChecklistItem, ChecklistStatus, ClarifyItem, MaskedKind, Question,
    Reaction, Row, RowBody, RowId, Step, SubagentStatus, ToolCall, ToolOutcome,
};
pub use schedule::schedule_words;
pub use session::{Activity, Applied, Session, attachment_mime};
pub use working::{THINKING_PHRASE, working_phrase};
