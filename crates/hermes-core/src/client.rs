use std::collections::{BTreeMap, VecDeque};

use hermes_proto::{
    ApprovalRespondParams, Call, ClarifyRespondParams, CommandsCatalogParams, CommandsCatalogReply,
    ConnState, CronAction, CronJob, CronListParams, CronManageParams, CronSubmitParams, Envelope,
    Event, FileAttachParams, ImageAttachBytesParams, Json, McpRuntimeStatus, McpServerRow,
    McpServersStatusParams, MessageReactParams, ModelOptionProvider, ModelOptionsParams,
    ModelOptionsReply, PluginRow, ProfileRow, ProfilesConfigureParams, ProfilesConfigureReply,
    ProfilesCreateParams, ProfilesListReply, PromptAttachment, PromptSubmitParams, Reply, RpcError,
    SessionCreateChatParams, SessionCreateParams, SessionEventsSinceParams,
    SessionEventsSinceReply, SessionInterruptParams, SessionListParams, SessionListReply,
    SessionListRow, SessionMutateParams, SessionMutateReply, SessionResumeParams, SessionScope,
    SessionSnapshot, SessionTitle, SessionUpdated, SessionsChanged,
};

use crate::chat::{
    Attach, BotChat, CHAT_TITLE, Outgoing, StagedAttachment, merge_session_lists, preview_of,
    scope_slot, sorted_chat_summaries,
};
use crate::meta::{BotLook, BotMeta, BotMetaPatch, empty_object, json_object};
use crate::roster::{
    Attention, BotSummary, ChatSummary, Creation, Link, McpServer, McpStatus, ModelCatalog,
    ModelChoice, ModelConfirm, Plugin, ReactionTarget, Routine, RoutineState, SavedBot,
    SavedRoster, ServerReply, SlashCommand,
};
use crate::row::{ActivityLine, Attachment, Row, RowBody, RowId, Step};
use crate::schedule::schedule_words;
use crate::session::{Activity, AnswerOutcome, AnswerRoute, Applied, Session};

mod composer;
mod questions;
pub use composer::{ComposerAction, TurnTarget};
mod copy;
mod inspector;
pub use inspector::{InspectTarget, Inspection};
pub(crate) mod history;
pub use copy::ChatCopy;
pub(crate) mod inbox;
pub(crate) mod queue;
pub(crate) mod routines;

const SAVED_ROWS: usize = 200;
const CREATE_OFFLINE: &str = "Hermes is offline. Try again when it reconnects.";
const CREATE_DROPPED: &str = "The connection dropped before Hermes answered.";
const ATTACH_TRIES: u8 = 2;
pub const MAX_ATTACHMENTS: usize = 6;
const ATTACH_FAILED: &str = "This chat did not load. Select it to try again.";
const RPC_ERR_METHOD_NOT_FOUND: i64 = -32601;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Tag(pub u64);

#[derive(Debug, Clone, PartialEq)]
pub struct Submission {
    pub profile: String,
    pub session_id: Option<String>,
    pub attachments: Vec<Attachment>,
    pub text: String,
    pub interrupt: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Input {
    Conn(ConnState),
    Event(Box<Envelope>),
    Reply {
        tag: Tag,
        reply: Result<Reply, RpcError>,
    },
    Tick,
    ServerRequest {
        id: String,
        method: String,
        params: Json,
    },
    Select(String),
    Send(String),
    Submit(Submission),
    Answer {
        prompt_id: String,
        choice: String,
    },
    AnswerBatch {
        prompt_id: String,
        answers: BTreeMap<String, Option<String>>,
    },
    LockAnswer {
        prompt_id: String,
        question_id: String,
        answer: Option<String>,
    },
    Interrupt,
    Composer(ComposerAction),
    Queue(queue::QueueAction),
    Create {
        name: String,
        description: String,
        look: BotLook,
    },
    Inspect(String),
    InspectSession(InspectTarget),
    InspectChild(InspectTarget, String),
    Plugins,
    ListChats(String),
    LoadOlder {
        profile: String,
        session_id: String,
    },
    CopyChat {
        profile: String,
        session_id: String,
        action: ChatCopy,
    },
    CreateChat {
        profile: String,
    },
    SelectChat {
        profile: String,
        session_id: String,
    },
    RenameChat {
        profile: String,
        session_id: String,
        title: String,
    },
    PinChat {
        profile: String,
        session_id: String,
        pinned: bool,
    },
    MarkChatUnread {
        profile: String,
        session_id: String,
        unread: bool,
    },
    DeleteChat {
        profile: String,
        session_id: String,
    },
    ListModels,
    PickModel {
        profile: String,
        model: String,
        provider: String,
        confirmed: bool,
    },
    DismissModelConfirm,
    SetLook {
        profile: String,
        look: BotLook,
    },
    PinBot {
        profile: String,
        pin_order: Option<u64>,
    },
    UnpinBot {
        profile: String,
    },
    MoveBotToSection {
        profile: String,
        section_id: Option<String>,
        section_name: Option<String>,
    },
    HideBot {
        profile: String,
    },
    ShowBot {
        profile: String,
    },
    RenameBot {
        profile: String,
        display_name: String,
    },
    PauseRoutine {
        profile: String,
        job_id: String,
    },
    ResumeRoutine {
        profile: String,
        job_id: String,
    },
    DeleteRoutine {
        profile: String,
        job_id: String,
    },
    RunRoutine {
        profile: String,
        job_id: String,
    },
    CancelRoutine {
        profile: String,
        job_id: String,
    },
    EditRoutine(routines::RoutineEditRequest),
    RoutineEdited {
        ticket: u64,
        result: Result<hermes_proto::RoutineDetail, &'static str>,
    },
    PollRoutines,
    RoutineResponse {
        request: routines::RoutineHttp,
        result: Option<hermes_proto::RoutineTrigger>,
    },
    RoutineStopped {
        request: routines::RoutineHttp,
        stopped: bool,
    },
    React {
        target: ReactionTarget,
        emoji: Option<String>,
    },
    BeginUpload {
        id: String,
        owner: (String, String),
        name: String,
    },
    UploadRead {
        id: String,
        attempt: u64,
        result: Result<(String, String), String>,
    },
    UploadProgress {
        id: String,
        attempt: u64,
        percent: u8,
    },
    RetryUpload {
        owner: (String, String),
        id: String,
        attempt: u64,
    },
    DetachAttachment {
        owner: (String, String),
        id: String,
    },
    ListCommands,
    MarkBotUnread {
        profile: String,
        unread: bool,
    },
    RefreshProfiles,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Effect {
    pub tag: Tag,
    pub call: Call,
}

const MUTATION_ATTEMPTS: u8 = 3;
const SESSION_BUSY: &str = "session_busy";

#[derive(Debug, Clone, PartialEq)]
struct MutationSpec {
    profile: String,
    session_id: String,
    operation: String,
    payload: Json,
    include_generation: bool,
    refusals: u8,
    held: bool,
}

#[derive(Debug, Clone, PartialEq)]
enum Purpose {
    LockAnswer(String, hermes_proto::ClarifyLock),
    Inspection(InspectTarget, inspector::Part),
    Profile(String),
    Profiles,
    History {
        profile: String,
        session_id: String,
    },
    CopyChat {
        profile: String,
        session_id: String,
        action: ChatCopy,
        select: bool,
    },
    Attach {
        profile: String,
        session_id: Option<String>,
        is_bot_chat: bool,
    },
    CreateChat {
        profile: String,
        select: bool,
    },
    ListChats {
        profile: String,
        pages: Vec<SessionListRow>,
        cursors: Vec<String>,
    },
    CatchUp {
        profile: String,
        session_id: String,
    },
    Submit {
        profile: String,
        session_id: String,
        submission_id: String,
    },
    Queue(queue::QueueAction),
    Mutate {
        spec: MutationSpec,
    },
    Models {
        profile: String,
        session_id: Option<String>,
    },
    PickModel {
        profile: String,
        model: String,
        provider: String,
    },
    ConfigureBot {
        profile: String,
        patch: BotMetaPatch,
        retried: bool,
    },
    ReapplyBotMeta {
        profile: String,
        patch: BotMetaPatch,
    },
    Interrupt(SessionInterruptParams),
    Answer {
        profile: String,
        session_id: String,
        prompt_id: String,
        generation: u64,
        choice: String,
    },
    Create {
        name: String,
        look: BotLook,
    },
    Created {
        name: String,
        look: BotLook,
    },
    Routines {
        profile: String,
    },
    Routine(routines::Request),
    InboxList(String),
    InboxRead(hermes_proto::SessionRead),
    Plugins,
    React {
        profile: String,
        session_id: String,
        row_id: Option<u64>,
    },
    Upload(String, u64),
    PrepareImages,
    McpServers {
        profile: String,
    },
    Commands(Option<(String, String)>),
    Steer(TurnTarget),
    CompleteSlash(String),
    SlashExec(Submission, Option<u64>),
    ResolveCommand,
}

#[derive(Debug)]
struct Bot {
    profile: String,
    name: String,
    raw_display_name: String,
    description: String,
    model: String,
    provider: String,
    verifying_model: Option<ModelChoice>,
    is_default: bool,
    bot_chat_id: Option<String>,
    bot_chat_attach: Attach,
    selected_chat: Option<String>,
    chats: Vec<BotChat>,
    live_listed: Option<Vec<SessionListRow>>,
    stored_listed: Option<Vec<SessionListRow>>,
    preview: String,
    last_active_unix: Option<i64>,
    saved_rows: Vec<Row>,
    pending_bot_outbox: Vec<Outgoing>,
    pending_meta: Vec<BotMetaPatch>,
    unread: bool,
    routines: Option<Vec<Routine>>,
    routine_owner: Option<String>,
    routine_error: Option<String>,
    inbox: Option<inbox::Inbox>,
    mcp_servers: Option<Vec<McpServer>>,
    meta: BotMeta,
}

#[derive(Debug)]
struct Upload {
    owner: (String, String),
    name: String,
    attempt: u64,
    state: UploadState,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadChip {
    pub id: String,
    pub name: String,
    pub retry: Option<u64>,
}

#[derive(Debug)]
enum UploadState {
    Reading(u8),
    Preparing(String, String),
    Sending(String),
    Failed(String),
}

#[derive(Debug)]
pub struct Client {
    inspection: Option<std::sync::Arc<Inspection>>,
    chat_copy: Option<Result<String, &'static str>>,
    uploads: BTreeMap<String, Upload>,
    seed: u64,
    link: Link,
    bots: Vec<Bot>,
    selected: Option<String>,
    calls: BTreeMap<Tag, Purpose>,
    mutations: BTreeMap<String, VecDeque<MutationSpec>>,
    next_tag: u64,
    next_submission: u64,
    submission_accepted: Option<bool>,
    next_request: u64,
    effects: Vec<Effect>,
    server_replies: Vec<ServerReply>,
    early_requests: BTreeMap<String, (hermes_proto::OpenRequest, i64)>,
    routine_http: Vec<routines::RoutineHttp>,
    routine_pending: Vec<routines::RoutineHttp>,
    edit_queue: Vec<routines::RoutineEditRequest>,
    edit_pending: Vec<routines::RoutineEditRequest>,
    edit_result: Option<routines::RoutineEditResult>,
    creation: Creation,
    plugins: Option<Vec<Plugin>>,
    models: ModelCatalog,
    model_confirm: Option<ModelConfirm>,
    model_error: Option<String>,
    commands: Vec<SlashCommand>,
    completion: Option<String>,
    command_hint: Option<String>,
    waiting_slash: Option<Submission>,
    clarify_batch: bool,
    explicit_attachments: bool,
    server_version: Option<String>,
}

impl Client {
    pub fn new(seed: u64) -> Self {
        Self {
            chat_copy: None,
            inspection: None,
            uploads: BTreeMap::new(),
            seed,
            link: Link::Connecting,
            bots: Vec::new(),
            selected: None,
            calls: BTreeMap::new(),
            mutations: BTreeMap::new(),
            next_tag: 0,
            next_submission: 0,
            submission_accepted: None,
            next_request: 0,
            effects: Vec::new(),
            server_replies: Vec::new(),
            early_requests: BTreeMap::new(),
            routine_http: Vec::new(),
            routine_pending: Vec::new(),
            edit_queue: Vec::new(),
            edit_pending: Vec::new(),
            edit_result: None,
            creation: Creation::Idle,
            plugins: None,
            models: ModelCatalog::default(),
            model_confirm: None,
            model_error: None,
            commands: Vec::new(),
            completion: None,
            command_hint: None,
            waiting_slash: None,
            clarify_batch: false,
            explicit_attachments: false,
            server_version: None,
        }
    }

    pub fn server_version(&self) -> Option<&str> {
        self.server_version.as_deref()
    }

    pub fn set_clarify_batch(&mut self, enabled: bool) {
        self.clarify_batch = enabled;
    }

    pub fn take_server_replies(&mut self) -> Vec<ServerReply> {
        std::mem::take(&mut self.server_replies)
    }

    pub fn server_reply_refused(&mut self, id: &str) {
        for session in self
            .bots
            .iter_mut()
            .flat_map(|bot| &mut bot.chats)
            .filter_map(|chat| chat.session.as_mut())
        {
            session.reopen_request(id);
        }
    }

    pub fn restore(&mut self, roster: SavedRoster) {
        self.selected = roster.selected;
        self.bots = roster.bots.into_iter().map(Bot::restored).collect();
    }

    pub fn restore_chat(&mut self, profile: &str, rows: Vec<Row>) {
        if let Some(bot) = self.bot_mut(profile) {
            bot.saved_rows = rows;
        }
    }

    pub fn saved_roster(&self) -> SavedRoster {
        SavedRoster {
            selected: self.selected.clone(),
            bots: self.bots.iter().map(Bot::saved).collect(),
        }
    }

    pub fn saved_chat(&self, profile: &str) -> Option<Vec<Row>> {
        let bot = self.bots.iter().find(|bot| bot.profile == profile)?;
        let rows = bot.bot_chat()?.session.as_ref()?.rows();
        let mut settled: Vec<Row> = rows
            .iter()
            .rev()
            .filter(|row| {
                !matches!(
                    row.body,
                    RowBody::Assistant {
                        streaming: true,
                        ..
                    }
                )
            })
            .take(SAVED_ROWS)
            .cloned()
            .collect();
        settled.reverse();
        Some(settled)
    }

    pub fn link(&self) -> Link {
        self.link
    }

    pub fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    pub fn selected_chat(&self) -> Option<&str> {
        let bot = self.selected_bot()?;
        bot.active_chat_id()
    }

    pub fn bots(&self) -> Vec<BotSummary> {
        self.bots.iter().map(Bot::summary).collect()
    }

    pub fn chats(&self, profile: &str) -> Vec<ChatSummary> {
        let Some(bot) = self.bots.iter().find(|bot| bot.profile == profile) else {
            return Vec::new();
        };
        sorted_chat_summaries(&bot.chats)
    }

    pub fn chat_activity(&self, profile: &str) -> impl Iterator<Item = (&str, Activity, &str)> {
        self.bots
            .iter()
            .find(|bot| bot.profile == profile)
            .into_iter()
            .flat_map(|bot| &bot.chats)
            .filter(|chat| chat.session.is_some())
            .map(|chat| (chat.id.as_str(), chat.activity(), chat.preview.as_str()))
    }

    pub fn models(&self) -> &ModelCatalog {
        &self.models
    }

    pub fn model_confirm(&self) -> Option<&ModelConfirm> {
        self.model_confirm.as_ref()
    }

    pub fn take_model_error(&mut self) -> Option<String> {
        self.model_error.take()
    }

    pub fn creation(&self) -> &Creation {
        &self.creation
    }

    pub fn routines(&self) -> Option<&[Routine]> {
        self.selected_bot()?.routines.as_deref()
    }

    pub fn mcp_servers(&self) -> Option<&[McpServer]> {
        self.selected_bot()?.mcp_servers.as_deref()
    }

    pub fn commands(&self) -> &[SlashCommand] {
        &self.commands
    }

    pub fn plugins(&self) -> Option<&[Plugin]> {
        self.plugins.as_deref()
    }

    pub fn draft_attachments(&self) -> Vec<Attachment> {
        let Some(chat) = self.selected_bot().and_then(Bot::active_chat) else {
            return Vec::new();
        };
        chat.draft_attachments
            .iter()
            .map(|s| s.attachment.clone())
            .collect()
    }

    fn selected_uploads(&self) -> impl Iterator<Item = (&String, &Upload)> {
        self.uploads.iter().filter(|(_, upload)| {
            self.selected() == Some(&upload.owner.0)
                && self.selected_chat() == Some(&upload.owner.1)
        })
    }

    pub fn upload_chips(&self) -> Vec<UploadChip> {
        self.selected_uploads()
            .map(|(id, upload)| {
                let (status, retry) = match &upload.state {
                    UploadState::Reading(0) => ("Queued".into(), None),
                    UploadState::Reading(100) => ("Encoding".into(), None),
                    UploadState::Reading(percent) => (format!("Reading {percent}%"), None),
                    UploadState::Preparing(..) => ("Preparing".into(), None),
                    UploadState::Sending(_) => ("Uploading".into(), None),
                    UploadState::Failed(message) => (message.clone(), Some(upload.attempt)),
                };
                UploadChip {
                    id: id.clone(),
                    name: format!("{status}: {}", upload.name),
                    retry,
                }
            })
            .collect()
    }

    pub fn active_session(&self) -> Option<&Session> {
        self.selected_bot()?.active_chat()?.session.as_ref()
    }

    pub fn steps(&self, turn: &str) -> Vec<Step> {
        self.active_session()
            .map(|session| session.steps(turn).to_vec())
            .unwrap_or_default()
    }

    pub fn current_turn(&self) -> Option<&str> {
        self.active_session().and_then(Session::current_turn)
    }

    pub fn activity(&self) -> Option<ActivityLine> {
        self.active_session().and_then(Session::activity_line)
    }

    pub fn activity_at(&self, now_ms: i64) -> Option<ActivityLine> {
        self.active_session()
            .and_then(|session| session.activity_line_at(now_ms))
    }

    pub fn rows(&self) -> Vec<Row> {
        self.build_rows(false)
    }

    pub fn rows_without_steps(&self) -> Vec<Row> {
        self.build_rows(true)
    }

    pub fn step(&mut self, input: Input, now_unix: i64) -> Vec<Effect> {
        self.step_ms(input, now_unix.saturating_mul(1000))
    }

    pub fn step_ms(&mut self, input: Input, now_ms: i64) -> Vec<Effect> {
        let now_unix = now_ms / 1000;
        let can_switch = !matches!(
            input,
            Input::Tick | Input::Event(_) | Input::ServerRequest { .. }
        );
        let previous = can_switch.then(|| {
            (
                self.selected.clone(),
                self.selected_chat().map(str::to_owned),
            )
        });
        if matches!(
            input,
            Input::Select(_) | Input::SelectChat { .. } | Input::CreateChat { .. }
        ) {
            for purpose in self.calls.values_mut() {
                if let Purpose::CreateChat { select, .. } | Purpose::CopyChat { select, .. } =
                    purpose
                {
                    *select = false;
                }
            }
        }
        self.dispatch_input(input, now_unix, now_ms);
        if !self.uploads.is_empty() {
            self.uploads.retain(|_, upload| {
                self.bots.iter().any(|bot| {
                    bot.profile == upload.owner.0
                        && bot.chats.iter().any(|chat| chat.id == upload.owner.1)
                })
            });
        }
        if previous.is_some_and(|(profile, session)| {
            profile != self.selected || session.as_deref() != self.selected_chat()
        }) {
            self.models = ModelCatalog::default();
            self.clear_inspection();
            self.cancel_completion();
        }
        std::mem::take(&mut self.effects)
    }

    fn dispatch_input(&mut self, input: Input, now_unix: i64, now_ms: i64) {
        match input {
            Input::Conn(state) => self.conn(state),
            Input::Event(envelope) => self.event(&envelope, now_unix, now_ms),
            Input::Reply { tag, reply } => self.reply(tag, reply, now_unix),
            Input::Tick => self.tick(now_ms),
            Input::ServerRequest { id, method, params } => {
                self.server_request(id, method, params, now_unix);
            }
            Input::Select(profile) => self.select(&profile),
            Input::Send(_) if self.selected_uploads().next().is_some() => {}
            Input::Send(text) if text.trim_start().starts_with('/') => {
                if let Some(profile) = self.selected.clone() {
                    self.start_slash(Submission {
                        profile,
                        session_id: self.selected_chat().map(str::to_owned),
                        attachments: self.draft_attachments(),
                        text,
                        interrupt: false,
                    });
                }
            }
            Input::Send(text) => self.send(text, None, now_unix),
            Input::Submit(draft) => self.submit(draft, now_unix),
            Input::Answer { prompt_id, choice } => self.answer(&prompt_id, choice),
            Input::AnswerBatch { prompt_id, answers } => self.answer_batch(&prompt_id, answers),
            Input::Interrupt => self.interrupt(true),
            Input::Composer(action) => self.composer_action(action),
            Input::Queue(action) => self.queue_action(action),
            Input::Create {
                name,
                description,
                look,
            } => self.create(name, description, look),
            Input::Inspect(profile) => self.inspect(profile),
            Input::InspectSession(owner) => self.inspect_session(owner),
            Input::InspectChild(owner, id) => self.inspect_child(owner, id),
            Input::Plugins => self.list_plugins(),
            other => self.dispatch_v2_input(other),
        }
    }

    fn dispatch_v2_input(&mut self, input: Input) {
        match input {
            Input::LockAnswer {
                prompt_id,
                question_id,
                answer,
            } => self.lock_answer(prompt_id, question_id, answer),
            Input::ListChats(profile) => self.list_chats(&profile),
            Input::LoadOlder {
                profile,
                session_id,
            } => {
                if self.selected() == Some(&profile) && self.selected_chat() == Some(&session_id) {
                    self.load_history(&profile, &session_id);
                }
            }
            Input::CopyChat {
                profile,
                session_id,
                action,
            } => self.copy_chat(profile, session_id, action),
            Input::CreateChat { profile } => self.create_chat(&profile),
            Input::SelectChat {
                profile,
                session_id,
            } => self.select_chat(&profile, &session_id),
            Input::RenameChat {
                profile,
                session_id,
                title,
            } => self.rename_chat(&profile, &session_id, title),
            Input::PinChat {
                profile,
                session_id,
                pinned,
            } => self.pin_chat(&profile, &session_id, pinned),
            Input::MarkChatUnread {
                profile,
                session_id,
                unread,
            } => self.mark_chat_unread(&profile, &session_id, unread),
            Input::DeleteChat {
                profile,
                session_id,
            } => self.delete_chat(&profile, &session_id),
            Input::ListModels => self.list_models(),
            Input::PickModel {
                profile,
                model,
                provider,
                confirmed,
            } => self.pick_model(profile, model, provider, confirmed),
            Input::DismissModelConfirm => self.model_confirm = None,
            Input::SetLook { profile, look } => {
                self.patch_bot_meta(&profile, BotMetaPatch::Look(look))
            }
            Input::PinBot { profile, pin_order } => {
                self.patch_bot_meta(&profile, BotMetaPatch::Pin { pin_order });
            }
            Input::UnpinBot { profile } => self.patch_bot_meta(&profile, BotMetaPatch::Unpin),
            Input::MoveBotToSection {
                profile,
                section_id,
                section_name,
            } => self.patch_bot_meta(
                &profile,
                BotMetaPatch::Section {
                    section_id,
                    section_name,
                },
            ),
            Input::HideBot { profile } => self.patch_bot_meta(&profile, BotMetaPatch::Hidden(true)),
            Input::ShowBot { profile } => {
                self.patch_bot_meta(&profile, BotMetaPatch::Hidden(false));
            }
            Input::RenameBot {
                profile,
                display_name,
            } => self.patch_bot_meta(&profile, BotMetaPatch::Rename(display_name)),
            Input::PauseRoutine { profile, job_id } => {
                self.manage_routine(CronAction::Pause, profile, job_id)
            }
            Input::ResumeRoutine { profile, job_id } => {
                self.manage_routine(CronAction::Resume, profile, job_id)
            }
            Input::DeleteRoutine { profile, job_id } => {
                self.manage_routine(CronAction::Remove, profile, job_id)
            }
            Input::RunRoutine { profile, job_id } => self.run_routine(profile, job_id),
            Input::CancelRoutine { profile, job_id } => self.cancel_routine(profile, job_id),
            Input::EditRoutine(request) => self.edit_routine(request),
            Input::RoutineEdited { ticket, result } => self.routine_edited(ticket, result),
            Input::PollRoutines => self.poll_routines(),
            Input::RoutineResponse { request, result } => self.routine_response(request, result),
            Input::RoutineStopped { request, stopped } => self.routine_stopped(request, stopped),
            Input::React { target, emoji } => self.react(target, emoji),
            Input::BeginUpload { id, owner, name } => self.begin_upload(id, owner, name),
            Input::UploadRead {
                id,
                attempt,
                result,
            } => self.upload_read(id, attempt, result),
            Input::UploadProgress {
                id,
                attempt,
                percent,
            } => {
                if let Some(upload) = self.uploads.get_mut(&id)
                    && upload.attempt == attempt
                    && let UploadState::Reading(done) = &mut upload.state
                {
                    *done = (*done).max(percent);
                }
            }
            Input::RetryUpload { owner, id, attempt } => self.retry_upload(owner, id, attempt),
            Input::DetachAttachment { owner, id } => self.detach_attachment(owner, &id),
            Input::ListCommands => self.list_commands(),
            Input::MarkBotUnread { profile, unread } => self.mark_bot_unread(&profile, unread),
            Input::RefreshProfiles => self.refresh_profiles(),
            _ => {}
        }
    }

    fn build_rows(&self, without_steps: bool) -> Vec<Row> {
        let Some(bot) = self.selected_bot() else {
            return Vec::new();
        };
        let active = bot.active_chat();
        let failed = active
            .or_else(|| bot.bot_chat())
            .is_some_and(|chat| chat.session.is_none() && chat.attach_failures >= ATTACH_TRIES);
        let mut rows = match active.and_then(|chat| chat.session.as_ref()) {
            Some(session) if without_steps => session.rows_without_steps(),
            Some(session) => session.rows().to_vec(),
            None if bot.selected_chat.is_none() || bot.selected_chat == bot.bot_chat_id => {
                if without_steps {
                    bot.saved_rows
                        .iter()
                        .filter(|row| {
                            !matches!(row.body, RowBody::Reasoning { .. } | RowBody::Tools { .. })
                        })
                        .cloned()
                        .collect()
                } else {
                    bot.saved_rows.clone()
                }
            }
            None => Vec::new(),
        };
        let queued = active
            .and_then(|chat| chat.session.as_ref())
            .into_iter()
            .flat_map(|session| {
                session
                    .pending()
                    .iter()
                    .filter(|prompt| !session.waiting(prompt))
                    .map(|prompt| {
                        (
                            prompt.input_id.clone(),
                            prompt.text.clone(),
                            Vec::new(),
                            session.submitted_at(&prompt.input_id),
                        )
                    })
            });
        let outbox = match active {
            Some(chat) => chat.outbox.as_slice(),
            None => bot.pending_bot_outbox.as_slice(),
        };
        let unsent = outbox
            .iter()
            .filter(|item| !active.is_some_and(|chat| chat.show_in_queue(item)))
            .map(|outgoing| {
                (
                    outgoing.submission_id.clone(),
                    outgoing.text.clone(),
                    outgoing.attachments.clone(),
                    Some(outgoing.at_unix),
                )
            });
        let base = rows.len();
        for (offset, (submission_id, text, attachments, at_unix)) in
            queued.chain(unsent).enumerate()
        {
            rows.push(Row {
                id: RowId(u64::MAX - offset as u64),
                at_unix,
                reactions: Vec::new(),
                body: RowBody::User {
                    submission_id,
                    text,
                    attachments,
                },
            });
        }
        if failed {
            rows.push(Row {
                id: RowId(u64::MAX - (rows.len() - base) as u64),
                at_unix: None,
                reactions: Vec::new(),
                body: RowBody::Failed {
                    text: ATTACH_FAILED.to_owned(),
                },
            });
        }
        rows
    }

    fn selected_bot(&self) -> Option<&Bot> {
        let profile = self.selected.as_deref()?;
        self.bots.iter().find(|bot| bot.profile == profile)
    }

    fn bot_mut(&mut self, profile: &str) -> Option<&mut Bot> {
        self.bots.iter_mut().find(|bot| bot.profile == profile)
    }

    fn call(&mut self, purpose: Purpose, call: Call) -> Tag {
        self.next_tag += 1;
        let tag = Tag(self.next_tag);
        self.calls.insert(tag, purpose);
        self.effects.push(Effect { tag, call });
        tag
    }

    fn next_request_id(&mut self, prefix: &str) -> String {
        self.next_request += 1;
        format!("hb-{prefix}-{:016x}-{}", self.seed, self.next_request)
    }

    fn tick(&mut self, now_ms: i64) {
        for bot in &mut self.bots {
            for chat in &mut bot.chats {
                if let Some(session) = &mut chat.session {
                    session.tick_activity(now_ms);
                }
            }
        }
    }

    fn conn(&mut self, state: ConnState) {
        self.inspection = None;
        if state != ConnState::Ready {
            self.models = ModelCatalog::Failed;
        }
        self.explicit_attachments = false;
        self.link = match (state, self.link) {
            (ConnState::Ready, _) => Link::Online,
            (ConnState::Refused, _) | (_, Link::Refused) => Link::Refused,
            (ConnState::Connecting | ConnState::Handshaking, _) => Link::Connecting,
            (ConnState::Backoff, _) => Link::Offline,
        };
        for upload in self.uploads.values_mut() {
            if !matches!(upload.state, UploadState::Failed(_)) {
                upload.state = UploadState::Failed("Disconnected".to_owned());
            }
        }
        self.routines_disconnected();
        if self.copy_pending() {
            self.chat_copy = Some(Err(CREATE_DROPPED));
        }
        self.composer_disconnected();
        if self
            .calls
            .values()
            .any(|p| matches!(p, Purpose::PickModel { .. }))
        {
            self.model_error =
                Some("Disconnected before Hermes confirmed the model change.".into());
        }
        self.calls.clear();
        self.server_replies.clear();
        self.early_requests.clear();
        self.mutations.clear();
        if let Creation::Pending { name } = &self.creation {
            self.creation = Creation::Failed {
                name: name.clone(),
                message: CREATE_DROPPED.to_owned(),
            };
        }
        for bot in &mut self.bots {
            bot.bot_chat_attach = Attach::Detached;
            for chat in &mut bot.chats {
                chat.attach = Attach::Detached;
                if let Some(session) = &mut chat.session {
                    session.pages.disconnect();
                }
                chat.attach_failures = 0;
                chat.queue.disconnected(&chat.outbox);
            }
        }
        if state == ConnState::Ready {
            self.call(Purpose::Profiles, Call::ProfilesList);
        }
    }

    fn reply(&mut self, tag: Tag, reply: Result<Reply, RpcError>, now_unix: i64) {
        let Some(purpose) = self.calls.remove(&tag) else {
            return;
        };
        if matches!(reply, Ok(Reply::RuntimeDescribe(_))) {
            self.explicit_attachments = true;
        }
        match (purpose, reply) {
            (Purpose::SlashExec(draft, generation), result) => {
                self.slash_result(draft, generation, result, now_unix)
            }
            (
                Purpose::History {
                    profile,
                    session_id,
                },
                result,
            ) => {
                self.history_reply(&profile, &session_id, tag, result);
            }
            (
                Purpose::Answer {
                    profile,
                    session_id,
                    prompt_id,
                    generation,
                    choice,
                },
                result,
            ) => {
                let status = match &result {
                    Ok(Reply::ApprovalRespond(r) | Reply::ClarifyRespond(r))
                        if r.prompt_id == prompt_id =>
                    {
                        Some(r.status.as_str())
                    }
                    _ => None,
                };
                let outcome = match status {
                    Some("resolved") => AnswerOutcome::Accepted(choice),
                    Some("already_resolved") => AnswerOutcome::Closed,
                    _ => AnswerOutcome::Retry,
                };
                if let Some(session) = self
                    .chat_mut(&profile, &session_id)
                    .and_then(|chat| chat.session.as_mut())
                {
                    session.finish_answer(&prompt_id, generation, outcome);
                }
            }
            (Purpose::Profiles, Ok(Reply::ProfilesList(list))) => {
                self.profiles(list);
                self.send_pending_meta();
            }
            (
                Purpose::Attach {
                    profile,
                    session_id,
                    is_bot_chat,
                },
                Ok(Reply::SessionResume(snapshot) | Reply::SessionCreate(snapshot)),
            ) => self.attached(&profile, session_id.as_deref(), is_bot_chat, &snapshot),
            (
                Purpose::Attach {
                    profile,
                    session_id,
                    is_bot_chat,
                },
                Err(_),
            ) => self.attach_failed(&profile, session_id.as_deref(), is_bot_chat),
            (Purpose::CreateChat { profile, select }, Ok(Reply::SessionCreate(snapshot))) => {
                self.chat_created(&profile, &snapshot, select);
            }
            (
                Purpose::ListChats {
                    profile,
                    pages,
                    cursors,
                },
                Ok(Reply::SessionList(list)),
            ) => {
                self.chats_listed(&profile, pages, cursors, list);
            }
            (
                Purpose::CatchUp {
                    profile,
                    session_id,
                },
                Ok(Reply::SessionEventsSince(replay)),
            ) => self.caught_up(&profile, &session_id, &replay, now_unix),
            (
                Purpose::CatchUp {
                    profile,
                    session_id,
                },
                Err(_),
            ) => self.attach_failed(&profile, Some(&session_id), false),
            (
                Purpose::Submit {
                    profile,
                    session_id,
                    submission_id,
                },
                result,
            ) => self.submit_result(&profile, &session_id, &submission_id, result),
            (Purpose::Queue(action), result) => self.queue_result(action, result),
            (Purpose::Interrupt(target), Err(error)) => {
                if error.message != "connection closed"
                    && let Some(chat) = self.chat_mut(&target.profile, &target.session_id)
                    && chat.stop_generation == Some(target.execution_generation)
                {
                    chat.stop_generation = None;
                    chat.queue.error = Some(format!("Could not interrupt: {}", error.message));
                    self.live(&target.profile, &target.session_id);
                }
            }
            (Purpose::Mutate { spec }, outcome) => self.mutated(spec, outcome),
            (
                Purpose::CopyChat {
                    profile,
                    session_id,
                    action,
                    select,
                },
                outcome,
            ) => {
                self.copied_chat(&profile, &session_id, action, select, outcome);
            }
            (
                Purpose::Models {
                    profile,
                    session_id,
                },
                result,
            ) if self.selected_bot().is_some_and(|bot| {
                bot.profile == profile && bot.active_chat_id() == session_id.as_deref()
            }) =>
            {
                self.models = match result {
                    Ok(Reply::ModelOptions(options)) => {
                        ModelCatalog::Ready(Self::model_choices(options))
                    }
                    _ => ModelCatalog::Failed,
                };
            }
            other => self.reply_admin(other),
        }
    }

    fn reply_admin(&mut self, pair: (Purpose, Result<Reply, RpcError>)) {
        match pair {
            (Purpose::LockAnswer(sid, lock), reply) => self.lock_result(&sid, lock, reply),
            (Purpose::Profile(name), reply) => self.profile_reply(&name, reply),
            (
                Purpose::PickModel {
                    profile,
                    model,
                    provider,
                },
                reply,
            ) => self.model_picked(
                ModelConfirm {
                    profile,
                    model,
                    provider,
                    message: String::new(),
                },
                reply,
            ),
            (
                Purpose::ConfigureBot {
                    profile,
                    patch,
                    retried,
                },
                Ok(Reply::ProfilesConfigure(reply)),
            ) => self.bot_configured(&profile, patch, retried, reply),
            (Purpose::ReapplyBotMeta { profile, patch }, Ok(Reply::ProfilesList(list))) => {
                self.profiles(list);
                self.send_bot_meta(&profile, patch, true);
            }
            (Purpose::Create { name, look }, reply) => self.created(name, look, reply),
            (Purpose::Created { name, look }, reply) => self.finish_create(name, look, reply),
            (Purpose::Routines { profile }, reply) => self.routines_listed(&profile, reply),
            (Purpose::InboxList(profile), reply) => self.inbox_listed(&profile, reply),
            (Purpose::InboxRead(target), reply) => self.inbox_read(target, reply),
            (Purpose::Routine(request), reply) => self.routine_reply(request, reply),
            (Purpose::Steer(target), reply) => self.steer_result(target, reply),
            (Purpose::CompleteSlash(text), Ok(Reply::CompleteSlash(reply))) => {
                self.completed_slash(text, reply);
            }
            (Purpose::ResolveCommand, Ok(Reply::CommandResolve(command))) => {
                self.command_hint = Some(format!(
                    "/{} · {} · {}",
                    command.canonical, command.category, command.description
                ));
            }
            (Purpose::Plugins, Ok(Reply::PluginsList(list))) => {
                self.plugins = Some(list.plugins.into_iter().map(plugin).collect());
            }
            (Purpose::McpServers { profile }, reply) => self.mcp_servers_listed(&profile, reply),
            (Purpose::Inspection(owner, part), reply) => self.inspection_reply(owner, part, reply),
            (Purpose::Commands(owner), Ok(Reply::CommandsCatalog(catalog)))
                if owner == self.selected_chat_pair() =>
            {
                self.commands = slash_commands(catalog);
            }
            (
                Purpose::React {
                    profile,
                    session_id,
                    row_id,
                },
                Ok(Reply::MessageReact(reply)),
            ) if row_id.is_none_or(|id| id == reply.row_id) => {
                if let Some(chat) = self.chat_mut(&profile, &session_id)
                    && let Some(session) = &mut chat.session
                {
                    session.apply_reactions(reply.row_id, &reply.reactions);
                }
            }
            (Purpose::Upload(id, attempt), reply) => self.finish_upload(id, attempt, reply),
            (Purpose::PrepareImages, _) => self.prepare_images(),
            _ => {}
        }
    }

    fn profiles(&mut self, list: ProfilesListReply) {
        let mut known = std::mem::take(&mut self.bots);
        for row in list.profiles {
            let existing = known
                .iter()
                .position(|bot| bot.profile == row.name)
                .map(|index| known.remove(index));
            self.bots.push(Bot::merged(existing, row));
        }
        if self.selected_bot().is_none() {
            self.selected = self.bots.first().map(|bot| bot.profile.clone());
        }
        let targets = self.collect_attach_targets();
        for (profile, session_id, is_bot_chat) in targets {
            self.attach_chat(&profile, session_id.as_deref(), is_bot_chat);
        }
    }

    fn collect_attach_targets(&self) -> Vec<(String, Option<String>, bool)> {
        let mut targets = Vec::new();
        for bot in &self.bots {
            let mut attached_any = false;
            for chat in &bot.chats {
                let want = chat.attach_failures < ATTACH_TRIES
                    && (chat.is_bot_chat
                        || bot.selected_chat.as_deref() == Some(chat.id.as_str())
                        || chat.session.is_some()
                        || !chat.outbox.is_empty());
                if want {
                    targets.push((bot.profile.clone(), Some(chat.id.clone()), chat.is_bot_chat));
                }
                attached_any |= chat.is_bot_chat;
            }
            if !attached_any && (bot.bot_chat_id.is_some() || !bot.pending_bot_outbox.is_empty()) {
                targets.push((bot.profile.clone(), bot.bot_chat_id.clone(), true));
            }
        }
        targets
    }

    fn attach_chat(&mut self, profile: &str, session_id: Option<&str>, is_bot_chat: bool) {
        if self.link != Link::Online {
            return;
        }
        let has_command = self
            .waiting_slash
            .as_ref()
            .is_some_and(|draft| draft.profile == profile);
        let Some(bot) = self.bot_mut(profile) else {
            return;
        };
        if let Some(sid) = session_id {
            let mut paged = true;
            if let Some(chat) = bot.chats.iter_mut().find(|chat| chat.id == sid) {
                if chat.attach != Attach::Detached {
                    return;
                }
                chat.attach = Attach::Requested;
                paged = chat.outbox.is_empty();
            } else {
                if bot.bot_chat_attach != Attach::Detached {
                    return;
                }
                bot.bot_chat_attach = Attach::Requested;
            }
            self.call(
                Purpose::Attach {
                    profile: profile.to_owned(),
                    session_id: Some(sid.to_owned()),
                    is_bot_chat,
                },
                Call::SessionResume(SessionResumeParams {
                    profile: profile.to_owned(),
                    session_id: sid.to_owned(),
                    display_projection: !paged,
                    omit_messages: paged.then_some(true),
                }),
            );
            return;
        }
        if !is_bot_chat
            || bot.bot_chat_attach != Attach::Detached
            || (bot.pending_bot_outbox.is_empty() && !has_command)
        {
            return;
        }
        bot.bot_chat_attach = Attach::Requested;
        self.call(
            Purpose::Attach {
                profile: profile.to_owned(),
                session_id: None,
                is_bot_chat: true,
            },
            Call::SessionCreate(SessionCreateParams {
                profile: profile.to_owned(),
                title: CHAT_TITLE.to_owned(),
                hidden: true,
                follow_profile_config: true,
            }),
        );
    }

    fn attached(
        &mut self,
        profile: &str,
        _requested: Option<&str>,
        is_bot_chat: bool,
        snapshot: &SessionSnapshot,
    ) {
        self.record_server_version(snapshot);
        let Some(bot) = self.bot_mut(profile) else {
            return;
        };
        let sid = snapshot.session_id.clone();
        let is_canonical = is_bot_chat
            || snapshot.info.title.as_deref() == Some(CHAT_TITLE)
            || bot.bot_chat_id.as_deref() == Some(sid.as_str());
        let old_bot_chat = bot.bot_chat_id.clone();
        if is_canonical {
            bot.bot_chat_id = Some(sid.clone());
            bot.bot_chat_attach = Attach::Live;
            if old_bot_chat.as_deref() != Some(sid.as_str()) && bot.selected_chat == old_bot_chat {
                bot.selected_chat = Some(sid.clone());
            }
        }
        let behind = bot
            .chats
            .iter()
            .find(|chat| chat.id == sid)
            .and_then(|chat| chat.session.as_ref())
            .and_then(|session| {
                let same = session.replay_epoch() == Some(snapshot.replay_epoch.as_str());
                same.then(|| session.last_seq())
            });
        match behind {
            Some(last_seen) if last_seen < snapshot.last_sequence => {
                if let Some(chat) = bot.chats.iter_mut().find(|chat| chat.id == sid) {
                    chat.apply_snapshot_meta(snapshot);
                }
                self.catch_up(profile, &sid, last_seen);
            }
            Some(last_seen) => {
                if let Some(chat) = bot.chats.iter_mut().find(|chat| chat.id == sid) {
                    chat.apply_snapshot_meta(snapshot);
                    if last_seen == snapshot.last_sequence
                        && let Some(session) = &mut chat.session
                    {
                        session.restore_questions(snapshot);
                    }
                }
                self.live(profile, &sid);
            }
            None => {
                let mut rebuilt = BotChat::from_snapshot(snapshot, is_canonical);
                let replace_idx = bot
                    .chats
                    .iter()
                    .position(|chat| chat.id == sid || (is_canonical && chat.is_bot_chat));
                if let Some(idx) = replace_idx {
                    let existing = &mut bot.chats[idx];
                    rebuilt.outbox = std::mem::take(&mut existing.outbox);
                    rebuilt.queue = std::mem::take(&mut existing.queue);
                    rebuilt.draft_attachments = std::mem::take(&mut existing.draft_attachments);
                    rebuilt.pinned = existing.pinned;
                    rebuilt.unread = existing.unread;
                    if rebuilt.source.is_empty() {
                        rebuilt.source = std::mem::take(&mut existing.source);
                    }
                    *existing = rebuilt;
                } else {
                    if is_canonical {
                        rebuilt.outbox = std::mem::take(&mut bot.pending_bot_outbox);
                    }
                    bot.chats.push(rebuilt);
                }
                if is_canonical && bot.selected_chat.is_none() {
                    bot.selected_chat = Some(sid.clone());
                }
                bot.sync_summary_from_chats();
                self.live(profile, &sid);
            }
        }
    }

    fn attach_failed(&mut self, profile: &str, session_id: Option<&str>, is_bot_chat: bool) {
        if self.waiting_slash.as_ref().is_some_and(|draft| {
            draft.profile == profile && draft.session_id.as_deref() == session_id
        }) {
            self.waiting_slash = None;
            self.submission_accepted = Some(false);
        }
        if let Some(sid) = session_id {
            self.early_requests
                .retain(|_, (request, _)| request.params["session_id"] != sid);
        }
        let Some(bot) = self.bot_mut(profile) else {
            return;
        };
        if let Some(sid) = session_id {
            if let Some(chat) = bot.chats.iter_mut().find(|chat| chat.id == sid) {
                chat.attach = Attach::Detached;
                if chat.session.take().is_some() {
                    let is_canonical = chat.is_bot_chat;
                    self.attach_chat(profile, Some(sid), is_canonical);
                    return;
                }
                chat.attach_failures += 1;
                if chat.attach_failures < ATTACH_TRIES {
                    return;
                }
            }
            if is_bot_chat {
                bot.bot_chat_attach = Attach::Detached;
                bot.bot_chat_id = None;
            }
        } else {
            bot.bot_chat_attach = Attach::Detached;
        }
    }

    fn catch_up(&mut self, profile: &str, session_id: &str, last_seen: u64) {
        let Some(chat) = self.chat_mut(profile, session_id) else {
            return;
        };
        let replay_epoch = chat
            .session
            .as_ref()
            .and_then(Session::replay_epoch)
            .map(str::to_owned);
        chat.attach = Attach::CatchingUp;
        self.call(
            Purpose::CatchUp {
                profile: profile.to_owned(),
                session_id: session_id.to_owned(),
            },
            Call::SessionEventsSince(SessionEventsSinceParams {
                profile: profile.to_owned(),
                session_id: session_id.to_owned(),
                last_seen,
                replay_epoch,
            }),
        );
    }

    fn caught_up(
        &mut self,
        profile: &str,
        session_id: &str,
        replay: &SessionEventsSinceReply,
        now_unix: i64,
    ) {
        let Some(chat) = self.chat_mut(profile, session_id) else {
            return;
        };
        if replay.snapshot_required
            || replay.truncated
            || chat.session.as_mut().is_none_or(|session| {
                replay.events.iter().any(|event| {
                    matches!(
                        session.apply_at(event, now_unix.saturating_mul(1000)),
                        Applied::Gap { .. } | Applied::EpochChanged
                    )
                })
            })
        {
            let is_bot_chat = chat.is_bot_chat;
            chat.session = None;
            chat.attach = Attach::Detached;
            self.attach_chat(profile, Some(session_id), is_bot_chat);
            return;
        }
        if let Some(session) = &mut chat.session {
            session.apply_open_requests(&replay.open_requests, Some(now_unix));
        }
        chat.refresh_preview();
        if let Some(bot) = self.bot_mut(profile) {
            bot.sync_summary_from_chats();
        }
        self.live(profile, session_id);
    }

    fn live(&mut self, profile: &str, session_id: &str) {
        self.restore_early_requests(profile, session_id);
        self.resume_slash(profile, session_id);
        let Some(chat) = self.chat_mut(profile, session_id) else {
            return;
        };
        let recovering = chat.attach != Attach::Live;
        chat.attach = Attach::Live;
        let Some(session) = &mut chat.session else {
            return;
        };
        chat.queue.reconcile(&mut chat.outbox, session);
        let checks = chat.queue.checks(profile, session_id);
        chat.stop_generation = chat
            .stop_generation
            .filter(|stopped| session.is_running() && session.generation() == *stopped);
        let stop = chat.stop_generation;
        let mut submits = Vec::new();
        for outgoing in chat
            .outbox
            .iter_mut()
            .filter(|outgoing| stop.is_none() && !outgoing.sent)
        {
            outgoing.sent = true;
            session.register_submission(
                outgoing.submission_id.clone(),
                outgoing.attachments.clone(),
                outgoing.at_unix,
            );
            submits.push(outgoing.clone());
        }
        let load_history = session.pages.needs_first_page();
        if recovering && let Some(generation) = stop {
            let hold_queue = chat.outbox.iter().all(|item| item.sent);
            self.request_stop(profile, session_id, generation, hold_queue);
        }
        if load_history {
            self.load_history(profile, session_id);
        }
        for (submission_id, target) in checks {
            self.call(
                Purpose::Submit {
                    profile: profile.to_owned(),
                    session_id: session_id.to_owned(),
                    submission_id,
                },
                Call::PromptReceipt(target),
            );
        }
        for outgoing in submits {
            let call = build_submit_call(profile, session_id, &outgoing, self.clarify_batch);
            self.call(
                Purpose::Submit {
                    profile: profile.to_owned(),
                    session_id: session_id.to_owned(),
                    submission_id: outgoing.submission_id,
                },
                call,
            );
        }
    }

    fn event(&mut self, envelope: &Envelope, now_unix: i64, now_ms: i64) {
        match &envelope.event {
            Event::RequestCancel(cancel) => {
                self.early_requests.remove(&cancel.id);
            }
            Event::SessionReclaimed(stored_id) => {
                self.session_reclaimed(stored_id);
                return;
            }
            Event::SkillsChanged => {
                self.skills_changed();
                return;
            }
            Event::SessionsChanged(changed) => {
                self.sessions_changed(changed);
                return;
            }
            Event::CronChanged => {
                self.cron_changed();
                return;
            }
            Event::SessionTitle(titled) => {
                self.session_titled(envelope.session_id.as_deref(), titled);
                return;
            }
            Event::SessionUpdated(updated) => {
                self.session_updated(envelope.session_id.as_deref(), updated);
            }
            _ => {}
        }
        let Some(session_id) = envelope.session_id.as_deref() else {
            return;
        };
        self.apply_session_event(session_id, envelope, now_unix, now_ms);
    }

    fn session_reclaimed(&mut self, stored_id: &str) {
        let Some((profile, _)) = self.find_chat_owner(stored_id) else {
            return;
        };
        let Some(chat) = self.chat_mut(&profile, stored_id) else {
            return;
        };
        if !matches!(chat.attach, Attach::Live | Attach::CatchingUp) {
            return;
        }
        let is_bot_chat = chat.is_bot_chat;
        chat.attach = Attach::Detached;
        self.calls.retain(|_, purpose| {
            !matches!(purpose, Purpose::CatchUp { session_id, .. } if session_id == stored_id)
        });
        self.attach_chat(&profile, Some(stored_id), is_bot_chat);
    }

    fn apply_session_event(
        &mut self,
        session_id: &str,
        envelope: &Envelope,
        now_unix: i64,
        now_ms: i64,
    ) {
        let selected_profile = self.selected.clone();
        let Some((profile, is_active_selection)) = self.find_chat_owner(session_id) else {
            return;
        };
        let is_viewed =
            selected_profile.as_deref() == Some(profile.as_str()) && is_active_selection;
        let Some(chat) = self.chat_mut(&profile, session_id) else {
            return;
        };
        if chat.attach != Attach::Live {
            return;
        }
        let Some(session) = &mut chat.session else {
            return;
        };
        let before = session.rows().len();
        let applied = session.apply_at(envelope, now_ms);
        match applied {
            Applied::Changed => {
                let mut settled = false;
                if let Event::SessionInfo(info) = &envelope.event {
                    apply_session_info_meta(chat, info);
                    settled = info.running == Some(false);
                }
                let session_rows_len = chat.session.as_ref().map_or(before, |s| s.rows().len());
                if let Some(session) = &chat.session {
                    chat.queue.reconcile(&mut chat.outbox, session);
                    chat.running = session.is_running();
                }
                if session_rows_len != before {
                    chat.last_active_unix = Some(now_unix);
                    chat.unread = !is_viewed;
                }
                chat.refresh_preview();
                let stopped = chat
                    .stop_generation
                    .is_some_and(|generation| !chat.running || chat.generation() != generation);
                if stopped {
                    self.live(&profile, session_id);
                }
                if let Some(bot) = self.bot_mut(&profile) {
                    if session_rows_len != before {
                        bot.last_active_unix = Some(now_unix);
                        if selected_profile.as_deref() != Some(profile.as_str()) {
                            bot.unread = true;
                        }
                    }
                    bot.sync_summary_from_chats();
                }
                if settled {
                    self.resend_held_mutation(session_id);
                }
            }
            Applied::Duplicate => {}
            Applied::Gap { last_seen } => self.catch_up(&profile, session_id, last_seen),
            Applied::EpochChanged => {
                let is_bot_chat = chat.is_bot_chat;
                chat.session = None;
                chat.attach = Attach::Detached;
                self.attach_chat(&profile, Some(session_id), is_bot_chat);
            }
        }
    }

    fn find_chat_owner(&self, session_id: &str) -> Option<(String, bool)> {
        for bot in &self.bots {
            if bot.chats.iter().any(|chat| chat.id == session_id) {
                let active = bot.active_chat_id() == Some(session_id);
                return Some((bot.profile.clone(), active));
            }
        }
        None
    }

    fn sessions_changed(&mut self, changed: &SessionsChanged) {
        let mut to_refresh = Vec::new();
        for item in &changed.changes {
            if let Some(bot) = self.bot_mut(&item.profile) {
                for deleted in &item.deleted_ids {
                    bot.remove_chat(deleted);
                }
                to_refresh.push(item.profile.clone());
            }
        }
        for profile in &changed.profiles {
            if !to_refresh.contains(profile) && self.bots.iter().any(|b| b.profile == *profile) {
                to_refresh.push(profile.clone());
            }
        }
        for profile in to_refresh {
            self.list_chats(&profile);
        }
    }

    fn session_titled(&mut self, env_sid: Option<&str>, titled: &SessionTitle) {
        let sid = if titled.session_id.is_empty() {
            env_sid.unwrap_or_default()
        } else {
            titled.session_id.as_str()
        };
        for bot in &mut self.bots {
            if let Some(chat) = bot.chats.iter_mut().find(|chat| chat.id == sid) {
                chat.derived_title(&titled.title);
            }
        }
    }

    fn session_updated(&mut self, env_sid: Option<&str>, updated: &SessionUpdated) {
        let Some(sid) = updated.session_id.as_deref().or(env_sid) else {
            return;
        };
        for bot in &mut self.bots {
            if updated.operation.as_deref() == Some("delete") {
                if let Some(ids) = &updated.deleted_ids {
                    for id in ids {
                        bot.remove_chat(id);
                    }
                } else {
                    bot.remove_chat(sid);
                }
                continue;
            }
            if let Some(chat) = bot.chats.iter_mut().find(|chat| chat.id == sid) {
                if let Some(rev) = updated.revision {
                    chat.revision = rev;
                }
                if let Some(generation) = updated.execution_generation
                    && let Some(session) = &mut chat.session
                {
                    session.set_generation(generation);
                }
                if let Some(title) = &updated.title {
                    chat.title.clone_from(title);
                }
                if let Some(pinned) = updated.pinned {
                    chat.pinned = pinned;
                }
                if let Some(unread) = updated.unread {
                    chat.unread = unread;
                }
                if let Some(model) = &updated.model {
                    chat.model.clone_from(model);
                }
                if let Some(provider) = &updated.provider {
                    chat.provider.clone_from(provider);
                }
            }
        }
    }

    fn cron_changed(&mut self) {
        if self.link != Link::Online {
            return;
        }
        if let Some(bot) = self.selected_bot().filter(|bot| bot.inbox.is_some()) {
            self.list_inbox(bot.profile.clone());
        }
        let mut profiles: Vec<String> = self
            .bots
            .iter()
            .filter(|bot| bot.routines.is_some())
            .map(|bot| bot.profile.clone())
            .collect();
        if profiles.is_empty()
            && let Some(selected) = self.selected.clone()
        {
            profiles.push(selected);
        }
        for profile in profiles {
            self.refresh_routines(&profile);
        }
    }

    fn server_request(&mut self, id: String, method: String, params: Json, now_unix: i64) {
        let sid = params["session_id"].as_str();
        if let Some(sid) = sid
            && matches!(method.as_str(), "approval" | "clarify" | "secret" | "sudo")
            && self.calls.values().any(|purpose| matches!(purpose,
                Purpose::Attach { session_id: Some(owner), .. } | Purpose::CatchUp { session_id: owner, .. }
                    if owner == sid))
        {
            let request = hermes_proto::OpenRequest { id: id.clone(), method, params };
            self.early_requests.insert(id, (request, now_unix));
            return;
        }
        let session = self
            .bots
            .iter_mut()
            .flat_map(|bot| &mut bot.chats)
            .find(|chat| Some(chat.id.as_str()) == sid)
            .and_then(|chat| chat.session.as_mut());
        let (code, message) = match session {
            Some(session) => {
                if session.apply_server_request(&id, &method, &params, Some(now_unix)) {
                    return;
                }
                (RPC_ERR_METHOD_NOT_FOUND, "Unsupported server request")
            }
            None if sid.is_some()
                && matches!(method.as_str(), "approval" | "clarify" | "secret" | "sudo") =>
            {
                (4404, "Session not shown")
            }
            _ => (RPC_ERR_METHOD_NOT_FOUND, "Unsupported server request"),
        };
        self.server_replies.push(ServerReply {
            id,
            outcome: Err(RpcError {
                code,
                message: message.to_owned(),
                data: None,
            }),
        });
    }

    fn select(&mut self, profile: &str) {
        let Some(bot) = self.bot_mut(profile) else {
            return;
        };
        bot.unread = false;
        bot.selected_chat = bot.bot_chat_id.clone();
        if let Some(chat) = bot.bot_chat_mut() {
            chat.unread = false;
            chat.attach_failures = 0;
        }
        let target = bot
            .bot_chat_id
            .clone()
            .or_else(|| bot.bot_chat().map(|chat| chat.id.clone()));
        self.selected = Some(profile.to_owned());
        self.attach_chat(profile, target.as_deref(), true);
    }

    fn list_chats(&mut self, profile: &str) {
        if self.link != Link::Online || !self.bots.iter().any(|b| b.profile == profile) {
            return;
        }
        self.calls.retain(|_, purpose| !matches!(purpose, Purpose::ListChats { profile: owner, .. } if owner == profile));
        for scope in [SessionScope::Live, SessionScope::Stored] {
            self.list_page(profile, scope, Vec::new(), Vec::new());
        }
    }

    fn list_page(
        &mut self,
        profile: &str,
        scope: SessionScope,
        pages: Vec<SessionListRow>,
        cursors: Vec<String>,
    ) {
        let cursor = cursors.last().cloned();
        self.call(
            Purpose::ListChats {
                profile: profile.to_owned(),
                pages,
                cursors,
            },
            Call::SessionList(SessionListParams {
                profile: profile.to_owned(),
                scope,
                cursor,
                limit: None,
                title: None,
                include_hidden: true,
                picker: true,
            }),
        );
    }

    fn chats_listed(
        &mut self,
        profile: &str,
        mut pages: Vec<SessionListRow>,
        mut cursors: Vec<String>,
        list: SessionListReply,
    ) {
        pages.extend(list.sessions);
        if list.scope == SessionScope::Stored
            && let Some(cursor) = list.next_cursor
        {
            if cursors.contains(&cursor) {
                return;
            }
            cursors.push(cursor);
            self.list_page(profile, list.scope, pages, cursors);
            return;
        }
        let Some(bot) = self.bot_mut(profile) else {
            return;
        };
        if scope_slot(list.scope) {
            bot.live_listed = Some(pages);
        } else {
            bot.stored_listed = Some(pages);
        }
        merge_session_lists(
            &mut bot.chats,
            &mut bot.bot_chat_id,
            bot.live_listed.as_deref(),
            bot.stored_listed.as_deref(),
        );
        bot.sync_summary_from_chats();
        if self.selected.as_deref() != Some(profile) {
            return;
        }
        let retry = self
            .selected_bot()
            .and_then(Bot::active_chat)
            .filter(|chat| chat.attach_failures == 1)
            .map(|chat| (chat.id.clone(), chat.is_bot_chat));
        if let Some((sid, is_bot_chat)) = retry {
            self.attach_chat(profile, Some(&sid), is_bot_chat);
        }
    }

    fn create_chat(&mut self, profile: &str) {
        if self.link != Link::Online || !self.bots.iter().any(|b| b.profile == profile) {
            return;
        }
        self.call(
            Purpose::CreateChat {
                profile: profile.to_owned(),
                select: true,
            },
            Call::SessionCreateChat(SessionCreateChatParams {
                profile: profile.to_owned(),
                source: "gui".to_owned(),
                title: None,
                model: None,
                provider: None,
            }),
        );
    }

    fn chat_created(&mut self, profile: &str, snapshot: &SessionSnapshot, select: bool) {
        self.record_server_version(snapshot);
        let Some(bot) = self.bot_mut(profile) else {
            return;
        };
        let sid = snapshot.session_id.clone();
        let chat = BotChat::from_snapshot(snapshot, false);
        bot.chats.retain(|existing| existing.id != sid);
        bot.chats.push(chat);
        if select {
            bot.selected_chat = Some(sid);
            self.selected = Some(profile.to_owned());
        }
    }

    fn record_server_version(&mut self, snapshot: &SessionSnapshot) {
        if let Some(version) = snapshot.info.version.as_deref().filter(|v| !v.is_empty()) {
            self.server_version = Some(version.to_owned());
        }
    }

    fn select_chat(&mut self, profile: &str, session_id: &str) {
        let Some(bot) = self.bot_mut(profile) else {
            return;
        };
        if !bot.chats.iter().any(|chat| chat.id == session_id) {
            let is_bot_chat = bot.bot_chat_id.as_deref() == Some(session_id);
            let title = if is_bot_chat {
                CHAT_TITLE.to_owned()
            } else {
                String::new()
            };
            bot.chats.push(BotChat::from_id(
                session_id.to_owned(),
                title,
                is_bot_chat,
                bot.model.clone(),
                String::new(),
                None,
            ));
        }
        let Some(chat) = bot.chats.iter_mut().find(|chat| chat.id == session_id) else {
            return;
        };
        let was_unread = chat.unread;
        let is_bot_chat = chat.is_bot_chat;
        chat.unread = false;
        chat.attach_failures = 0;
        bot.selected_chat = Some(session_id.to_owned());
        bot.unread = bot.chats.iter().any(|chat| chat.unread);
        self.selected = Some(profile.to_owned());
        self.attach_chat(profile, Some(session_id), is_bot_chat);
        if self.inbox_item(session_id).is_some_and(|item| item.unread) {
            self.set_inbox_read(profile, session_id, true);
        } else if was_unread && self.link == Link::Online {
            self.mutate_chat(
                profile,
                session_id,
                "sidebar",
                json_object([("unread", Json::Bool(false))]),
                false,
            );
        }
    }

    fn rename_chat(&mut self, profile: &str, session_id: &str, title: String) {
        if self.link != Link::Online {
            return;
        }
        if let Some(chat) = self.chat_mut(profile, session_id) {
            chat.title.clone_from(&title);
            chat.titled_by_user = true;
        }
        self.mutate_chat(
            profile,
            session_id,
            "rename",
            json_object([("title", Json::String(title))]),
            false,
        );
    }

    fn pin_chat(&mut self, profile: &str, session_id: &str, pinned: bool) {
        if self.link != Link::Online {
            return;
        }
        if let Some(chat) = self.chat_mut(profile, session_id) {
            chat.pinned = pinned;
        }
        self.mutate_chat(
            profile,
            session_id,
            "sidebar",
            json_object([("pinned", Json::Bool(pinned))]),
            false,
        );
    }

    fn mark_chat_unread(&mut self, profile: &str, session_id: &str, unread: bool) {
        if self.selected() == Some(profile) && self.inbox_item(session_id).is_some() {
            self.set_inbox_read(profile, session_id, !unread);
            return;
        }
        if let Some(chat) = self.chat_mut(profile, session_id) {
            chat.unread = unread;
        }
        if let Some(bot) = self.bot_mut(profile) {
            bot.unread = bot.chats.iter().any(|chat| chat.unread);
        }
        if self.link == Link::Online {
            self.mutate_chat(
                profile,
                session_id,
                "sidebar",
                json_object([("unread", Json::Bool(unread))]),
                false,
            );
        }
    }

    fn mark_bot_unread(&mut self, profile: &str, unread: bool) {
        let bot_chat_id = {
            let Some(bot) = self.bot_mut(profile) else {
                return;
            };
            bot.unread = unread;
            if !unread {
                for chat in &mut bot.chats {
                    chat.unread = false;
                }
            }
            bot.bot_chat_id.clone()
        };
        if let Some(sid) = bot_chat_id {
            self.mark_chat_unread(profile, &sid, unread);
        }
    }

    fn refresh_profiles(&mut self) {
        if self.link == Link::Online {
            self.call(Purpose::Profiles, Call::ProfilesList);
        }
    }

    fn delete_chat(&mut self, profile: &str, session_id: &str) {
        if self.link != Link::Online {
            return;
        }
        let Some(bot) = self.bots.iter().find(|bot| bot.profile == profile) else {
            return;
        };
        let Some(chat) = bot.chats.iter().find(|chat| chat.id == session_id) else {
            return;
        };
        if chat.is_bot_chat || chat.title == CHAT_TITLE {
            return;
        }
        self.mutate_chat(profile, session_id, "delete", empty_object(), true);
    }

    fn mutate_chat(
        &mut self,
        profile: &str,
        session_id: &str,
        operation: &str,
        payload: Json,
        include_generation: bool,
    ) {
        let spec = MutationSpec {
            profile: profile.to_owned(),
            session_id: session_id.to_owned(),
            operation: operation.to_owned(),
            payload,
            include_generation,
            refusals: 0,
            held: false,
        };
        let queue = self.mutations.entry(session_id.to_owned()).or_default();
        queue.push_back(spec);
        if queue.len() == 1 {
            self.send_next_mutation(session_id);
        } else {
            self.resend_held_mutation(session_id);
        }
    }

    fn resend_held_mutation(&mut self, session_id: &str) {
        let Some(head) = self
            .mutations
            .get_mut(session_id)
            .and_then(VecDeque::front_mut)
        else {
            return;
        };
        if std::mem::take(&mut head.held) {
            self.send_next_mutation(session_id);
        }
    }

    fn send_next_mutation(&mut self, session_id: &str) {
        let Some(spec) = self
            .mutations
            .get(session_id)
            .and_then(VecDeque::front)
            .cloned()
        else {
            self.mutations.remove(session_id);
            return;
        };
        let Some((revision, generation)) = self
            .chat_ref(&spec.profile, &spec.session_id)
            .map(|chat| (chat.revision, chat.generation()))
        else {
            self.mutations.remove(session_id);
            return;
        };
        let request_id = self.next_request_id(&spec.operation);
        let call = Call::SessionMutate(SessionMutateParams {
            profile: spec.profile.clone(),
            session_id: spec.session_id.clone(),
            request_id,
            expected_revision: revision,
            expected_generation: spec.include_generation.then_some(generation),
            operation: spec.operation.clone(),
            payload: spec.payload.clone(),
        });
        self.call(Purpose::Mutate { spec }, call);
    }

    fn mutated(&mut self, spec: MutationSpec, outcome: Result<Reply, RpcError>) {
        if let Err(err) = &outcome
            && err.reason() == Some(SESSION_BUSY)
            && let Some(head) = self
                .mutations
                .get_mut(&spec.session_id)
                .and_then(VecDeque::front_mut)
        {
            head.held = true;
            return;
        }
        let resend = match outcome {
            Ok(Reply::SessionMutate(res)) => {
                self.apply_mutate_reply(&spec.profile, &spec.session_id, res);
                false
            }
            Err(err) => self.adopt_reported_revision(&spec, &err),
            Ok(_) => false,
        };
        if !resend && let Some(queue) = self.mutations.get_mut(&spec.session_id) {
            queue.pop_front();
        }
        self.send_next_mutation(&spec.session_id);
    }

    fn adopt_reported_revision(&mut self, spec: &MutationSpec, err: &RpcError) -> bool {
        let Some((rev, generation)) = err.stale_generation() else {
            return false;
        };
        if let Some(chat) = self.chat_mut(&spec.profile, &spec.session_id) {
            chat.revision = rev;
            if let Some(session) = &mut chat.session {
                session.set_generation(generation);
            }
        }
        let Some(head) = self
            .mutations
            .get_mut(&spec.session_id)
            .and_then(VecDeque::front_mut)
        else {
            return false;
        };
        head.refusals += 1;
        head.refusals < MUTATION_ATTEMPTS
    }

    fn apply_mutate_reply(&mut self, profile: &str, session_id: &str, res: SessionMutateReply) {
        if res.operation == "delete" {
            if let Some(bot) = self.bot_mut(profile) {
                if let Some(ids) = &res.deleted_ids {
                    for id in ids {
                        bot.remove_chat(id);
                    }
                } else {
                    bot.remove_chat(session_id);
                }
            }
            return;
        }
        let Some(chat) = self.chat_mut(profile, session_id) else {
            return;
        };
        if let Some(rev) = res.revision {
            chat.revision = rev;
        }
        if let Some(generation) = res.execution_generation
            && let Some(session) = &mut chat.session
        {
            session.set_generation(generation);
        }
        if let Some(title) = res.title {
            chat.title = title;
        }
        if let Some(pinned) = res.pinned {
            chat.pinned = pinned;
        }
        if let Some(unread) = res.unread {
            chat.unread = unread;
        }
    }

    fn list_models(&mut self) {
        self.calls
            .retain(|_, purpose| !matches!(purpose, Purpose::Models { .. }));
        if self.link != Link::Online {
            self.models = ModelCatalog::Failed;
            return;
        }
        let Some(bot) = self.selected_bot() else {
            return;
        };
        let profile = bot.profile.clone();
        let session_id = bot.active_chat_id().map(str::to_owned);
        self.models = ModelCatalog::Loading;
        self.call(
            Purpose::Models {
                profile: profile.clone(),
                session_id: session_id.clone(),
            },
            Call::ModelOptions(ModelOptionsParams {
                profile,
                session_id,
                explicit_only: true,
            }),
        );
    }

    fn model_choices(reply: ModelOptionsReply) -> Vec<ModelChoice> {
        let mut user_defined = Vec::new();
        let mut built_in = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        for provider in reply.providers {
            let bucket = if provider.is_user_defined {
                &mut user_defined
            } else {
                &mut built_in
            };
            let canonical = canonical_provider_slug(&provider);
            for model in provider.models {
                if model.trim().is_empty() || !seen.insert((canonical.clone(), model.clone())) {
                    continue;
                }
                bucket.push(ModelChoice {
                    model,
                    provider: canonical.clone(),
                });
            }
        }
        user_defined.extend(built_in);
        user_defined
    }

    fn pick_model(&mut self, profile: String, model: String, provider: String, confirmed: bool) {
        self.model_confirm = None;
        if let Some(bot) = self.bot_mut(&profile) {
            bot.verifying_model = None;
        }
        if self.link != Link::Online {
            self.model_error = Some(CREATE_OFFLINE.into());
            return;
        }
        self.calls.retain(
            |_, p| !matches!(p, Purpose::PickModel { profile: owner, .. } if owner == &profile),
        );
        let params = ProfilesConfigureParams {
            name: profile.clone(),
            ui_meta: None,
            ui_meta_expected_revisions: None,
            description: None,
            model: Some(model.clone()),
            provider: Some(provider.clone()),
            confirm_expensive_model: confirmed,
        };
        self.call(
            Purpose::PickModel {
                profile,
                model,
                provider,
            },
            Call::ProfilesConfigure(params),
        );
    }

    fn model_picked(&mut self, confirm: ModelConfirm, reply: Result<Reply, RpcError>) {
        match reply {
            Ok(Reply::ProfilesConfigure(r)) if r.confirm_required => {
                self.model_confirm = Some(ModelConfirm {
                    message: r.confirm_message.unwrap_or_default(),
                    ..confirm
                });
            }
            Ok(Reply::ProfilesConfigure(r)) if r.applied.model == Some(true) => {
                if let Some(bot) = self.bot_mut(&confirm.profile) {
                    bot.verifying_model = Some(ModelChoice {
                        model: confirm.model,
                        provider: confirm.provider,
                    });
                    self.describe_profile(&confirm.profile);
                }
            }
            _ => {
                self.model_error = Some(format!(
                    "Hermes did not save {} for {}. Check whether the server pins the model or provider.",
                    confirm.model, confirm.profile
                ))
            }
        }
    }

    fn patch_bot_meta(&mut self, profile: &str, patch: BotMetaPatch) {
        let Some(bot) = self.bot_mut(profile) else {
            return;
        };
        bot.apply_meta_patch(&patch);
        bot.pending_meta.push(patch.clone());
        self.send_bot_meta(profile, patch, false);
    }

    fn bot_configured(
        &mut self,
        profile: &str,
        patch: BotMetaPatch,
        retried: bool,
        reply: ProfilesConfigureReply,
    ) {
        let applied = reply.ok && reply.applied.ui_meta == Some(true);
        let has_conflict = reply
            .applied
            .ui_meta_conflicts
            .as_ref()
            .is_some_and(|conflicts| !conflicts.is_empty());
        if !applied && has_conflict && !retried && self.link == Link::Online {
            self.call(
                Purpose::ReapplyBotMeta {
                    profile: profile.to_owned(),
                    patch,
                },
                Call::ProfilesList,
            );
            return;
        }
        let Some(bot) = self.bot_mut(profile) else {
            return;
        };
        if let Some(sent) = bot
            .pending_meta
            .iter()
            .position(|pending| *pending == patch)
        {
            bot.pending_meta.drain(..=sent);
        }
        if applied && let Some(revs) = &reply.applied.ui_meta_revisions {
            bot.meta.update_revisions(revs);
        }
    }

    fn send_pending_meta(&mut self) {
        let pending: Vec<(String, BotMetaPatch)> = self
            .bots
            .iter()
            .filter_map(|bot| Some((bot.profile.clone(), bot.pending_meta.last()?.clone())))
            .collect();
        for (profile, patch) in pending {
            self.send_bot_meta(&profile, patch, false);
        }
    }

    fn send_bot_meta(&mut self, profile: &str, patch: BotMetaPatch, retried: bool) {
        let Some(bot) = self.bots.iter().find(|bot| bot.profile == profile) else {
            return;
        };
        let params = bot.meta.configure_params(profile);
        if self.link != Link::Online {
            return;
        }
        self.call(
            Purpose::ConfigureBot {
                profile: profile.to_owned(),
                patch,
                retried,
            },
            Call::ProfilesConfigure(params),
        );
    }

    pub fn take_submission_result(&mut self) -> Option<bool> {
        self.submission_accepted.take()
    }

    fn draft_matches(&self, draft: &Submission) -> bool {
        self.selected() == Some(&draft.profile)
            && self.selected_chat() == draft.session_id.as_deref()
            && self.selected_uploads().next().is_none()
            && self.draft_attachments() == draft.attachments
    }

    fn submit(&mut self, draft: Submission, now_unix: i64) {
        if !self.draft_matches(&draft) {
            self.submission_accepted = Some(false);
            return;
        }
        if draft.text.trim_start().starts_with('/') {
            self.start_slash(draft);
            return;
        }
        if self.interrupt_target(&draft).is_some() {
            self.interrupt(false);
        }
        self.send(draft.text, None, now_unix);
        self.submission_accepted = Some(true);
    }

    fn interrupt_target(&self, draft: &Submission) -> Option<u64> {
        let chat = self.selected_bot()?.active_chat()?;
        (draft.interrupt
            && chat.activity() != Activity::Idle
            && chat.stop_generation != Some(chat.generation()))
        .then(|| chat.generation())
    }

    fn send(&mut self, text: String, wire_text: Option<String>, now_unix: i64) {
        let mut attachments = Vec::new();
        let Some(profile) = self.selected.clone() else {
            return;
        };
        self.next_submission += 1;
        let submission_id = format!("hb-{:016x}-{}", self.seed, self.next_submission);
        let Some(bot) = self.bot_mut(&profile) else {
            return;
        };
        let mut file_refs = Vec::new();
        if let Some(chat) = bot.active_chat_mut() {
            for staged in std::mem::take(&mut chat.draft_attachments) {
                if let Some(ref_text) = staged.ref_text {
                    file_refs.push(ref_text);
                }
                attachments.push(staged.attachment);
            }
            let sid = chat.id.clone();
            let is_bot_chat = chat.is_bot_chat;
            chat.outbox.push(Outgoing {
                submission_id,
                text,
                wire_text,
                attachments,
                file_refs,
                at_unix: now_unix,
                sent: false,
            });
            match chat.attach {
                Attach::Live => self.live(&profile, &sid),
                Attach::Detached => self.attach_chat(&profile, Some(&sid), is_bot_chat),
                Attach::Requested | Attach::CatchingUp => {}
            }
            return;
        }
        bot.pending_bot_outbox.push(Outgoing {
            submission_id,
            text,
            wire_text,
            attachments,
            file_refs,
            at_unix: now_unix,
            sent: false,
        });
        let target = bot.bot_chat_id.clone();
        if bot.bot_chat_attach == Attach::Detached {
            self.attach_chat(&profile, target.as_deref(), true);
        }
    }

    fn answer(&mut self, prompt: &str, choice: String) {
        let Some((profile, session_id)) = self.selected_chat_pair() else {
            return;
        };
        if self.calls.values().any(|purpose| {
            matches!(purpose, Purpose::Answer { profile: owner, session_id: sid, prompt_id, .. }
                if owner == &profile && sid == &session_id && prompt_id == prompt)
        }) {
            return;
        }
        let Some(session) = self.live_session(&profile, &session_id) else {
            return;
        };
        let execution_generation = session.generation();
        let Some(route) = session.answer(prompt, &choice) else {
            return;
        };
        let call = match route {
            AnswerRoute::Approval => Call::ApprovalRespond(ApprovalRespondParams {
                profile: profile.clone(),
                session_id: session_id.clone(),
                execution_generation,
                prompt_id: prompt.to_owned(),
                choice: choice.clone(),
            }),
            AnswerRoute::Clarify => Call::ClarifyRespond(ClarifyRespondParams {
                profile: profile.clone(),
                session_id: session_id.clone(),
                execution_generation,
                prompt_id: prompt.to_owned(),
                answer: choice.clone(),
            }),
            AnswerRoute::Server(field) => {
                self.server_replies.push(ServerReply {
                    id: prompt.to_owned(),
                    outcome: Ok(json_object([(field, Json::String(choice))])),
                });
                return;
            }
        };
        let purpose = Purpose::Answer {
            profile,
            session_id,
            prompt_id: prompt.to_owned(),
            generation: execution_generation,
            choice,
        };
        self.call(purpose, call);
    }

    fn live_session(&mut self, profile: &str, session_id: &str) -> Option<&mut Session> {
        self.chat_mut(profile, session_id)
            .filter(|chat| chat.attach == Attach::Live)?
            .session
            .as_mut()
    }

    fn answer_batch(&mut self, prompt: &str, mut answers: BTreeMap<String, Option<String>>) {
        let Some((profile, session_id)) = self.selected_chat_pair() else {
            return;
        };
        let Some(session) = self.live_session(&profile, &session_id) else {
            return;
        };
        if !session.settle_batch(prompt, &mut answers) {
            return;
        }
        let result = if answers.is_empty() {
            json_object([("outcome", Json::String("cancelled".to_owned()))])
        } else {
            let values = answers
                .into_iter()
                .map(|(id, value)| (id, value.map_or(Json::Null, Json::String)))
                .collect();
            json_object([
                ("answers", Json::Object(values)),
                ("outcome", Json::String("submitted".to_owned())),
            ])
        };
        self.server_replies.push(ServerReply {
            id: prompt.to_owned(),
            outcome: Ok(result),
        });
    }

    fn interrupt(&mut self, hold_queue: bool) {
        let Some((profile, session_id)) = self.selected_chat_pair() else {
            return;
        };
        let Some(chat) = self.chat_mut(&profile, &session_id) else {
            return;
        };
        let generation = chat.generation();
        if chat.stop_generation == Some(generation) {
            return;
        }
        chat.stop_generation = Some(generation);
        if chat.attach != Attach::Live {
            return;
        }
        self.request_stop(&profile, &session_id, generation, hold_queue);
    }

    fn request_stop(&mut self, profile: &str, session_id: &str, generation: u64, hold_queue: bool) {
        let target = SessionInterruptParams {
            profile: profile.into(),
            session_id: session_id.into(),
            execution_generation: generation,
            hold_queue,
        };
        self.call(
            Purpose::Interrupt(target.clone()),
            Call::SessionInterrupt(target),
        );
    }

    fn create(&mut self, name: String, description: String, look: BotLook) {
        if matches!(self.creation, Creation::Pending { .. }) {
            return;
        }
        if self.link != Link::Online {
            self.creation = Creation::Failed {
                name,
                message: CREATE_OFFLINE.to_owned(),
            };
            return;
        }
        let clone_from = self
            .bots
            .iter()
            .find(|bot| bot.is_default)
            .map(|bot| bot.profile.clone());
        self.creation = Creation::Pending { name: name.clone() };
        self.call(
            Purpose::Create {
                name: name.clone(),
                look,
            },
            Call::ProfilesCreate(ProfilesCreateParams {
                name,
                clone_from,
                description,
            }),
        );
    }

    fn created(&mut self, name: String, look: BotLook, reply: Result<Reply, RpcError>) {
        match reply {
            Ok(Reply::ProfilesCreate(created)) => {
                self.call(
                    Purpose::Created {
                        name: created.name,
                        look,
                    },
                    Call::ProfilesList,
                );
            }
            Ok(_) => {}
            Err(error) => {
                self.creation = Creation::Failed {
                    name,
                    message: without_cli_hint(&error.message).to_owned(),
                };
            }
        }
    }

    fn finish_create(&mut self, name: String, look: BotLook, reply: Result<Reply, RpcError>) {
        if let Ok(Reply::ProfilesList(list)) = reply
            && list.profiles.iter().any(|row| row.name == name)
        {
            self.profiles(list);
            self.select(&name);
            self.patch_bot_meta(&name, BotMetaPatch::Look(look));
            self.creation = Creation::Idle;
        } else {
            self.creation = Creation::Failed {
                name,
                message: "Bot created, but the roster did not load. Reconnect to refresh it."
                    .into(),
            };
        }
    }

    fn inspect(&mut self, profile: String) {
        if self.link != Link::Online || !self.bots.iter().any(|bot| bot.profile == profile) {
            return;
        }
        if !self
            .calls
            .values()
            .any(|p| matches!(p, Purpose::Profile(name) if name == &profile))
        {
            self.describe_profile(&profile);
        }
        self.refresh_routines(&profile);
        self.list_inbox(profile.clone());
        self.call(
            Purpose::McpServers {
                profile: profile.clone(),
            },
            Call::McpServersStatus(McpServersStatusParams { profile }),
        );
    }

    fn refresh_routines(&mut self, profile: &str) {
        if self.link != Link::Online {
            return;
        }
        self.calls.retain(|_, purpose| !matches!(purpose, Purpose::Routines { profile: owner } if owner == profile));
        self.call(
            Purpose::Routines {
                profile: profile.to_owned(),
            },
            Call::CronList(CronListParams {
                profile: profile.to_owned(),
            }),
        );
    }

    fn list_plugins(&mut self) {
        if self.link != Link::Online {
            return;
        }
        self.call(Purpose::Plugins, Call::PluginsList);
    }

    fn mcp_servers_listed(&mut self, profile: &str, reply: Result<Reply, RpcError>) {
        let Some(bot) = self.bot_mut(profile) else {
            return;
        };
        match reply {
            Ok(Reply::McpServersStatus(status)) => {
                bot.mcp_servers = Some(status.servers.into_iter().map(mcp_server).collect());
            }
            _ => {
                bot.mcp_servers.get_or_insert_default();
            }
        }
    }

    fn list_commands(&mut self) {
        if self.link != Link::Online {
            return;
        }
        let profile = self.selected_bot().map(|bot| bot.profile.clone());
        let session_id = self
            .selected_bot()
            .and_then(Bot::active_chat_id)
            .map(str::to_owned);
        self.call(
            Purpose::Commands(self.selected_chat_pair()),
            Call::CommandsCatalog(CommandsCatalogParams {
                session_id,
                profile,
            }),
        );
    }

    fn react(&mut self, target: ReactionTarget, emoji: Option<String>) {
        if self.link != Link::Online {
            return;
        }
        let Some((profile, session_id)) = self.selected_chat_pair() else {
            return;
        };
        let (row_id, newest_role) = match target {
            ReactionTarget::ServerRow(id) => (Some(id), None),
            ReactionTarget::LatestUser => (None, Some("user".to_owned())),
            ReactionTarget::LatestAssistant => (None, Some("assistant".to_owned())),
            ReactionTarget::Row(local_id) => {
                let Some(id) = self
                    .active_session()
                    .and_then(|session| session.server_row_id(local_id))
                else {
                    return;
                };
                (Some(id), None)
            }
        };
        self.call(
            Purpose::React {
                profile: profile.clone(),
                session_id: session_id.clone(),
                row_id,
            },
            Call::MessageReact(MessageReactParams {
                profile,
                session_id,
                row_id,
                newest_role,
                emoji,
                author: None,
            }),
        );
    }

    fn begin_upload(&mut self, id: String, owner: (String, String), name: String) {
        let Some(chat) = self.chat_ref(&owner.0, &owner.1) else {
            return;
        };
        let pending = self.uploads.values().filter(|u| u.owner == owner).count();
        if self.uploads.contains_key(&id)
            || pending + chat.draft_attachments.len() >= MAX_ATTACHMENTS
        {
            return;
        }
        let state = if self.link == Link::Online {
            UploadState::Reading(0)
        } else {
            UploadState::Failed("Offline".to_owned())
        };
        self.uploads.insert(
            id,
            Upload {
                owner,
                name,
                attempt: 0,
                state,
            },
        );
    }

    pub fn has_upload(&self, id: &str) -> bool {
        self.uploads.contains_key(id)
    }

    pub fn can_start_upload_read(&self) -> bool {
        let sending = self
            .calls
            .values()
            .filter(|purpose| matches!(purpose, Purpose::Upload(..)))
            .count();
        let preparing = self
            .uploads
            .values()
            .filter(|upload| matches!(upload.state, UploadState::Preparing(..)))
            .count();
        sending + preparing < MAX_ATTACHMENTS
    }

    pub fn reading_attempt(&self, id: &str) -> Option<u64> {
        let upload = self.uploads.get(id)?;
        matches!(upload.state, UploadState::Reading(_)).then_some(upload.attempt)
    }

    pub fn staged_upload_ids(&self) -> Vec<String> {
        let Some(chat) = self.selected_bot().and_then(Bot::active_chat) else {
            return Vec::new();
        };
        chat.draft_attachments
            .iter()
            .map(|staged| staged.upload_id.clone())
            .collect()
    }

    pub fn staged_path(&self, owner: &(String, String), id: &str) -> Option<&str> {
        self.chat_ref(&owner.0, &owner.1)?
            .draft_attachments
            .iter()
            .find(|staged| staged.upload_id == id)
            .map(|staged| staged.attachment.path.as_str())
    }

    fn retry_upload(&mut self, owner: (String, String), id: String, attempt: u64) {
        if let Some(upload) = self.uploads.get_mut(&id)
            && upload.owner == owner
            && upload.attempt == attempt
            && matches!(upload.state, UploadState::Failed(_))
            && self.link == Link::Online
        {
            upload.attempt += 1;
            upload.state = UploadState::Reading(0);
        }
    }

    fn upload_read(&mut self, id: String, attempt: u64, result: Result<(String, String), String>) {
        let Some(upload) = self.uploads.get_mut(&id) else {
            return;
        };
        if upload.attempt != attempt || !matches!(upload.state, UploadState::Reading(_)) {
            return;
        }
        let (mime, payload) = match result {
            Ok(pair) => pair,
            Err(message) => {
                upload.state = UploadState::Failed(message);
                return;
            }
        };
        if mime.starts_with("image/") && !self.explicit_attachments {
            upload.state = UploadState::Preparing(mime, payload);
            if !self
                .calls
                .values()
                .any(|p| matches!(p, Purpose::PrepareImages))
            {
                self.call(Purpose::PrepareImages, Call::RuntimeDescribe);
            }
            return;
        }
        let (profile, session_id) = upload.owner.clone();
        let call = if mime.starts_with("image/") {
            Call::ImageAttachBytes(ImageAttachBytesParams {
                profile,
                session_id,
                content_base64: payload,
                filename: Some(upload.name.clone()),
            })
        } else {
            Call::FileAttach(FileAttachParams {
                profile,
                session_id,
                path: None,
                data_url: Some(payload),
                name: Some(upload.name.clone()),
            })
        };
        upload.state = UploadState::Sending(mime);
        self.call(Purpose::Upload(id, attempt), call);
    }

    fn prepare_images(&mut self) {
        let mut ready = Vec::new();
        for (id, upload) in &mut self.uploads {
            if let UploadState::Preparing(mime, payload) = &mut upload.state {
                if self.explicit_attachments {
                    ready.push((
                        id.clone(),
                        upload.attempt,
                        (std::mem::take(mime), std::mem::take(payload)),
                    ));
                    upload.state = UploadState::Reading(100);
                } else {
                    upload.state = UploadState::Failed("Image uploads unavailable".into());
                }
            }
        }
        for (id, attempt, image) in ready {
            self.upload_read(id, attempt, Ok(image));
        }
    }

    fn uploaded_path(reply: Result<Reply, RpcError>) -> Option<(String, Option<String>)> {
        match reply {
            Ok(Reply::ImageAttachBytes(image)) if image.attached => {
                image.path.map(|path| (path, None))
            }
            Ok(Reply::FileAttach(file))
                if file.attached && file.uploaded && !file.ref_text.trim().is_empty() =>
            {
                Some((file.path, Some(file.ref_text)))
            }
            _ => None,
        }
        .filter(|(path, _)| !path.trim().is_empty())
    }

    fn finish_upload(&mut self, id: String, attempt: u64, reply: Result<Reply, RpcError>) {
        let Some(upload) = self.uploads.get_mut(&id) else {
            return;
        };
        if upload.attempt != attempt || !matches!(upload.state, UploadState::Sending(_)) {
            return;
        }
        let Some((path, ref_text)) = Self::uploaded_path(reply) else {
            upload.state = UploadState::Failed("Upload failed".to_owned());
            return;
        };
        if let Some(upload) = self.uploads.remove(&id)
            && let UploadState::Sending(mime) = upload.state
            && let Some(chat) = self.chat_mut(&upload.owner.0, &upload.owner.1)
        {
            chat.draft_attachments.push(StagedAttachment {
                upload_id: id,
                attachment: Attachment {
                    name: upload.name,
                    mime,
                    path,
                },
                ref_text,
            });
        }
    }

    fn detach_attachment(&mut self, (profile, session_id): (String, String), id: &str) {
        if let Some(upload) = self.uploads.get(id)
            && upload.owner.0 == profile
            && upload.owner.1 == session_id
        {
            self.uploads.remove(id);
            return;
        }
        if let Some(chat) = self.chat_mut(&profile, &session_id) {
            chat.draft_attachments
                .retain(|staged| staged.upload_id != id);
        }
    }

    fn selected_chat_pair(&self) -> Option<(String, String)> {
        let bot = self.selected_bot()?;
        let session_id = bot.active_chat_id()?.to_owned();
        Some((bot.profile.clone(), session_id))
    }

    fn chat_ref(&self, profile: &str, session_id: &str) -> Option<&BotChat> {
        self.bots
            .iter()
            .find(|bot| bot.profile == profile)?
            .chats
            .iter()
            .find(|chat| chat.id == session_id)
    }

    fn chat_mut(&mut self, profile: &str, session_id: &str) -> Option<&mut BotChat> {
        self.bot_mut(profile)?
            .chats
            .iter_mut()
            .find(|chat| chat.id == session_id)
    }
}

fn build_submit_call(
    profile: &str,
    session_id: &str,
    outgoing: &Outgoing,
    clarify_batch: bool,
) -> Call {
    let mut text = outgoing
        .wire_text
        .as_ref()
        .unwrap_or(&outgoing.text)
        .clone();
    for ref_text in &outgoing.file_refs {
        if !text.contains(ref_text.as_str()) {
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(ref_text);
        }
    }
    let wire_attachments: Vec<PromptAttachment> = outgoing
        .attachments
        .iter()
        .filter(|att| att.mime.starts_with("image/"))
        .map(|att| PromptAttachment {
            path: att.path.clone(),
            mime: att.mime.clone(),
        })
        .collect();
    Call::PromptSubmit(PromptSubmitParams {
        profile: profile.to_owned(),
        session_id: session_id.to_owned(),
        text,
        submission_id: outgoing.submission_id.clone(),
        attachments: wire_attachments,
        clarify_batch,
    })
}

fn apply_session_info_meta(chat: &mut BotChat, info: &hermes_proto::SessionInfo) {
    if let Some(rev) = info.revision {
        chat.revision = rev;
    }
    if let Some(title) = info.title.as_ref().filter(|t| !t.is_empty()) {
        chat.derived_title(title);
    }
    if let Some(model) = info.model.as_ref().filter(|m| !m.is_empty()) {
        chat.model.clone_from(model);
    }
    if let Some(provider) = info.provider.as_ref().filter(|p| !p.is_empty()) {
        chat.provider.clone_from(provider);
    }
}

fn canonical_provider_slug(provider: &ModelOptionProvider) -> String {
    if !provider.is_user_defined
        || provider.slug == "custom"
        || provider.slug.starts_with("custom:")
    {
        return provider.slug.clone();
    }
    provider
        .aliases
        .iter()
        .find(|alias| alias.starts_with("custom:"))
        .cloned()
        .unwrap_or_else(|| format!("custom:{}", provider.slug))
}

fn without_cli_hint(message: &str) -> &str {
    let Some(hint) = message.find('`') else {
        return message;
    };
    match message[..hint].rfind(". ") {
        Some(end) => &message[..=end],
        None => message,
    }
}

fn routine(job: CronJob) -> Routine {
    let state = RoutineState::parse(job.state.as_deref(), job.enabled);
    Routine {
        id: job.job_id,
        name: job.name,
        schedule: schedule_words(&job.schedule),
        enabled: job.enabled,
        next_run: job.next_run_at,
        state,
        last_run: job.last_run_at,
        last_status: job.last_status,
        prompt_preview: job.prompt_preview,
        notice: job
            .last_fire_error
            .or(job.last_error)
            .or(job.last_delivery_error),
        execution: Default::default(),
    }
}

fn mcp_server(row: McpServerRow) -> McpServer {
    let status = match row.status {
        McpRuntimeStatus::Connected => McpStatus::Connected,
        McpRuntimeStatus::Disabled => McpStatus::Disabled,
        McpRuntimeStatus::Connecting => McpStatus::Connecting,
        McpRuntimeStatus::Failed => McpStatus::Failed,
        McpRuntimeStatus::Lazy => McpStatus::Lazy,
        McpRuntimeStatus::Configured => McpStatus::Configured,
    };
    McpServer {
        name: row.name,
        transport: row.transport,
        tools: row.tools,
        status,
        needs_auth: row.needs_auth,
    }
}

fn slash_commands(catalog: CommandsCatalogReply) -> Vec<SlashCommand> {
    let mut seen = BTreeMap::new();
    let mut out = Vec::new();
    for category in catalog.categories {
        for pair in category.pairs {
            if let Some(name) = pair.first().filter(|s| !s.is_empty())
                && seen.insert(name.clone(), ()).is_none()
            {
                let description = pair.get(1).cloned().unwrap_or_default();
                out.push(SlashCommand {
                    name: name.clone(),
                    description,
                    category: category.name.clone(),
                });
            }
        }
    }
    for pair in catalog.pairs {
        if let Some(name) = pair.first().filter(|s| !s.is_empty())
            && seen.insert(name.clone(), ()).is_none()
        {
            let description = pair.get(1).cloned().unwrap_or_default();
            let category = if catalog.skills.contains_key(name) {
                "Skills".to_owned()
            } else {
                String::new()
            };
            out.push(SlashCommand {
                name: name.clone(),
                description,
                category,
            });
        }
    }
    out
}

fn plugin(row: PluginRow) -> Plugin {
    Plugin {
        name: row.name,
        version: row.version,
        enabled: row.enabled,
    }
}

impl Bot {
    fn blank(profile: String) -> Self {
        Self {
            profile,
            name: String::new(),
            raw_display_name: String::new(),
            description: String::new(),
            model: String::new(),
            provider: String::new(),
            verifying_model: None,
            is_default: false,
            bot_chat_id: None,
            bot_chat_attach: Attach::Detached,
            selected_chat: None,
            chats: Vec::new(),
            live_listed: None,
            stored_listed: None,
            preview: String::new(),
            last_active_unix: None,
            saved_rows: Vec::new(),
            pending_bot_outbox: Vec::new(),
            pending_meta: Vec::new(),
            unread: false,
            routines: None,
            routine_owner: None,
            routine_error: None,
            inbox: None,
            mcp_servers: None,
            meta: BotMeta::default(),
        }
    }

    fn merged(existing: Option<Self>, row: ProfileRow) -> Self {
        let meta = BotMeta::from_profile(&row);
        let summary = row.canonical_session;
        let listed_active = summary
            .as_ref()
            .and_then(|session| session.last_active)
            .map(|seconds| seconds as i64);
        let raw_display_name = row.display_name.clone();
        let name = resolve_bot_name(&row.name, &raw_display_name, &meta);
        let stored_id = summary
            .as_ref()
            .and_then(|session| session.resolved_id.clone().or_else(|| session.id.clone()));
        let preview = summary
            .as_ref()
            .and_then(|session| session.preview.as_deref())
            .map(preview_of)
            .unwrap_or_default();
        let mut bot = existing.unwrap_or_else(|| Self::blank(row.name));
        bot.name = name;
        bot.raw_display_name = raw_display_name;
        bot.description = row.description;
        if let Some(model) = row.model.filter(|m| !m.is_empty()) {
            bot.model = model;
            bot.provider = row.provider.unwrap_or_default();
        }
        bot.is_default = row.is_default;
        bot.routine_owner = row.path;
        bot.meta = meta;
        for patch in bot.pending_meta.clone() {
            bot.apply_meta_patch(&patch);
        }
        bot.last_active_unix = bot.last_active_unix.max(listed_active);
        if !preview.is_empty() && bot.bot_chat().and_then(|c| c.session.as_ref()).is_none() {
            bot.preview.clone_from(&preview);
        }
        if let Some(id) = stored_id {
            bot.bot_chat_id = Some(id.clone());
            if let Some(chat) = bot.chats.iter_mut().find(|chat| chat.id == id) {
                if chat.session.is_none() && !preview.is_empty() {
                    chat.preview = preview;
                }
                chat.last_active_unix = chat.last_active_unix.max(listed_active);
            } else {
                bot.chats.push(BotChat::from_id(
                    id,
                    CHAT_TITLE.to_owned(),
                    true,
                    bot.model.clone(),
                    preview,
                    listed_active,
                ));
            }
        }
        bot.sync_summary_from_chats();
        bot
    }

    fn restored(saved: SavedBot) -> Self {
        let mut bot = Self::blank(saved.profile);
        bot.name = saved.name;
        bot.description = saved.description;
        bot.model = saved.model;
        bot.bot_chat_id = saved.stored_session;
        bot.preview = saved.preview;
        bot.last_active_unix = saved.last_active_unix;
        bot.unread = saved.unread;
        bot.meta.shape = saved.look_shape;
        bot.meta.color = saved.look_color;
        bot.meta.extras = saved.look_extras;
        bot.meta.pinned = saved.pinned;
        bot.meta.pin_order = saved.pin_order;
        bot.meta.section_id = saved.section_id;
        bot.meta.section_name = saved.section_name;
        bot.meta.hidden = saved.hidden;
        bot
    }

    fn saved(&self) -> SavedBot {
        SavedBot {
            profile: self.profile.clone(),
            name: self.name.clone(),
            preview: self.preview.clone(),
            last_active_unix: self.last_active_unix,
            stored_session: self.bot_chat_id.clone(),
            unread: self.unread,
            description: self.description.clone(),
            model: self.model.clone(),
            look_shape: self.meta.shape.clone(),
            look_color: self.meta.color.clone(),
            look_extras: self.meta.extras.clone(),
            pinned: self.meta.pinned,
            pin_order: self.meta.pin_order,
            section_id: self.meta.section_id.clone(),
            section_name: self.meta.section_name.clone(),
            hidden: self.meta.hidden,
        }
    }

    fn apply_meta_patch(&mut self, patch: &BotMetaPatch) {
        self.meta.apply_patch(patch);
        self.name = resolve_bot_name(&self.profile, &self.raw_display_name, &self.meta);
    }

    fn bot_chat(&self) -> Option<&BotChat> {
        let id = self.bot_chat_id.as_deref();
        self.chats
            .iter()
            .find(|chat| chat.is_bot_chat || id == Some(chat.id.as_str()))
    }

    fn bot_chat_mut(&mut self) -> Option<&mut BotChat> {
        let id = self.bot_chat_id.clone();
        self.chats
            .iter_mut()
            .find(|chat| chat.is_bot_chat || id.as_deref() == Some(chat.id.as_str()))
    }

    fn active_chat_id(&self) -> Option<&str> {
        self.selected_chat
            .as_deref()
            .or(self.bot_chat_id.as_deref())
    }

    fn active_chat(&self) -> Option<&BotChat> {
        let id = self.active_chat_id()?;
        self.chats.iter().find(|chat| chat.id == id)
    }

    fn active_chat_mut(&mut self) -> Option<&mut BotChat> {
        let id = self.active_chat_id()?.to_owned();
        self.chats.iter_mut().find(|chat| chat.id == id)
    }

    fn remove_chat(&mut self, session_id: &str) {
        self.chats
            .retain(|chat| chat.id != session_id || chat.is_bot_chat);
        if self.selected_chat.as_deref() == Some(session_id) {
            self.selected_chat = self.bot_chat_id.clone();
        }
    }

    fn summary(&self) -> BotSummary {
        let activity = self.combined_activity();
        let any_unread = self.unread || self.chats.iter().any(|chat| chat.unread);
        let attention = match (&activity, any_unread) {
            (Activity::Blocked, _) => Attention::NeedsAnswer,
            (_, true) => Attention::Unread,
            (_, false) => Attention::None,
        };
        BotSummary {
            profile: self.profile.clone(),
            name: self.name.clone(),
            preview: self.preview.clone(),
            last_active_unix: self.last_active_unix,
            activity,
            attention,
            pinned: self.meta.pinned.unwrap_or(self.is_default),
            pin_order: self.meta.pin_order,
            section: self.meta.section_name.clone(),
            description: self.description.clone(),
            model: self.model.clone(),
            provider: self.provider.clone(),
            is_default: self.is_default,
            look_shape: self.meta.shape.clone(),
            look_color: self.meta.color.clone(),
            look_extras: self.meta.extras.clone(),
            hidden: self.meta.hidden,
            bot_chat_id: self.bot_chat_id.clone(),
        }
    }

    fn combined_activity(&self) -> Activity {
        if self
            .chats
            .iter()
            .any(|chat| chat.activity() == Activity::Blocked)
        {
            return Activity::Blocked;
        }
        if let Some(chat) = self.active_chat() {
            let act = chat.activity();
            if act != Activity::Idle {
                return act;
            }
        }
        self.chats
            .iter()
            .map(BotChat::activity)
            .find(|act| *act != Activity::Idle)
            .unwrap_or(Activity::Idle)
    }

    fn sync_summary_from_chats(&mut self) {
        if let Some((preview, last_active)) = self
            .bot_chat()
            .map(|chat| (chat.preview.clone(), chat.last_active_unix))
        {
            if !preview.is_empty() {
                self.preview = preview;
            }
            self.last_active_unix = self.last_active_unix.max(last_active);
        }
    }
}

fn resolve_bot_name(profile: &str, raw_display_name: &str, meta: &BotMeta) -> String {
    if let Some(name) = meta.display_name.as_ref().filter(|n| !n.is_empty()) {
        return name.clone();
    }
    if !raw_display_name.is_empty() {
        return raw_display_name.to_owned();
    }
    profile.to_owned()
}
