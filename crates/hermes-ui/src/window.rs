use std::cell::RefCell;
use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::{
    base::{
        input::{InputAccessibility, InputEvent, InputState},
        motion::{Transition, TransitionState},
    },
    prelude::FluentBuilder as _,
    *,
};
use hermes_avatar::{Color, Identity, pose};
use hermes_core::{
    Activity, ActivityLine, Attachment, Attention, BotSummary, ChatSummary, Creation, Link,
    McpServer, ModelCatalog, ModelChoice, ModelConfirm, Routine, Row, RowId, SlashCommand, Step,
};

use crate::avatar::Avatar;
use crate::avatar_editor::{AvatarEditor, bot_identity, bot_look};
use crate::blocks::{OpenFileHandler, OpenUrlHandler};
use crate::cards::AnswerBatchHandler;
use crate::composer::{Composer, DetachHandler, InterruptHandler, PasteImageHandler, PathsHandler};
use crate::context_menu::{
    BotAction, BotActionHandler, ChatMenuCallbacks, ConfirmSpec, ContextMenuState, MenuAnchor,
    NamePrompt, NamePromptConfig, NameSubmitHandler, ServerMenuCallbacks, build_bot_menu,
    build_chat_menu, build_section_menu, build_server_menu, confirm_dialog, context_menu_overlay,
};
use crate::form::field_editor_style;
use crate::header::{ChatHeader, chat_header};
use crate::inspector::{
    Conversation, DetailsCallbacks, DetailsPanel, DetailsTab, SessionInspector, SkillItem,
    StringHandler, inspector,
};
use crate::model_menu::{ChooseModelHandler, ModelMenu, ModelState, PickModelHandler};
use crate::motion::WindowPrefs;
use crate::new_bot::{CreateBotHandler, NewBot, NewBotConfig};
use crate::palette::{CommandPalette, PaletteAction, PaletteChoice, PaletteSpec};
use crate::routine_dialog::{
    RoutineAction, RoutineActionHandler, RoutineDialog, RoutineDialogHandlers, RoutineIntent,
    RoutineRunItem,
};
use crate::settings::{
    AccentMode, SendKey, SettingsModal, SettingsModalSpec, SettingsTab, ThemeMode, UserPrefs,
    UserPrefsHandler,
};
use crate::shortcuts::{
    CloseWindow, DismissOverlay, FocusComposer, NewBotAction, NewChatAction, NextBot, OpenPalette,
    OpenSettings, OpenShortcuts, PageDown, PageUp, PreviousBot, ResetZoom, ScrollToBottom,
    ScrollToTop, SearchBots, SelectBot1, SelectBot2, SelectBot3, SelectBot4, SelectBot5,
    SelectBot6, SelectBot7, SelectBot8, SelectBot9, ShortcutsSheet, ToggleDetails, ZoomIn, ZoomOut,
};
use crate::sidebar::{
    BoundsHandler, ClickHandler, DraggedBot, DropTarget, InlineRename, InlineRenameTarget,
    RailHover, RailPart, RailPopoverSpec, SelectBotHandler, Sidebar, SidebarActions,
    SidebarAvatars, activity_to_avatar_state, rail_chats_popover, roster_order, sidebar,
};
use crate::tokens::px;
use crate::tokens::{self, Appearance, Palette};
use crate::transcript::{AnswerHandler, ReactHandler, ReplyHandler, Transcript};

mod file_preview;
pub use file_preview::FilePreview;
mod routine_editor;
mod search;

mod queue;

actions!(hermes_ui, [ToggleSidebar]);

pub type PrefsHandler = Rc<dyn Fn(WindowPrefs, &mut Window, &mut App)>;
pub type DraftsHandler = Rc<dyn Fn(&BTreeMap<String, String>, &mut Window, &mut App)>;

const EMPTY_SUBTITLE: &str = "Send a message to start chatting.";
const REFUSED: &str = "The session token is missing or was refused.";
const REFUSED_ADVICE: &str = "Sign out in Settings and sign in again.";
const RAIL_TRANSITION_THRESHOLD: f32 = 130.0;

#[derive(Default)]
struct KeysBound(bool);

impl Global for KeysBound {}

pub struct WindowState {
    pub bots: Vec<BotSummary>,
    pub selected: Option<String>,
    pub rows: Vec<Row>,
    pub link: Link,
    pub server: String,
    pub now_unix: i64,
    pub utc_offset: i64,
    pub avatar_t: f32,
    pub prefs: WindowPrefs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ResizeDrag {
    Sidebar,
    Details,
}

struct RailPreview {
    profile: String,
    chats: Vec<ChatSummary>,
}

type MediaLoader = Rc<
    dyn Fn(
        &str,
        &mut Window,
        &mut App,
    ) -> Option<Result<std::sync::Arc<RenderImage>, ImageCacheError>>,
>;
type AttachmentTarget = Rc<RefCell<Option<((String, String), usize)>>>;
type SkillContentHandler = Rc<dyn Fn(&str, &str, &mut Window, &mut App)>;

type ChatCopyHandler = Rc<dyn Fn(&str, &str, hermes_core::ChatCopy, &mut Window, &mut App)>;

pub struct BotWindow {
    attachment_target: AttachmentTarget,
    media_loader: Option<MediaLoader>,
    bots: Vec<BotSummary>,
    selected: Option<String>,
    shown: Option<String>,
    link: Link,
    server: String,
    appearance: Appearance,
    now_unix: i64,
    utc_offset: i64,
    avatar_t: f32,
    prefs: WindowPrefs,
    drag: Option<ResizeDrag>,
    sidebar_motion: TransitionState<f32>,
    details_motion: TransitionState<f32>,
    inspector_open: bool,
    routines: Option<Vec<Routine>>,
    routine_error: Option<String>,
    inbox: Option<hermes_core::Inbox>,
    creation: Creation,
    new_bot: Option<Entity<NewBot>>,
    transcript: Entity<Transcript>,
    composer: Entity<Composer>,
    focus_handle: FocusHandle,
    on_select: Option<SelectBotHandler>,
    on_create: Option<CreateBotHandler>,
    on_inspect: Option<StringHandler>,
    on_inspect_session: Option<SessionInspector>,
    on_sign_out: Option<ClickHandler>,
    on_prefs: Option<PrefsHandler>,
    on_reply: Option<ReplyHandler>,
    system_appearance: Appearance,
    user_prefs: UserPrefs,
    chats: Vec<ChatSummary>,
    selected_chat: Option<String>,
    visits: Vec<(String, String)>,
    visit: usize,
    server_version: Option<String>,
    palette: Option<Entity<CommandPalette>>,
    palette_focus: Option<FocusHandle>,
    history_search: Option<crate::HistorySearch>,
    find: Option<search::Find>,
    shortcuts: Option<Entity<ShortcutsSheet>>,
    settings_modal: Option<Entity<SettingsModal>>,
    file_preview: Option<file_preview::Dialog>,
    on_user_prefs: Option<UserPrefsHandler>,
    on_toggle_details: Option<ClickHandler>,
    on_reconnect: Option<ClickHandler>,
    drafts: BTreeMap<String, String>,
    draft_replies: BTreeMap<String, String>,
    details_tab: DetailsTab,
    reveal_skills: bool,
    skills: Option<Vec<SkillItem>>,
    expanded_skill: Option<String>,
    skill_contents: BTreeMap<String, String>,
    other_skills_open: bool,
    mcp_servers: Option<Vec<McpServer>>,
    steps: Vec<Step>,
    conversation: Conversation,
    expanded_child: Option<String>,
    routine_runs: BTreeMap<String, Vec<RoutineRunItem>>,
    routine_dialog: Option<Entity<RoutineDialog>>,
    routine_editor: Option<routine_editor::Editor>,
    on_edit_routine: Option<Rc<dyn Fn(hermes_core::RoutineEditRequest) -> bool>>,
    name_editor: Option<(Entity<InputState>, Subscription)>,
    on_routine: Option<RoutineActionHandler>,
    on_load_skill_content: Option<SkillContentHandler>,
    on_open_file: Option<StringHandler>,
    on_drafts: Option<DraftsHandler>,
    on_drop_paths: Option<PathsHandler>,
    shown_chat: Option<String>,
    avatars: SidebarAvatars,
    collapsed_sections: HashSet<String>,
    hidden_expanded: bool,
    rail_preview: Option<RailPreview>,
    rail_timer: Option<Task<()>>,
    rail_target: Option<(String, RailPart)>,
    context_menu: Option<ContextMenuState>,
    menu_focus: Option<FocusHandle>,
    model: ModelState,
    confirm: Option<ConfirmSpec>,
    name_prompt: Option<Entity<NamePrompt>>,
    queue: queue::QueueBar,
    inline_rename: Option<(InlineRenameTarget, Entity<InputState>, Subscription)>,
    avatar_editor: Option<Entity<AvatarEditor>>,
    drop_hover: Option<DropTarget>,
    sidebar_actions: SidebarActions,
    on_chat_copy: Option<ChatCopyHandler>,
    _subscriptions: [Subscription; 2],
}

impl BotWindow {
    pub fn new(
        state: WindowState,
        on_send: impl Fn(hermes_core::Submission, &mut Window, &mut App) -> bool + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        bind_keys_once(cx);
        let appearance = Appearance::from(window.appearance());
        let prefs = state.prefs.clamped();
        let placeholder = composer_placeholder(&state.bots, state.selected.as_deref());
        let active_activity = active_activity(&state.bots, state.selected.as_deref());
        let bot_color = active_bot_color(&state.bots, state.selected.as_deref());
        let bot_identity = active_bot_identity(&state.bots, state.selected.as_deref());
        let bot_model = active_bot_model(&state.bots, state.selected.as_deref());
        let running = active_activity != Activity::Idle;
        let transcript = cx.new(|cx| {
            let mut transcript = Transcript::new(&state.rows, appearance, bot_color, cx);
            transcript.set_bot_identity(bot_identity, cx);
            transcript.set_activity(&active_activity, cx);
            transcript.set_clock(state.now_unix, state.utc_offset, state.avatar_t, cx);
            transcript
        });
        let composer_entity = cx.entity();
        let composer = cx.new(|cx| {
            let mut composer = Composer::new(placeholder, appearance, on_send, window, cx);
            composer.set_owner(state.selected.clone(), None);
            composer.set_running(running, cx);
            composer.set_bot_color(bot_color, cx);
            composer.set_on_draft_change(Rc::new(move |text, window, cx| {
                composer_entity.update(cx, |this, cx| this.record_draft(text, window, cx));
            }));
            composer
        });
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        let appearance_changed = cx.observe_window_appearance(window, |this, window, cx| {
            this.system_appearance = Appearance::from(window.appearance());
            if this.user_prefs.theme == ThemeMode::System {
                this.set_appearance(this.system_appearance, cx);
            }
        });
        let bounds_changed = cx.observe_window_bounds(window, |_, _, cx| {
            cx.notify();
        });
        let details_motion = TransitionState::default();
        let _ = details_motion.sample(0.0, Transition::new(Duration::ZERO), window, cx);

        Self {
            bots: state.bots,
            shown: state.selected.clone(),
            selected: state.selected,
            link: state.link,
            server: state.server,
            appearance,
            now_unix: state.now_unix,
            utc_offset: state.utc_offset,
            avatar_t: state.avatar_t,
            prefs,
            drag: None,
            sidebar_motion: TransitionState::default(),
            details_motion,
            inspector_open: false,
            routines: None,
            routine_error: None,
            inbox: None,
            creation: Creation::Idle,
            new_bot: None,
            transcript,
            composer,
            focus_handle,
            on_select: None,
            on_create: None,
            on_inspect: None,
            on_inspect_session: None,
            on_sign_out: None,
            on_prefs: None,
            on_reply: None,
            system_appearance: appearance,
            user_prefs: UserPrefs::default(),
            chats: Vec::new(),
            selected_chat: None,
            visits: Vec::new(),
            visit: 0,
            server_version: None,
            palette: None,
            palette_focus: None,
            history_search: None,
            find: None,
            shortcuts: None,
            settings_modal: None,
            file_preview: None,
            on_user_prefs: None,
            on_toggle_details: None,
            on_reconnect: None,
            drafts: BTreeMap::new(),
            draft_replies: BTreeMap::new(),
            details_tab: DetailsTab::Activity,
            reveal_skills: false,
            skills: None,
            expanded_skill: None,
            skill_contents: BTreeMap::new(),
            other_skills_open: false,
            mcp_servers: None,
            steps: Vec::new(),
            conversation: Conversation::default(),
            expanded_child: None,
            routine_runs: BTreeMap::new(),
            routine_dialog: None,
            routine_editor: None,
            on_edit_routine: None,
            name_editor: None,
            on_routine: None,
            on_load_skill_content: None,
            on_open_file: None,
            attachment_target: Rc::default(),
            media_loader: None,
            on_drafts: None,
            on_drop_paths: None,
            shown_chat: None,
            avatars: SidebarAvatars::default(),
            collapsed_sections: HashSet::new(),
            hidden_expanded: false,
            rail_preview: None,
            rail_timer: None,
            rail_target: None,
            context_menu: None,
            menu_focus: None,
            model: ModelState {
                current: bot_model,
                ..ModelState::default()
            },
            confirm: None,
            name_prompt: None,
            queue: Default::default(),
            inline_rename: None,
            avatar_editor: None,
            drop_hover: None,
            sidebar_actions: SidebarActions::default(),
            on_chat_copy: None,
            _subscriptions: [appearance_changed, bounds_changed],
        }
    }

    pub fn set_on_answer(&mut self, handler: AnswerHandler, cx: &mut Context<Self>) {
        self.transcript
            .update(cx, |transcript, _| transcript.set_on_answer(handler));
    }

    pub fn set_on_react(&mut self, handler: ReactHandler, cx: &mut Context<Self>) {
        self.transcript
            .update(cx, |transcript, _| transcript.set_on_react(handler));
    }

    pub fn set_on_reply(&mut self, handler: ReplyHandler, cx: &mut Context<Self>) {
        self.on_reply = Some(handler);
        let entity = cx.entity();
        self.transcript.update(cx, |transcript, _| {
            transcript.set_on_reply(Rc::new(move |row_id, quote, window, cx| {
                entity.update(cx, |this, cx| {
                    this.apply_reply_quote(row_id, quote, window, cx);
                });
            }));
        });
    }

    pub fn set_on_open_url(&mut self, handler: OpenUrlHandler, cx: &mut Context<Self>) {
        self.transcript
            .update(cx, |transcript, _| transcript.set_on_open_url(handler));
    }

    pub fn set_on_open_file(&mut self, handler: OpenFileHandler, cx: &mut Context<Self>) {
        let inspector_handler = handler.clone();
        self.on_open_file = Some(Rc::new(move |target, window, cx| {
            inspector_handler(target, window, cx);
        }));
        self.transcript
            .update(cx, |transcript, _| transcript.set_on_open_file(handler));
    }

    pub fn set_media_loader(&mut self, loader: MediaLoader) {
        self.media_loader = Some(loader);
    }

    pub(crate) fn media_loader(window: &Window, cx: &App) -> Option<MediaLoader> {
        let root = window.root::<base::Root>()??;
        let view = root.read(cx).view().clone().downcast::<Self>().ok()?;
        view.read(cx).media_loader.clone()
    }

    pub fn attachment_target(&self) -> AttachmentTarget {
        self.attachment_target.clone()
    }

    pub fn set_uploads(&self, uploads: Vec<hermes_core::UploadChip>, cx: &mut Context<Self>) {
        self.composer
            .update(cx, |composer, cx| composer.set_uploads(uploads, cx));
    }

    pub fn set_activity_line(&mut self, line: Option<ActivityLine>, cx: &mut Context<Self>) {
        self.transcript
            .update(cx, |transcript, cx| transcript.set_activity_line(line, cx));
    }

    pub fn set_conversation(
        &mut self,
        session: Option<&hermes_core::Session>,
        inspection: Option<&std::sync::Arc<hermes_core::Inspection>>,
        cx: &mut Context<Self>,
    ) {
        let previous = self.conversation.running;
        let running = session.map(hermes_core::Session::is_running);
        self.conversation.running = running;
        let changed = match (&self.conversation.inspection, inspection) {
            (Some(old), Some(new)) => !std::sync::Arc::ptr_eq(old, new),
            (None, None) => false,
            _ => true,
        };
        if changed {
            self.conversation.inspection = inspection.cloned();
        }
        if previous != running && (previous.is_none() || running == Some(false)) {
            self.refresh_session();
        }
        if self.conversation.update(session) || changed || previous != running {
            cx.notify();
        }
    }

    pub fn set_steps(&mut self, steps: &[Step], cx: &mut Context<Self>) {
        if self.steps == steps {
            return;
        }
        self.steps = steps.to_vec();
        self.transcript.update(cx, |transcript, cx| {
            transcript.set_steps(self.steps.clone(), cx)
        });
        cx.notify();
    }

    pub fn set_unread_first(&mut self, id: Option<RowId>, cx: &mut Context<Self>) {
        self.transcript
            .update(cx, |transcript, cx| transcript.set_unread_first(id, cx));
    }

    fn apply_reply_quote(
        &mut self,
        row_id: RowId,
        quote: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.composer.update(cx, |composer, cx| {
            composer.set_reply(Some(quote.clone()), cx);
            composer.focus(window, cx);
        });
        if let Some(handler) = self.on_reply.clone() {
            handler(row_id, quote, window, cx);
        }
        cx.notify();
    }

    pub fn set_on_answer_batch(&mut self, handler: AnswerBatchHandler, cx: &mut Context<Self>) {
        self.transcript
            .update(cx, |transcript, _| transcript.on_batch = Some(handler));
    }

    pub fn set_on_interrupt(&mut self, handler: InterruptHandler, cx: &mut Context<Self>) {
        self.composer
            .update(cx, |composer, _| composer.set_on_interrupt(handler));
    }

    pub fn set_on_select(&mut self, handler: SelectBotHandler) {
        self.on_select = Some(handler);
    }

    pub fn set_on_create(&mut self, handler: CreateBotHandler) {
        self.on_create = Some(handler);
    }

    pub fn shows_profile(&self, profile: &str) -> bool {
        self.selected.as_deref() == Some(profile)
    }

    pub fn set_on_inspect(&mut self, handler: StringHandler) {
        self.on_inspect = Some(handler);
    }

    pub fn set_on_inspect_session(&mut self, handler: SessionInspector) {
        self.on_inspect_session = Some(handler);
    }

    fn request_inspection(&mut self, child: Option<String>) {
        let (Some(profile), Some(handler)) = (self.selected.clone(), &self.on_inspect_session)
        else {
            return;
        };
        let owner = hermes_core::InspectTarget {
            profile,
            session_id: self.selected_chat.clone(),
        };
        self.conversation.failed = self.link != Link::Online || !handler(owner, child);
    }

    fn refresh_session(&mut self) {
        if self.inspector_open && self.details_tab == DetailsTab::Session {
            self.expanded_child = None;
            self.request_inspection(None);
        }
    }

    pub fn set_on_sign_out(&mut self, handler: ClickHandler) {
        self.on_sign_out = Some(handler);
    }

    pub fn set_on_prefs_change(&mut self, handler: PrefsHandler) {
        self.on_prefs = Some(handler);
    }

    pub fn set_on_user_prefs_change(&mut self, handler: UserPrefsHandler) {
        self.on_user_prefs = Some(handler);
    }

    pub fn set_on_toggle_details(&mut self, handler: ClickHandler) {
        self.on_toggle_details = Some(handler);
    }

    pub fn set_on_reconnect(&mut self, handler: ClickHandler) {
        self.on_reconnect = Some(handler);
    }

    pub fn set_on_chat_copy(&mut self, handler: ChatCopyHandler) {
        self.on_chat_copy = Some(handler);
    }

    pub fn set_branch_points(&self, points: Option<&BTreeMap<RowId, u64>>, cx: &mut Context<Self>) {
        let owner = self.shown.as_ref().zip(self.shown_chat.as_ref());
        self.transcript.update(cx, |transcript, cx| {
            transcript.set_branch_points(points, cx, || {
                let (profile, session) = owner?;
                let handler = self.on_chat_copy.clone()?;
                let profile = profile.clone();
                let session = session.clone();
                Some(Rc::new(move |row, server_id, window, cx| {
                    let action = hermes_core::ChatCopy::BranchAt { row, server_id };
                    handler(&profile, &session, action, window, cx);
                }))
            });
        });
    }

    pub fn set_sidebar_actions(&mut self, actions: SidebarActions) {
        self.sidebar_actions = actions;
    }

    pub fn open_avatar_editor(
        &mut self,
        profile: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(bot) = self.bots.iter().find(|b| b.profile == profile) else {
            return;
        };
        let initial = bot_look(bot);
        let appearance = self.appearance;
        let on_save = self
            .sidebar_actions
            .on_save_look
            .clone()
            .unwrap_or_else(|| Rc::new(|_, _, _, _| {}));
        let on_close = Self::handler(cx, |this, _, cx| {
            this.avatar_editor = None;
            cx.notify();
        });
        let profile = profile.to_owned();
        self.avatar_editor = Some(
            cx.new(|cx| AvatarEditor::new(profile, initial, appearance, on_save, on_close, cx)),
        );
        cx.notify();
    }

    pub fn user_prefs(&self) -> UserPrefs {
        self.user_prefs
    }

    pub fn set_user_prefs(
        &mut self,
        prefs: UserPrefs,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.user_prefs = prefs;
        tokens::set_zoom(prefs.zoom);
        window.set_rem_size(tokens::px(tokens::REM_SIZE));
        window.refresh();
        self.composer.update(cx, |composer, cx| {
            composer.set_send_with_cmd_enter(prefs.send_key == SendKey::CmdEnter, cx);
            composer.set_busy_send(prefs.busy_send);
        });
        let platform_override = match prefs.theme {
            ThemeMode::System => None,
            ThemeMode::Light => Some(WindowAppearance::Light),
            ThemeMode::Dark => Some(WindowAppearance::Dark),
        };
        cx.set_window_appearance(platform_override);
        if prefs.theme == ThemeMode::System {
            self.system_appearance = Appearance::from(window.appearance());
        }
        let resolved = prefs.theme.resolve(self.system_appearance);
        self.set_appearance(resolved, cx);
        self.sync_active_bot(cx);
        self.sync_overlays(cx);
        cx.notify();
    }

    pub fn set_chats(&mut self, chats: &[ChatSummary], cx: &mut Context<Self>) {
        if self.chats == chats {
            return;
        }
        self.chats = chats.to_vec();
        self.sync_active_bot(cx);
        self.sync_overlays(cx);
        cx.notify();
    }

    pub fn set_server_version(&mut self, version: Option<&str>, cx: &mut Context<Self>) {
        if self.server_version.as_deref() == version {
            return;
        }
        self.server_version = version.map(str::to_owned);
        self.sync_overlays(cx);
        cx.notify();
    }

    pub fn open_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette.is_some() {
            self.close_palette(window, cx);
            return;
        }
        let entity = cx.entity();
        let on_choose = Rc::new(
            move |choice: PaletteChoice, window: &mut Window, cx: &mut App| {
                entity.update(cx, |this, cx| this.run_palette_choice(choice, window, cx));
            },
        );
        let on_close = Self::handler(cx, |this, window, cx| this.close_palette(window, cx));
        let on_exited = Self::handler(cx, |this, window, cx| this.finish_close_palette(window, cx));
        self.palette_focus = window.focused(cx);
        let spec = PaletteSpec {
            profile: self.selected.clone(),
            search: self.history_search.clone(),
            bots: sidebar_bots(&self.bots),
            chats: listed_chats(&self.chats, self.selected.as_deref(), &self.drafts).into_owned(),
            theme_mode: self.user_prefs.theme,
            appearance: self.appearance,
            on_choose,
            on_close,
            on_exited,
        };
        self.palette = Some(cx.new(|cx| CommandPalette::new(spec, window, cx)));
        cx.notify();
    }

    pub fn close_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(palette) = &self.palette else {
            return;
        };
        if cx.reduce_motion() {
            self.finish_close_palette(window, cx);
            return;
        }
        palette.update(cx, |palette, cx| palette.begin_close(cx));
        cx.notify();
    }

    fn finish_close_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette.take().is_none() {
            return;
        }
        let focus = self
            .palette_focus
            .take()
            .unwrap_or_else(|| self.focus_handle.clone());
        window.focus(&focus, cx);
        cx.notify();
    }

    pub fn open_shortcuts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.shortcuts.is_some() {
            self.close_shortcuts(window, cx);
            return;
        }
        let on_close = Self::handler(cx, |this, window, cx| this.close_shortcuts(window, cx));
        let on_exited = Self::handler(cx, |this, window, cx| {
            this.finish_close_shortcuts(window, cx)
        });
        let appearance = self.appearance;
        self.shortcuts =
            Some(cx.new(|cx| ShortcutsSheet::new(appearance, on_close, on_exited, window, cx)));
        cx.notify();
    }

    pub fn close_shortcuts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sheet) = &self.shortcuts else {
            return;
        };
        if cx.reduce_motion() {
            self.finish_close_shortcuts(window, cx);
            return;
        }
        sheet.update(cx, |sheet, cx| sheet.begin_close(cx));
        cx.notify();
    }

    fn finish_close_shortcuts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.shortcuts.take().is_none() {
            return;
        }
        self.restore_focus(window, cx);
        cx.notify();
    }

    pub fn open_settings_modal(
        &mut self,
        tab: SettingsTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(modal) = &self.settings_modal {
            modal.update(cx, |modal, cx| modal.set_tab(tab, cx));
            cx.notify();
            return;
        }
        let entity = cx.entity();
        let on_prefs: UserPrefsHandler = Rc::new(move |prefs, window, cx| {
            entity.update(cx, |this, cx| this.apply_user_prefs(prefs, window, cx));
        });
        let on_close = Self::handler(cx, |this, window, cx| this.close_settings_modal(window, cx));
        let on_exited = Self::handler(cx, |this, window, cx| {
            this.finish_close_settings_modal(window, cx)
        });
        let spec = SettingsModalSpec {
            tab,
            prefs: self.user_prefs,
            server: self.server.clone(),
            link: self.link,
            server_version: self.server_version.clone(),
            appearance: self.appearance,
            on_prefs,
            on_reconnect: self.on_reconnect.clone(),
            on_sign_out: self.on_sign_out.clone(),
            on_close,
            on_exited,
        };
        self.settings_modal = Some(cx.new(|cx| SettingsModal::new(spec, window, cx)));
        cx.notify();
    }

    pub fn close_settings_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(modal) = &self.settings_modal else {
            return;
        };
        if modal.update(cx, |modal, cx| modal.dismiss_menu(cx)) {
            return;
        }
        if cx.reduce_motion() {
            self.finish_close_settings_modal(window, cx);
            return;
        }
        modal.update(cx, |modal, cx| modal.begin_close(cx));
        cx.notify();
    }

    fn finish_close_settings_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_modal.take().is_none() {
            return;
        }
        self.restore_focus(window, cx);
        cx.notify();
    }

    pub fn new_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(profile) = self.selected.clone()
            && let Some(handler) = self.sidebar_actions.on_create_chat.clone()
        {
            handler(&profile, window, cx);
        }
    }

    pub fn toggle_details(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_inspector(window, cx);
        if let Some(handler) = self.on_toggle_details.clone() {
            handler(window, cx);
        }
    }

    pub fn focus_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.composer
            .update(cx, |composer, cx| composer.focus(window, cx));
    }

    pub fn zoom_by(&mut self, steps: f32, window: &mut Window, cx: &mut Context<Self>) {
        let zoom = tokens::zoom_step(self.user_prefs.zoom, steps);
        self.apply_user_prefs(
            UserPrefs {
                zoom,
                ..self.user_prefs
            },
            window,
            cx,
        );
    }

    pub fn reset_zoom(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_user_prefs(
            UserPrefs {
                zoom: tokens::ZOOM_DEFAULT,
                ..self.user_prefs
            },
            window,
            cx,
        );
    }

    pub fn select_bot_index(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(palette) = self.palette.clone() {
            palette.update(cx, |palette, cx| palette.choose(index, window, cx));
            return;
        }
        let ordered = ordered_visible_profiles(&self.bots);
        if let Some(profile) = ordered.get(index).cloned() {
            self.select(&profile, window, cx);
        }
    }

    pub fn step_bot(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        let ordered = ordered_visible_profiles(&self.bots);
        if ordered.is_empty() {
            return;
        }
        let current = self
            .selected
            .as_deref()
            .and_then(|sel| ordered.iter().position(|p| p == sel))
            .unwrap_or(0) as isize;
        let next = (current + delta).rem_euclid(ordered.len() as isize) as usize;
        self.select(&ordered[next], window, cx);
    }

    pub fn select_bot_and_chat(
        &mut self,
        profile: &str,
        session_id: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(session_id) = session_id else {
            self.select(profile, window, cx);
            return;
        };
        self.close_preview();
        self.set_selected(Some(profile.to_owned()), window, cx);
        self.set_selected_chat(Some(session_id.to_owned()), window, cx);
        if let Some(handler) = self.sidebar_actions.on_select_chat.clone() {
            handler(profile, session_id, window, cx);
        }
        cx.notify();
    }

    pub fn dismiss_top_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if cx.stop_active_drag(window) {
            self.drop_hover = None;
            cx.notify();
        } else if self.context_menu.is_some() {
            self.close_menu(window, cx);
        } else if self.file_preview.take().is_some()
            || self.confirm.take().is_some()
            || self.model.menu.take().is_some()
            || self.name_prompt.take().is_some()
            || self.avatar_editor.take().is_some()
            || self.inline_rename.take().is_some()
        {
            self.restore_focus(window, cx);
            cx.notify();
        } else if self.palette.is_some() {
            self.close_palette(window, cx);
        } else if self.shortcuts.is_some() {
            self.close_shortcuts(window, cx);
        } else if self.settings_modal.is_some() {
            self.close_settings_modal(window, cx);
        } else if self.routine_editor.is_some() {
            self.close_routine_editor(window, cx);
        } else if self.routine_dialog.is_some() {
            self.routine_dialog = None;
            self.restore_focus(window, cx);
            cx.notify();
        } else if self.new_bot.is_some() {
            self.close_new_bot(window, cx);
        } else if self.name_editor.is_some() {
            self.cancel_rename_bot(cx);
        } else if self.rail_preview.is_some() || self.rail_timer.is_some() {
            self.close_preview();
            cx.notify();
        } else if self.transcript.update(cx, Transcript::dismiss_overlay) {
            cx.notify();
        } else if self.find.is_some() {
            self.close_find(window, cx);
        } else if self.inspector_open {
            self.close_inspector(cx);
        } else {
            cx.propagate();
        }
    }

    pub fn switch_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next = self.user_prefs.theme.toggle_from(self.appearance);
        self.apply_user_prefs(
            UserPrefs {
                theme: next,
                ..self.user_prefs
            },
            window,
            cx,
        );
    }

    fn apply_user_prefs(&mut self, prefs: UserPrefs, window: &mut Window, cx: &mut Context<Self>) {
        self.set_user_prefs(prefs, window, cx);
        if let Some(handler) = self.on_user_prefs.clone() {
            handler(prefs, window, cx);
        }
    }

    fn run_palette_choice(
        &mut self,
        choice: PaletteChoice,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(choice, PaletteChoice::Message { .. }) {
            self.finish_close_palette(window, cx);
        } else {
            self.close_palette(window, cx);
        }
        match choice {
            PaletteChoice::Bot(profile) => self.select(&profile, window, cx),
            PaletteChoice::Chat { profile, session } => {
                self.select_bot_and_chat(&profile, Some(&session), window, cx);
            }
            PaletteChoice::Message {
                profile,
                session,
                query,
                snippet,
            } => {
                if self.selected.as_ref() == Some(&profile) {
                    self.close_find(window, cx);
                    self.select_bot_and_chat(&profile, Some(&session), window, cx);
                    self.open_find(query, snippet, window, cx);
                }
            }
            PaletteChoice::Action(action) => self.run_palette_action(action, window, cx),
        }
    }

    fn run_palette_action(
        &mut self,
        action: PaletteAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            PaletteAction::NewBot => self.new_bot(window, cx),
            PaletteAction::NewChat => self.new_chat(window, cx),
            PaletteAction::ToggleSidebar => self.toggle_sidebar(window, cx),
            PaletteAction::ToggleDetails => self.toggle_details(window, cx),
            PaletteAction::Settings => self.open_settings_modal(SettingsTab::General, window, cx),
            PaletteAction::Shortcuts => self.open_shortcuts(window, cx),
            PaletteAction::SwitchTheme => self.switch_theme(window, cx),
            PaletteAction::SignOut => {
                if let Some(handler) = self.on_sign_out.clone() {
                    handler(window, cx);
                }
            }
        }
    }

    fn sync_overlays(&mut self, cx: &mut Context<Self>) {
        if let Some(modal) = &self.settings_modal {
            let prefs = self.user_prefs;
            let link = self.link;
            let version = self.server_version.clone();
            modal.update(cx, |modal, cx| {
                modal.sync(prefs, link, version.as_deref(), cx);
            });
        }
        if let Some(palette) = &self.palette {
            let bots = sidebar_bots(&self.bots);
            let chats =
                listed_chats(&self.chats, self.selected.as_deref(), &self.drafts).into_owned();
            let theme_mode = self.user_prefs.theme;
            palette.update(cx, |palette, cx| {
                palette.set_data(bots, chats, theme_mode, self.selected.clone(), cx);
            });
        }
    }

    fn restore_focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus_handle, cx);
    }

    pub fn active_sidebar_avatar_count(&self) -> usize {
        self.avatars.count()
    }

    pub fn any_idle_sidebar_avatar_animating(&self) -> bool {
        self.avatars.any_idle_animating()
    }

    pub fn attending_sidebar_avatars(&self) -> Vec<String> {
        self.avatars.attending()
    }

    pub fn dialog_preview_attending(&self, cx: &App) -> Option<bool> {
        let new_bot = self
            .new_bot
            .as_ref()
            .map(|d| d.read(cx).preview_attending());
        new_bot.or_else(|| {
            self.avatar_editor
                .as_ref()
                .map(|d| d.read(cx).preview_attending())
        })
    }

    pub fn prefs(&self) -> WindowPrefs {
        self.prefs
    }

    pub fn toggle_sidebar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.prefs.sidebar_compact = !self.prefs.sidebar_compact;
        self.emit_prefs(window, cx);
        cx.notify();
    }

    pub fn set_bots(&mut self, bots: &[BotSummary], cx: &mut Context<Self>) {
        if self.bots == bots {
            return;
        }
        self.bots = bots.to_vec();
        self.sync_active_bot(cx);
        self.sync_overlays(cx);
        cx.notify();
    }

    pub fn set_clock(
        &mut self,
        now_unix: i64,
        utc_offset: i64,
        avatar_t: f32,
        cx: &mut Context<Self>,
    ) {
        let refresh = self.now_unix / 60 != now_unix / 60
            || self.utc_offset != utc_offset
            || !matches!(
                self.conversation_activity(),
                Activity::Idle | Activity::Blocked
            );
        self.now_unix = now_unix;
        self.utc_offset = utc_offset;
        self.avatar_t = avatar_t;
        self.transcript.update(cx, |transcript, cx| {
            transcript.set_clock(now_unix, utc_offset, avatar_t, cx)
        });
        if refresh {
            cx.notify();
        }
    }

    pub fn set_rows(&mut self, rows: &[Row], cx: &mut Context<Self>) {
        self.present_rows(rows.to_vec(), cx);
    }

    pub fn present_rows(&mut self, rows: Vec<Row>, cx: &mut Context<Self>) {
        self.update_rows(rows, false, cx);
    }

    fn update_rows(&mut self, mut rows: Vec<Row>, history_changed: bool, cx: &mut Context<Self>) {
        let same_chat = self.shown == self.selected && self.shown_chat == self.selected_chat;
        rows.retain(|row| {
            !matches!(
                row.body,
                hermes_core::RowBody::Tools { .. } | hermes_core::RowBody::Reasoning { .. }
            )
        });
        if same_chat && self.transcript.read(cx).rows().as_slice() == rows {
            if history_changed {
                self.refresh_find(cx);
                cx.notify();
            }
            return;
        }
        self.shown.clone_from(&self.selected);
        self.shown_chat.clone_from(&self.selected_chat);
        self.transcript.update(cx, |transcript, cx| {
            if same_chat {
                transcript.set_rows(rows, cx);
            } else {
                transcript.show(rows, cx);
            }
        });
        self.refresh_find(cx);
        cx.notify();
    }

    pub fn set_link(&mut self, link: Link, window: &mut Window, cx: &mut Context<Self>) {
        if self.link == link {
            return;
        }
        self.link = link;
        if link == Link::Online {
            self.refresh_details(window, cx);
        }
        self.sync_overlays(cx);
        cx.notify();
    }

    pub fn set_inbox(&mut self, inbox: Option<&hermes_core::Inbox>, cx: &mut Context<Self>) {
        if self.inbox.as_ref() != inbox {
            self.inbox = inbox.cloned();
            cx.notify();
        }
    }

    pub fn set_routine_error(&mut self, error: Option<&str>, cx: &mut Context<Self>) {
        if self.routine_error.as_deref() != error {
            self.routine_error = error.map(str::to_owned);
            cx.notify();
        }
    }

    pub fn set_routines(&mut self, routines: Option<&[Routine]>, cx: &mut Context<Self>) {
        if self.routines.as_deref() == routines {
            return;
        }
        self.routines = routines.map(<[Routine]>::to_vec);
        if let Some(dialog) = &self.routine_dialog {
            let job_id = dialog.read(cx).job_id().to_owned();
            if let Some(updated) = routines.and_then(|list| list.iter().find(|r| r.id == job_id)) {
                let updated = updated.clone();
                dialog.update(cx, |d, cx| d.set_routine(updated, cx));
            } else {
                self.routine_dialog = None;
            }
        }
        cx.notify();
    }

    pub fn set_creation(
        &mut self,
        creation: &Creation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if &self.creation == creation {
            return;
        }
        let created =
            matches!(self.creation, Creation::Pending { .. }) && matches!(creation, Creation::Idle);
        self.creation = creation.clone();
        if created {
            self.close_new_bot(window, cx);
            return;
        }
        if let Some(dialog) = &self.new_bot {
            dialog.update(cx, |dialog, cx| dialog.set_creation(creation, cx));
        }
    }

    pub fn new_bot(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.new_bot.is_some() {
            return;
        }
        if self.on_create.is_none() {
            return;
        }
        let pending = matches!(self.creation, Creation::Pending { .. });
        let on_create = self.on_create.clone();
        let on_close = Self::handler(cx, |this, window, cx| this.close_new_bot(window, cx));
        let on_exited = Self::handler(cx, |this, window, cx| this.finish_close_new_bot(window, cx));
        let appearance = self.appearance;
        self.new_bot = Some(cx.new(|cx| {
            NewBot::new(
                NewBotConfig {
                    pending,
                    appearance,
                    on_create,
                    on_close,
                    on_exited,
                },
                window,
                cx,
            )
        }));
        cx.notify();
    }

    pub fn set_selected(
        &mut self,
        selected: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selected == selected {
            return;
        }
        self.close_find(window, cx);
        self.save_current_draft(cx);
        self.selected = selected;
        self.selected_chat = None;
        self.chats.clear();
        self.sync_overlays(cx);
        self.clear_chat_state(cx);
        let placeholder = composer_placeholder(&self.bots, self.selected.as_deref());
        self.composer.update(cx, |composer, cx| {
            composer.set_placeholder(placeholder, window, cx);
            composer.close_popups(cx);
        });
        self.restore_current_draft(window, cx);
        self.routines = None;
        self.inbox = None;
        self.routine_runs.clear();
        self.skill_contents.clear();
        self.skills = None;
        self.expanded_skill = None;
        self.mcp_servers = None;
        self.name_editor = None;
        self.routine_dialog = None;
        self.routine_editor = None;
        self.sync_active_bot(cx);
        self.refresh_details(window, cx);
        cx.notify();
    }

    pub fn set_appearance(&mut self, appearance: Appearance, cx: &mut Context<Self>) {
        self.appearance = appearance;
        self.transcript.update(cx, |transcript, cx| {
            transcript.set_appearance(appearance, cx)
        });
        self.composer
            .update(cx, |composer, cx| composer.set_appearance(appearance, cx));
        if let Some(dialog) = &self.new_bot {
            dialog.update(cx, |dialog, cx| dialog.set_appearance(appearance, cx));
        }
        if let Some(palette) = &self.palette {
            palette.update(cx, |palette, cx| palette.set_appearance(appearance, cx));
        }
        if let Some((menu, _)) = &self.model.menu {
            menu.update(cx, |menu, cx| menu.set_appearance(appearance, cx));
        }
        if let Some(sheet) = &self.shortcuts {
            sheet.update(cx, |sheet, cx| sheet.set_appearance(appearance, cx));
        }
        if let Some(modal) = &self.settings_modal {
            modal.update(cx, |modal, cx| modal.set_appearance(appearance, cx));
        }
        if let Some(dialog) = &self.routine_dialog {
            dialog.update(cx, |dialog, cx| dialog.set_appearance(appearance, cx));
        }
        if let Some(editor) = &self.routine_editor {
            editor.set_appearance(appearance, cx);
        }
        if let Some((editor, _)) = &self.name_editor {
            editor.update(cx, |input, cx| {
                input.set_editor_style(field_editor_style(appearance));
                cx.notify();
            });
        }
        if let Some(editor) = &self.avatar_editor {
            editor.update(cx, |editor, cx| editor.set_appearance(appearance, cx));
        }
        if let Some(prompt) = &self.name_prompt {
            prompt.update(cx, |prompt, cx| prompt.set_appearance(appearance, cx));
        }
        if let Some((_, input, _)) = &self.inline_rename {
            input.update(cx, |state, cx| {
                state.set_editor_style(field_editor_style(appearance));
                cx.notify();
            });
        }
        cx.notify();
    }

    pub fn transcript(&self) -> &Entity<Transcript> {
        &self.transcript
    }

    pub fn composer(&self) -> &Entity<Composer> {
        &self.composer
    }

    pub fn set_drafts(
        &mut self,
        drafts: BTreeMap<String, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.drafts = drafts;
        self.restore_current_draft(window, cx);
        cx.notify();
    }

    pub fn set_on_drafts_change(&mut self, handler: DraftsHandler) {
        self.on_drafts = Some(handler);
    }

    pub fn set_selected_chat(
        &mut self,
        chat_id: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selected_chat == chat_id {
            return;
        }
        self.close_find(window, cx);
        self.save_current_draft(cx);
        self.selected_chat = chat_id;
        if let (Some(profile), Some(id)) = (&self.selected, &self.selected_chat)
            && self
                .visits
                .get(self.visit)
                .is_none_or(|(p, s)| p != profile || s != id)
        {
            self.visits.truncate(self.visit + 1);
            if self.visits.len() == 100 {
                self.visits.remove(0);
            }
            self.visit = self.visits.len();
            self.visits.push((profile.clone(), id.clone()));
        }
        self.clear_chat_state(cx);
        self.sync_active_bot(cx);
        self.restore_current_draft(window, cx);
        cx.notify();
    }

    fn navigate(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        let mut index = self.visit;
        while let Some(next) = index.checked_add_signed(delta)
            && let Some((profile, id)) = self.visits.get(next)
        {
            index = next;
            if !self.bots.iter().any(|bot| &bot.profile == profile)
                || (self.selected.as_ref() == Some(profile)
                    && !self.chats.iter().any(|chat| &chat.id == id))
            {
                continue;
            }
            self.visit = next;
            let (profile, id) = self.visits[next].clone();
            self.select_bot_and_chat(&profile, Some(&id), window, cx);
            return;
        }
    }

    fn clear_chat_state(&mut self, cx: &mut Context<Self>) {
        self.model.menu = None;
        self.model.models = ModelCatalog::default();
        self.file_preview = None;
        self.set_queue(Vec::new(), cx);
        *self.attachment_target.borrow_mut() = self
            .selected
            .clone()
            .zip(self.selected_chat.clone())
            .map(|owner| (owner, tokens::COMPOSER_MAX_ATTACHMENTS));
        self.set_uploads(Vec::new(), cx);
        self.conversation = Conversation::default();
        self.expanded_child = None;
        self.set_reply(None, cx);
        self.set_steps(&[], cx);
        self.set_activity_line(None, cx);
        self.set_attachments(&[], cx);
        self.set_unread_first(None, cx);
        self.composer
            .update(cx, |composer, cx| composer.close_popups(cx));
    }

    pub fn set_reply(&mut self, reply: Option<String>, cx: &mut Context<Self>) {
        self.composer
            .update(cx, |composer, cx| composer.set_reply(reply, cx));
    }

    pub fn prefill_composer(
        &mut self,
        text: impl Into<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = text.into();
        self.composer.update(cx, |composer, cx| {
            composer.prefill(text.clone(), window, cx)
        });
        self.record_draft(text, window, cx);
    }

    pub fn set_models(&mut self, models: &ModelCatalog, cx: &mut Context<Self>) {
        if &self.model.models == models {
            return;
        }
        self.model.models.clone_from(models);
        if let Some((menu, _)) = &self.model.menu {
            menu.update(cx, |menu, cx| menu.set_models(models, cx));
        }
        cx.notify();
    }

    pub fn set_model_confirm(&mut self, confirm: Option<ModelConfirm>, cx: &mut Context<Self>) {
        if confirm == self.model.confirm {
            return;
        }
        self.model.confirm.clone_from(&confirm);
        let Some(confirm) = confirm else {
            return;
        };
        let Some(on_pick) = self.model.on_pick.clone() else {
            return;
        };
        let label = self.model.label(&confirm.model);
        let choice = ModelChoice {
            label: label.clone(),
            model: confirm.model,
            provider: confirm.provider,
        };
        let profile = confirm.profile;
        self.confirm = Some(ConfirmSpec {
            title: format!("Use {label}?").into(),
            body: confirm.message.into(),
            confirm_label: "Use model",
            danger: false,
            on_confirm: Rc::new(move |window, cx| on_pick(&profile, &choice, true, window, cx)),
        });
        cx.notify();
    }

    fn set_current_model(&mut self, model: String, cx: &mut Context<Self>) {
        if let Some((menu, _)) = &self.model.menu {
            menu.update(cx, |menu, cx| menu.set_current_model(model.clone(), cx));
        }
        self.model.current = model;
        cx.notify();
    }

    fn open_model_menu(
        &mut self,
        anchor: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(handler) = self.model.on_open.clone() {
            handler(window, cx);
        }
        let on_pick = self.model.on_pick.clone();
        let profile = self.selected.clone().unwrap_or_default();
        let on_choose: ChooseModelHandler = Rc::new(move |choice, window, cx| {
            if let Some(on_pick) = &on_pick {
                on_pick(&profile, &choice, false, window, cx);
            }
        });
        let on_close = Self::handler(cx, |this, window, cx| {
            this.model.menu = None;
            this.restore_focus(window, cx);
            cx.notify();
        });
        let models = self.model.models.clone();
        let current = self.model.current.clone();
        let appearance = self.appearance;
        let menu = cx
            .new(|cx| ModelMenu::new(models, current, appearance, on_choose, on_close, window, cx));
        self.model.menu = Some((menu, anchor));
        cx.notify();
    }

    pub fn set_attachments(&mut self, attachments: &[Attachment], cx: &mut Context<Self>) {
        self.composer
            .update(cx, |composer, cx| composer.set_attachments(attachments, cx));
    }

    pub fn set_commands(&mut self, commands: &[SlashCommand], cx: &mut Context<Self>) {
        self.composer
            .update(cx, |composer, cx| composer.set_commands(commands, cx));
    }

    pub fn set_skills(&mut self, skills: Option<&[SkillItem]>, cx: &mut Context<Self>) {
        if self.skills.as_deref() == skills {
            return;
        }
        self.skills = skills.map(<[SkillItem]>::to_vec);
        cx.notify();
    }

    pub fn set_skill_content(&mut self, name: String, content: String, cx: &mut Context<Self>) {
        if self.skill_contents.get(&name).map(String::as_str) == Some(content.as_str()) {
            return;
        }
        self.skill_contents.insert(name, content);
        cx.notify();
    }

    pub fn set_mcp_servers(&mut self, servers: Option<&[McpServer]>, cx: &mut Context<Self>) {
        if self.mcp_servers.as_deref() == servers {
            return;
        }
        self.mcp_servers = servers.map(<[McpServer]>::to_vec);
        cx.notify();
    }

    pub fn routine_history_failed(&mut self, job: &str, message: String, cx: &mut Context<Self>) {
        if let Some(dialog) = &self.routine_dialog
            && dialog.read(cx).job_id() == job
        {
            dialog.update(cx, |d, cx| d.history_failed(message, cx));
        }
    }

    pub fn set_routine_runs(
        &mut self,
        job_id: String,
        mut runs: Vec<RoutineRunItem>,
        cx: &mut Context<Self>,
    ) {
        for run in &mut runs {
            if let Some(at) = run.started_at
                && let Some(stamp) =
                    hermes_blocks::separator_before(None, at, self.now_unix, self.utc_offset)
            {
                run.status = format!("{stamp} · {}", run.status);
            }
        }
        self.routine_runs.insert(job_id.clone(), runs.clone());
        if let Some(dialog) = &self.routine_dialog
            && dialog.read(cx).job_id() == job_id
        {
            dialog.update(cx, |d, cx| d.set_runs(runs, cx));
        }
        cx.notify();
    }

    pub fn set_on_open_models(&mut self, handler: ClickHandler) {
        self.model.on_open = Some(handler);
    }

    pub fn set_on_pick_model(&mut self, handler: PickModelHandler) {
        self.model.on_pick = Some(handler);
    }

    pub fn set_on_dismiss_model_confirm(&mut self, handler: ClickHandler) {
        self.model.on_dismiss_confirm = Some(handler);
    }

    pub fn set_on_pick_file(&mut self, handler: ClickHandler, cx: &mut Context<Self>) {
        self.composer.update(cx, |c, _| c.set_on_pick_file(handler));
    }

    pub fn set_on_pick_image(&mut self, handler: ClickHandler, cx: &mut Context<Self>) {
        self.composer
            .update(cx, |c, _| c.set_on_pick_image(handler));
    }

    pub fn set_on_detach(&mut self, handler: DetachHandler, cx: &mut Context<Self>) {
        self.composer.update(cx, |c, _| c.set_on_detach(handler));
    }

    pub fn set_on_paste_image(&mut self, handler: PasteImageHandler, cx: &mut Context<Self>) {
        self.composer
            .update(cx, |c, _| c.set_on_paste_image(handler));
    }

    pub fn set_on_drop_paths(&mut self, handler: PathsHandler, cx: &mut Context<Self>) {
        self.on_drop_paths = Some(handler.clone());
        self.composer
            .update(cx, |c, _| c.set_on_drop_paths(handler));
    }

    pub fn set_on_routine(&mut self, handler: RoutineActionHandler) {
        self.on_routine = Some(handler);
    }

    pub fn set_on_load_skill_content(&mut self, handler: SkillContentHandler) {
        self.on_load_skill_content = Some(handler);
    }

    pub fn attach_paths(
        &mut self,
        paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if paths.is_empty() {
            return;
        }
        if let Some(handler) = self.on_drop_paths.clone() {
            handler(paths, window, cx);
        }
    }

    fn draft_key(&self) -> Option<String> {
        Some(Self::draft_id(
            self.selected.as_ref()?,
            self.selected_chat.as_deref(),
        ))
    }

    fn draft_id(profile: &str, session_id: Option<&str>) -> String {
        match session_id {
            Some(id) => format!("{profile}\0{id}"),
            None => profile.to_owned(),
        }
    }

    pub fn finish_submission(
        &mut self,
        accepted: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(sent) = self.composer.update(cx, Composer::take_pending) else {
            return;
        };
        if !accepted {
            return;
        }
        let key = Self::draft_id(&sent.profile, sent.session_id.as_deref());
        let active = self.draft_key().as_ref() == Some(&key);
        if active {
            self.save_current_draft(cx);
        }
        let text = self
            .drafts
            .get(&key)
            .map(String::as_str)
            .unwrap_or_default();
        if text != sent.text || self.draft_replies.get(&key) != sent.reply.as_ref() {
            return;
        }
        self.draft_replies.remove(&key);
        if self.drafts.remove(&key).is_some()
            && let Some(handler) = &self.on_drafts
        {
            handler(&self.drafts, window, cx);
        }
        if active {
            self.composer.update(cx, |composer, cx| {
                composer.set_reply(None, cx);
                composer.set_text("", window, cx);
            });
        }
        cx.notify();
    }

    fn save_current_draft(&mut self, cx: &App) {
        let Some(key) = self.draft_key() else {
            return;
        };
        let composer = self.composer.read(cx);
        if let Some(reply) = composer.reply() {
            self.draft_replies.insert(key.clone(), reply.to_owned());
        } else {
            self.draft_replies.remove(&key);
        }
        let text = composer.text(cx);
        if text.is_empty() {
            self.drafts.remove(&key);
        } else {
            self.drafts.insert(key, text);
        }
    }

    fn restore_current_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = &self.selected_chat
            && let Some(key) = self.draft_key()
            && !self.drafts.contains_key(&key)
            && let Some(text) = self.drafts.remove(id)
        {
            self.drafts.insert(key, text);
        }
        let text = self
            .draft_key()
            .and_then(|key| self.drafts.get(&key).cloned())
            .unwrap_or_default();
        let reply = self
            .draft_key()
            .and_then(|key| self.draft_replies.remove(&key));
        self.composer.update(cx, |composer, cx| {
            composer.set_owner(self.selected.clone(), self.selected_chat.clone());
            composer.set_reply(reply, cx);
            composer.set_text(&text, window, cx);
        });
    }

    fn record_draft(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(key) = self.draft_key() else {
            return;
        };
        let changed = if text.is_empty() {
            self.drafts.remove(&key).is_some()
        } else {
            self.drafts.insert(key, text.clone()).as_deref() != Some(text.as_str())
        };
        if changed && let Some(handler) = self.on_drafts.clone() {
            handler(&self.drafts, window, cx);
        }
        if changed
            && self.chats.iter().any(|chat| {
                Some(&chat.id) == self.selected_chat.as_ref() && chat.title.trim().is_empty()
            })
        {
            cx.notify();
        }
    }

    fn open_routine_dialog(
        &mut self,
        job_id: &str,
        action: RoutineAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(routine) = self
            .routines
            .as_deref()
            .and_then(|list| list.iter().find(|r| r.id == job_id))
            .cloned()
        else {
            return;
        };
        action(job_id, RoutineIntent::History, window, cx);
        let cached_runs = self.routine_runs.get(job_id).cloned();
        let entity = cx.entity();
        let handlers = RoutineDialogHandlers {
            action,
            on_edit: Rc::new({
                let entity = entity.clone();
                move |id, window, cx| {
                    entity.update(cx, |this, cx| {
                        this.open_routine_editor(Some(id), window, cx)
                    });
                }
            }),
            on_close: Self::handler(cx, |this, _, cx| {
                this.routine_dialog = None;
                cx.notify();
            }),
        };
        let appearance = self.appearance;
        let zone = self
            .transcript
            .read(cx)
            .zone
            .clone()
            .unwrap_or(hermes_blocks::TimeZone::UTC);
        self.routine_dialog = Some(cx.new(|cx| {
            RoutineDialog::new(routine, cached_runs, appearance, zone, handlers, window, cx)
        }));
        cx.notify();
    }

    fn start_rename_bot(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(bot) = self.active_bot().cloned() else {
            return;
        };
        let appearance = self.appearance;
        let initial = bot.name.clone();
        let input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder("Bot name");
            state.set_editor_style(field_editor_style(appearance));
            state.set_value(initial, window, cx);
            state.set_accessibility(
                InputAccessibility::new(Some(Role::TextInput))
                    .with_label(Some("Bot name".into()))
                    .with_value_exposed(true),
            );
            state
        });
        let handle = input.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        let sub =
            cx.subscribe_in(
                &input,
                window,
                |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { .. } => this.commit_rename_bot(window, cx),
                    InputEvent::Blur => this.cancel_rename_bot(cx),
                    _ => {}
                },
            );
        self.name_editor = Some((input, sub));
        cx.notify();
    }

    fn commit_rename_bot(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((input, _)) = self.name_editor.take() else {
            return;
        };
        let new_name = input.read(cx).value().trim().to_owned();
        if let Some(bot) = self.active_bot().cloned()
            && !new_name.is_empty()
            && new_name != bot.name
            && let Some(handler) = self.sidebar_actions.on_rename_bot.clone()
        {
            handler(&bot.profile, &new_name, window, cx);
        }
        cx.notify();
    }

    fn cancel_rename_bot(&mut self, cx: &mut Context<Self>) {
        if self.name_editor.take().is_some() {
            cx.notify();
        }
    }

    fn toggle_skill(
        &mut self,
        profile: &str,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.shows_profile(profile) {
            return;
        }
        if self.expanded_skill.as_deref() == Some(name) {
            self.expanded_skill = None;
            cx.notify();
            return;
        }
        self.expanded_skill = Some(name.to_owned());
        if !self.skill_contents.contains_key(name)
            && let Some(handler) = self.on_load_skill_content.clone()
        {
            handler(profile, name, window, cx);
        }
        cx.notify();
    }

    fn details_callbacks(
        &self,
        profile: &str,
        close_details: ClickHandler,
        start_details_resize: crate::sidebar::DragStartHandler,
        reset_details: ClickHandler,
        cx: &mut Context<Self>,
    ) -> DetailsCallbacks {
        let entity = cx.entity();
        let on_routine: RoutineAction = Rc::new({
            let handler = self.on_routine.clone();
            let profile = profile.to_owned();
            move |id, intent, window, cx| {
                if let Some(send) = &handler {
                    send(&profile, id, intent, window, cx);
                }
            }
        });
        DetailsCallbacks {
            on_refresh_session: Self::handler(cx, |this, _, cx| {
                this.refresh_session();
                cx.notify();
            }),
            on_refresh_inbox: self.on_inspect.clone().map(|inspect| {
                let profile = profile.to_owned();
                Rc::new(move |window: &mut Window, cx: &mut App| inspect(&profile, window, cx))
                    as ClickHandler
            }),
            on_mark_result: self.sidebar_actions.on_mark_chat_unread.clone(),
            on_open_result: Rc::new({
                let entity = entity.clone();
                move |profile, sid, window, cx| {
                    entity.update(cx, |this, cx| {
                        this.close_inspector(cx);
                        this.select_bot_and_chat(profile, Some(sid), window, cx);
                    });
                }
            }),
            on_close: close_details,
            on_manage: Rc::new({
                let entity = entity.clone();
                move |anchor, window, cx| {
                    entity.update(cx, |this, cx| this.open_bot_menu(anchor, window, cx));
                }
            }),
            on_resize_start: start_details_resize,
            on_resize_reset: reset_details,
            on_select_tab: Rc::new({
                let entity = entity.clone();
                move |tab, _, cx| {
                    entity.update(cx, |this, cx| {
                        this.details_tab = tab;
                        this.reveal_skills = false;
                        this.refresh_session();
                        cx.notify();
                    });
                }
            }),
            on_edit_avatar: Rc::new({
                let entity = entity.clone();
                move |profile, window, cx| {
                    entity.update(cx, |this, cx| this.open_avatar_editor(profile, window, cx));
                }
            }),
            on_start_rename: Self::handler(cx, |this, window, cx| {
                this.start_rename_bot(window, cx);
            }),
            on_open_routine: Rc::new({
                let entity = entity.clone();
                let profile = profile.to_owned();
                let action = on_routine.clone();
                move |job_id, window, cx| {
                    entity.update(cx, |this, cx| {
                        if this.shows_profile(&profile) {
                            this.open_routine_dialog(job_id, action.clone(), window, cx);
                        }
                    });
                }
            }),
            on_routine,
            on_new_routine: Self::handler(cx, |this, window, cx| {
                this.open_routine_editor(None, window, cx);
            }),
            on_toggle_child: Rc::new({
                let entity = entity.clone();
                move |id, _, cx| {
                    entity.update(cx, |this, cx| {
                        this.expanded_child =
                            (this.expanded_child.as_deref() != Some(id)).then(|| id.to_owned());
                        if this.expanded_child.is_some() {
                            this.request_inspection(Some(id.to_owned()));
                        }
                        cx.notify();
                    });
                }
            }),
            on_toggle_skill: Rc::new({
                let entity = entity.clone();
                let profile = profile.to_owned();
                move |name, window, cx| {
                    entity.update(cx, |this, cx| this.toggle_skill(&profile, name, window, cx));
                }
            }),
            on_toggle_other_skills: Self::handler(cx, |this, _, cx| {
                this.other_skills_open = !this.other_skills_open;
                cx.notify();
            }),
            on_open_file: self
                .on_open_file
                .clone()
                .unwrap_or_else(|| Rc::new(|_, _, _| {})),
            on_open_model: Rc::new({
                let entity = cx.entity();
                move |anchor, window, cx| {
                    entity.update(cx, |this, cx| this.open_model_menu(anchor, window, cx));
                }
            }),
        }
    }

    fn active_bot(&self) -> Option<&BotSummary> {
        let profile = self.selected.as_deref()?;
        self.bots.iter().find(|bot| bot.profile == profile)
    }

    fn conversation_activity(&self) -> Activity {
        match &self.selected_chat {
            Some(id) => self
                .chats
                .iter()
                .find(|chat| &chat.id == id)
                .map_or(Activity::Idle, |chat| chat.activity.clone()),
            None if self.chats.is_empty() => active_activity(&self.bots, self.selected.as_deref()),
            None => self
                .chats
                .iter()
                .find(|chat| chat.is_bot_chat)
                .map_or(Activity::Idle, |chat| chat.activity.clone()),
        }
    }

    fn sync_active_bot(&mut self, cx: &mut Context<Self>) {
        let activity = self.conversation_activity();
        let identity = active_bot_identity(&self.bots, self.selected.as_deref());
        let color = match self.user_prefs.accent {
            AccentMode::Bot => active_bot_color(&self.bots, self.selected.as_deref()),
            AccentMode::Fixed => Color::Black,
        };
        let model = active_bot_model(&self.bots, self.selected.as_deref());
        let running = activity != Activity::Idle;
        self.composer.update(cx, |composer, cx| {
            composer.set_running(running, cx);
            composer.set_bot_color(color, cx);
        });
        self.set_current_model(model, cx);
        self.transcript.update(cx, |transcript, cx| {
            transcript.set_bot_identity(identity, cx);
            transcript.set_activity(&activity, cx);
            transcript.set_bot_color(color, cx);
        });
    }

    fn emit_prefs(&self, window: &mut Window, cx: &mut App) {
        if let Some(handler) = self.on_prefs.clone() {
            handler(self.prefs, window, cx);
        }
    }

    fn select(&mut self, profile: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.close_preview();
        self.set_selected(Some(profile.to_owned()), window, cx);
        if let Some(handler) = self.on_select.clone() {
            handler(profile, window, cx);
        }
        cx.notify();
    }

    fn toggle_inspector(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.inspector_open = !self.inspector_open;
        self.reveal_skills &= self.inspector_open;
        self.refresh_details(window, cx);
        cx.notify();
    }

    fn close_inspector(&mut self, cx: &mut Context<Self>) {
        if !self.inspector_open {
            return;
        }
        self.inspector_open = false;
        self.reveal_skills = false;
        cx.notify();
    }

    fn reset_details_width(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.prefs.details_width = tokens::DETAILS_DEFAULT_WIDTH;
        self.emit_prefs(window, cx);
        cx.notify();
    }

    fn handle_drag_move(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(kind) = self.drag else {
            return;
        };
        let window_width = tokens::unzoom(window.viewport_size().width);
        let x = tokens::unzoom(position.x);
        match kind {
            ResizeDrag::Sidebar => self.drag_sidebar(x, window_width),
            ResizeDrag::Details => self.drag_details(x, window_width),
        }
        cx.notify();
    }

    fn drag_sidebar(&mut self, x: f32, window_width: f32) {
        let can_expand = window_width >= tokens::SIDEBAR_MIN_WIDTH + tokens::CHAT_MIN_WIDTH;
        if self.prefs.sidebar_compact {
            if x >= tokens::SIDEBAR_SNAP_EXPAND && can_expand {
                self.prefs.sidebar_compact = false;
                self.prefs.sidebar_width =
                    x.clamp(tokens::SIDEBAR_MIN_WIDTH, tokens::SIDEBAR_MAX_WIDTH);
            }
        } else if x < tokens::SIDEBAR_SNAP_COLLAPSE {
            self.prefs.sidebar_compact = true;
        } else {
            self.prefs.sidebar_width =
                x.clamp(tokens::SIDEBAR_MIN_WIDTH, tokens::SIDEBAR_MAX_WIDTH);
        }
    }

    fn drag_details(&mut self, x: f32, window_width: f32) {
        let effective_sidebar_w = self.effective_sidebar_width(window_width);
        let docked = can_dock_details(window_width, effective_sidebar_w);
        let desired = if docked {
            window_width - x
        } else {
            window_width - tokens::DETAILS_OVERLAY_INSET - x
        };
        if desired < tokens::DETAILS_DRAG_CLOSE_WIDTH {
            self.inspector_open = false;
            self.drag = None;
        } else {
            let max_w = max_details_width(window_width, effective_sidebar_w, docked);
            self.prefs.details_width = desired.clamp(tokens::DETAILS_MIN_WIDTH, max_w);
        }
    }

    fn finish_drag(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.drag.take().is_some() {
            self.emit_prefs(window, cx);
            cx.notify();
        }
    }

    fn effective_sidebar_width(&self, window_width: f32) -> f32 {
        let available = window_width - tokens::CHAT_MIN_WIDTH;
        let auto_rail = available < tokens::SIDEBAR_MIN_WIDTH;
        if self.prefs.sidebar_compact || auto_rail {
            tokens::SIDEBAR_RAIL_WIDTH
        } else {
            self.prefs.sidebar_width.min(available)
        }
    }

    fn refresh_details(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.refresh_session();
        if self.inspector_open
            && let Some(profile) = self.selected.clone()
            && let Some(inspect) = self.on_inspect.clone()
        {
            window.defer(cx, move |window, cx| inspect(&profile, window, cx));
        }
    }

    fn close_new_bot(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = &self.new_bot else {
            return;
        };
        if cx.reduce_motion() {
            self.finish_close_new_bot(window, cx);
            return;
        }
        dialog.update(cx, |dialog, cx| dialog.begin_close(cx));
        cx.notify();
    }

    fn finish_close_new_bot(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.new_bot.take().is_none() {
            return;
        }
        self.composer
            .update(cx, |composer, cx| composer.focus(window, cx));
        cx.notify();
    }

    fn handler(
        cx: &mut Context<Self>,
        act: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> ClickHandler {
        let entity = cx.entity();
        Rc::new(move |window, cx| entity.update(cx, |this, cx| act(this, window, cx)))
    }

    fn chat_pane(
        &mut self,
        window_width: f32,
        animated_sidebar_w: f32,
        effective_sidebar_w: f32,
        palette: Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let active_bot = self.active_bot().cloned().map(|mut bot| {
            bot.activity = self.conversation_activity();
            bot
        });
        let details_policy = if self.drag == Some(ResizeDrag::Details) {
            Transition::new(Duration::ZERO)
        } else {
            Transition::new(tokens::DURATION_DETAILS).easing(tokens::EASE_SLIDE)
        };
        let target_details = if self.inspector_open && active_bot.is_some() {
            1.0
        } else {
            0.0
        };
        let details_progress = self
            .details_motion
            .sample(target_details, details_policy, window, cx)
            .value
            .clamp(0.0, 1.0);
        let details_visible =
            active_bot.is_some() && (self.inspector_open || details_progress > 0.001);
        let details_docked = can_dock_details(window_width, effective_sidebar_w);
        let max_w = max_details_width(window_width, effective_sidebar_w, details_docked);
        let details_w = self
            .prefs
            .details_width
            .clamp(tokens::DETAILS_MIN_WIDTH, max_w);
        let docked_take = if details_visible && details_docked {
            details_w * details_progress
        } else {
            0.0
        };
        let chat_col_w = (window_width - animated_sidebar_w - docked_take).max(0.0);
        self.composer
            .update(cx, |composer, cx| composer.set_pane_width(chat_col_w, cx));
        let composer_inset =
            self.composer.read(cx).height() + tokens::COMPOSER_BOTTOM_INSET + self.queue.height();
        self.transcript.update(cx, |transcript, cx| {
            transcript.set_pane_width(chat_col_w);
            transcript.set_bottom_inset(composer_inset, cx);
        });

        let history_pending = self
            .chats
            .iter()
            .any(|chat| self.selected_chat.as_ref() == Some(&chat.id) && !chat.preview.is_empty());
        let body = match active_bot.as_ref() {
            Some(bot) if self.transcript.read(cx).is_empty() && !history_pending => {
                chat_empty(bot, self.avatar_t, self.appearance, palette).into_any_element()
            }
            Some(_) => self.transcript.clone().into_any_element(),
            None => no_bot(self.link, &self.server, palette).into_any_element(),
        };
        let toggle = Self::handler(cx, |this, window, cx| this.toggle_inspector(window, cx));
        let close_details = Self::handler(cx, |this, _, cx| this.close_inspector(cx));
        let reset_details =
            Self::handler(cx, |this, window, cx| this.reset_details_width(window, cx));
        let entity = cx.entity();
        let start_details_resize =
            Rc::new(move |_: Point<Pixels>, _: &mut Window, cx: &mut App| {
                entity.update(cx, |this, cx| {
                    this.drag = Some(ResizeDrag::Details);
                    cx.notify();
                });
            });

        let header = chat_header(
            ChatHeader {
                bot: active_bot.as_ref(),
                avatar_t: self.avatar_t,
                appearance: self.appearance,
                palette,
                on_toggle_inspector: toggle,
            },
            window,
            cx,
        );
        let details_panel = active_bot.as_ref().filter(|_| details_visible).map(|bot| {
            let rows = self.transcript.read(cx).rows().clone();
            let callbacks = self.details_callbacks(
                &bot.profile,
                close_details,
                start_details_resize,
                reset_details,
                cx,
            );
            inspector(
                DetailsPanel {
                    bot,
                    routines: self.routines.as_deref(),
                    routine_error: self.routine_error.as_deref(),
                    inbox: self.inbox.as_ref(),
                    clock: (self.now_unix, self.utc_offset),
                    skills: self.skills.as_deref(),
                    reveal_skills: self.skills.is_some() && std::mem::take(&mut self.reveal_skills),
                    expanded_skill: self.expanded_skill.as_deref(),
                    skill_contents: &self.skill_contents,
                    other_skills_open: self.other_skills_open,
                    mcp_servers: self.mcp_servers.as_deref(),
                    steps: &self.steps,
                    conversation: &self.conversation,
                    expanded_child: self.expanded_child.as_deref(),
                    rows: &rows,
                    model: self.model.label(&self.model.current),
                    tab: self.details_tab,
                    name_editor: self.name_editor.as_ref().map(|(e, _)| e),
                    avatar_t: self.avatar_t,
                    width: details_w,
                    docked: details_docked,
                    progress: details_progress,
                    appearance: self.appearance,
                    palette,
                    callbacks,
                },
                window,
                cx,
            )
        });

        let chat_column = div()
            .id("chat-column")
            .test_support()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .when_some(
                link_banner(self.link, palette, self.on_reconnect.clone()),
                |d, banner| d.child(banner),
            )
            .children(self.render_find(palette, window, cx))
            .child(body)
            .child(
                div()
                    .id("transcript-top-fade")
                    .test_support()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(px(tokens::TRANSCRIPT_TOP_FADE))
                    .child(crate::surface::vertical_fade(
                        palette.bg_pane,
                        crate::surface::Fade::Top,
                    )),
            )
            .when(active_bot.is_some(), |d| {
                d.child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .right_0()
                        .h(px(composer_inset))
                        .bg(rgb(palette.bg_pane))
                        .child(
                            div()
                                .absolute()
                                .left_0()
                                .right_0()
                                .top(px(-tokens::TRANSCRIPT_END_GAP))
                                .h(px(tokens::TRANSCRIPT_END_GAP))
                                .child(crate::surface::vertical_fade(
                                    palette.bg_pane,
                                    crate::surface::Fade::Bottom,
                                )),
                        ),
                )
                .child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .right_0()
                        .when_some(self.queue_bar(palette, window, cx), |d, bar| d.child(bar))
                        .child(self.composer.clone()),
                )
            })
            .child(header);

        div()
            .id("chat-pane")
            .test_support()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_row()
            .bg(rgb(palette.bg_pane))
            .child(chat_column)
            .children(details_panel)
            .into_any_element()
    }

    fn close_preview(&mut self) {
        self.rail_timer = None;
        self.rail_target = None;
        self.rail_preview = None;
    }

    pub fn sync_preview(
        &mut self,
        chats: impl FnOnce(&str) -> Vec<ChatSummary>,
        cx: &mut Context<Self>,
    ) {
        if let Some(preview) = &mut self.rail_preview
            && self.selected.as_ref() != Some(&preview.profile)
        {
            let rows = chats(&preview.profile);
            if preview.chats != rows {
                preview.chats = rows;
                cx.notify();
            }
        }
    }

    fn hover_rail(&mut self, profile: &str, part: RailPart, inside: bool, cx: &mut Context<Self>) {
        let target = (profile.to_owned(), part);
        if self.context_menu.is_some() || (!inside && self.rail_target.as_ref() != Some(&target)) {
            return;
        }
        self.rail_timer = None;
        self.rail_target = inside.then_some(target);
        if self.rail_preview.as_ref().map(|p| &p.profile)
            == self.rail_target.as_ref().map(|(p, _)| p)
        {
            return;
        }
        self.rail_timer = Some(cx.spawn(async move |weak, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(120))
                .await;
            weak.update(cx, |this, cx| {
                this.rail_timer = None;
                this.rail_preview = this.rail_target.clone().map(|(profile, _)| {
                    if this.selected.as_ref() != Some(&profile)
                        && let Some(request) = &this.sidebar_actions.on_preview_chats
                    {
                        request(&profile);
                    }
                    RailPreview {
                        profile,
                        chats: Vec::new(),
                    }
                });
                cx.notify();
            })
            .ok();
        }));
    }

    fn toggle_section(&mut self, name: &str, cx: &mut Context<Self>) {
        if !self.collapsed_sections.remove(name) {
            self.collapsed_sections.insert(name.to_owned());
        }
        cx.notify();
    }

    fn toggle_hidden(&mut self, cx: &mut Context<Self>) {
        self.hidden_expanded = !self.hidden_expanded;
        cx.notify();
    }

    fn existing_sections(&self) -> Vec<String> {
        let mut out = Vec::new();
        for section in self.bots.iter().filter_map(|b| b.section.as_deref()) {
            if !out.iter().any(|s| s == section) {
                out.push(section.to_owned());
            }
        }
        out
    }

    fn begin_inline_rename(
        &mut self,
        target: InlineRenameTarget,
        initial: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let appearance = self.appearance;
        let initial_val = initial.to_owned();
        let input = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_editor_style(field_editor_style(appearance));
            state.set_value(initial_val, window, cx);
            state.select_all(window, cx);
            state
        });
        let focus = input.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        let sub = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.commit_inline_rename(window, cx);
            }
        });
        self.inline_rename = Some((target, input, sub));
        cx.notify();
    }

    fn commit_inline_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((target, input, _)) = self.inline_rename.take() else {
            return;
        };
        window.focus(&self.focus_handle, cx);
        let value = input.read(cx).value().trim().to_owned();
        if value.is_empty() {
            cx.notify();
            return;
        }
        match target {
            InlineRenameTarget::Chat {
                profile,
                session_id,
            } => {
                if let Some(handler) = self.sidebar_actions.on_rename_chat.clone() {
                    handler(&profile, &session_id, &value, window, cx);
                }
            }
            InlineRenameTarget::Bot { profile } => {
                if let Some(handler) = self.sidebar_actions.on_rename_bot.clone() {
                    handler(&profile, &value, window, cx);
                }
            }
            InlineRenameTarget::Section { name: old_name } => {
                self.rename_section(&old_name, &value, window, cx);
            }
        }
        cx.notify();
    }

    fn rename_section(
        &mut self,
        old_name: &str,
        new_name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(handler) = self.sidebar_actions.on_move_bot_section.clone() else {
            return;
        };
        let slug = section_slug(new_name);
        let profiles: Vec<String> = self
            .bots
            .iter()
            .filter(|b| b.section.as_deref() == Some(old_name))
            .map(|b| b.profile.clone())
            .collect();
        for profile in profiles {
            handler(&profile, Some(&slug), Some(new_name), window, cx);
        }
        if self.collapsed_sections.remove(old_name) {
            self.collapsed_sections.insert(new_name.to_owned());
        }
    }

    fn delete_section(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(handler) = self.sidebar_actions.on_move_bot_section.clone() else {
            return;
        };
        let profiles: Vec<String> = self
            .bots
            .iter()
            .filter(|b| b.section.as_deref() == Some(name))
            .map(|b| b.profile.clone())
            .collect();
        for profile in profiles {
            handler(&profile, None, None, window, cx);
        }
        self.collapsed_sections.remove(name);
    }

    fn open_name_prompt(
        &mut self,
        title: &'static str,
        placeholder: &'static str,
        initial: &str,
        on_submit: NameSubmitHandler,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let appearance = self.appearance;
        let on_close = Self::handler(cx, |this, _, cx| {
            this.name_prompt = None;
            cx.notify();
        });
        self.name_prompt = Some(cx.new(|cx| {
            NamePrompt::new(
                NamePromptConfig {
                    title,
                    placeholder,
                    initial,
                    appearance,
                    on_submit,
                    on_close,
                },
                window,
                cx,
            )
        }));
        cx.notify();
    }

    fn focus_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.menu_focus = window.focused(cx);
        self.restore_focus(window, cx);
    }

    fn close_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.context_menu = None;
        if let Some(focus) = self.menu_focus.take() {
            window.focus(&focus, cx);
        }
        cx.notify();
    }

    fn menu_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = &mut self.context_menu else {
            return;
        };
        let key = event.keystroke.key.as_str();
        if !matches!(key, "up" | "down" | "left" | "right" | "enter") {
            return;
        }
        let action = menu.key(key);
        cx.stop_propagation();
        cx.notify();
        if let Some(action) = action {
            self.close_menu(window, cx);
            window.defer(cx, move |window, cx| action(window, cx));
        }
    }

    fn open_bot_menu(
        &mut self,
        anchor: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(bot) = self.active_bot().cloned() {
            self.open_bot_context(bot, MenuAnchor::BelowLeft(anchor), false, window, cx);
        }
    }

    fn open_bot_context(
        &mut self,
        bot: BotSummary,
        anchor: MenuAnchor,
        rail: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_menu(window, cx);
        let sections = self.existing_sections();
        let entity = cx.entity();
        let target = bot.clone();
        let on_action: BotActionHandler = Rc::new(move |action, window, cx| {
            Self::run_bot_action(&entity, &target, rail, action, window, cx);
        });
        self.context_menu = Some(build_bot_menu(&bot, &sections, anchor, on_action));
        cx.notify();
    }

    fn run_bot_action(
        entity: &Entity<Self>,
        bot: &BotSummary,
        rail: bool,
        action: BotAction,
        window: &mut Window,
        cx: &mut App,
    ) {
        let this = entity.read(cx);
        let actions = this.sidebar_actions.clone();
        let next_pin_order = this.bots.iter().filter(|b| b.pinned).count() as u64;
        let profile = bot.profile.as_str();
        match action {
            BotAction::NewChat | BotAction::Unpin | BotAction::Hide | BotAction::Show => {
                let handler = match action {
                    BotAction::NewChat => actions.on_create_chat,
                    BotAction::Unpin => actions.on_unpin_bot,
                    BotAction::Hide => actions.on_hide_bot,
                    _ => actions.on_show_bot,
                };
                if let Some(h) = handler {
                    h(profile, window, cx);
                }
            }
            BotAction::Pin => {
                if let Some(h) = actions.on_pin_bot {
                    h(profile, Some(next_pin_order), window, cx);
                }
            }
            BotAction::ToggleUnread => {
                if let Some(h) = actions.on_mark_bot_unread {
                    h(profile, bot.attention != Attention::Unread, window, cx);
                }
            }
            BotAction::MoveToSection(section) => {
                if let Some(h) = actions.on_move_bot_section {
                    let slug = section.as_deref().map(section_slug);
                    h(profile, slug.as_deref(), section.as_deref(), window, cx);
                }
            }
            BotAction::NewSection => {
                entity.update(cx, |this, cx| this.prompt_new_section(profile, window, cx))
            }
            BotAction::Rename => {
                entity.update(cx, |this, cx| this.rename_bot(bot, rail, window, cx))
            }
            BotAction::CopyConversationId => {
                if let Some(id) = &bot.bot_chat_id {
                    cx.write_to_clipboard(ClipboardItem::new_string(id.clone()));
                }
            }
            BotAction::Delete => entity.update(cx, |this, cx| this.confirm_delete_bot(bot, cx)),
        }
    }

    fn prompt_new_section(&mut self, profile: &str, window: &mut Window, cx: &mut Context<Self>) {
        let actions = self.sidebar_actions.clone();
        let profile = profile.to_owned();
        self.open_name_prompt(
            "New section",
            "Section name",
            "",
            Rc::new(move |name, window, cx| {
                if let Some(h) = actions.on_move_bot_section.clone() {
                    let slug = section_slug(&name);
                    h(&profile, Some(&slug), Some(&name), window, cx);
                }
            }),
            window,
            cx,
        );
    }

    fn rename_bot(
        &mut self,
        bot: &BotSummary,
        rail: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !(bot.pinned || rail || bot.hidden) {
            let target = InlineRenameTarget::Bot {
                profile: bot.profile.clone(),
            };
            self.begin_inline_rename(target, &bot.name, window, cx);
            return;
        }
        let actions = self.sidebar_actions.clone();
        let profile = bot.profile.clone();
        self.open_name_prompt(
            "Rename Bot",
            "Bot name",
            &bot.name,
            Rc::new(move |name, window, cx| {
                if let Some(h) = actions.on_rename_bot.clone() {
                    h(&profile, &name, window, cx);
                }
            }),
            window,
            cx,
        );
    }

    fn confirm_delete_bot(&mut self, bot: &BotSummary, cx: &mut Context<Self>) {
        let actions = self.sidebar_actions.clone();
        let profile = bot.profile.clone();
        self.confirm = Some(ConfirmSpec {
            title: format!("Delete {}?", bot.name).into(),
            body: "This removes the Bot and its chats from Hermes.".into(),
            confirm_label: "Delete",
            danger: true,
            on_confirm: Rc::new(move |window, cx| {
                if let Some(h) = actions.on_delete_bot.clone() {
                    h(&profile, window, cx);
                }
            }),
        });
        cx.notify();
    }

    fn chat_copy_actions(
        &self,
        profile: &str,
        chat: &ChatSummary,
    ) -> Option<(ClickHandler, ClickHandler)> {
        let handler = self.on_chat_copy.as_ref()?;
        if self.link != Link::Online
            || self.selected.as_deref() != Some(profile)
            || self.selected_chat.as_ref() != Some(&chat.id)
            || chat.activity != Activity::Idle
            || !chat.is_chat()
        {
            return None;
        }
        let bind = |action| -> ClickHandler {
            let handler = handler.clone();
            let profile = profile.to_owned();
            let id = chat.id.clone();
            Rc::new(move |window, cx| handler(&profile, &id, action, window, cx))
        };
        Some((
            bind(hermes_core::ChatCopy::Branch),
            bind(hermes_core::ChatCopy::Export),
        ))
    }

    fn open_chat_context(
        &mut self,
        profile: String,
        chat: ChatSummary,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_menu(window, cx);
        let session_id = chat.id.clone();
        let current_title = chat.title.clone();
        let pinned = chat.pinned;
        let unread = chat.unread;
        let actions = self.sidebar_actions.clone();
        let entity = cx.entity();

        let on_rename: ClickHandler = Rc::new({
            let entity = entity.clone();
            let profile = profile.clone();
            let session_id = session_id.clone();
            let current_title = current_title.clone();
            move |window, cx| {
                entity.update(cx, |this, cx| {
                    this.close_preview();
                    this.begin_inline_rename(
                        InlineRenameTarget::Chat {
                            profile: profile.clone(),
                            session_id: session_id.clone(),
                        },
                        &current_title,
                        window,
                        cx,
                    );
                });
            }
        });
        let on_pin_toggle: ClickHandler = Rc::new({
            let actions = actions.clone();
            let profile = profile.clone();
            let session_id = session_id.clone();
            move |window, cx| {
                if let Some(h) = actions.on_pin_chat.clone() {
                    h(&profile, &session_id, !pinned, window, cx);
                }
            }
        });
        let on_unread_toggle: ClickHandler = Rc::new({
            let actions = actions.clone();
            let profile = profile.clone();
            let session_id = session_id.clone();
            move |window, cx| {
                if let Some(h) = actions.on_mark_chat_unread.clone() {
                    h(&profile, &session_id, !unread, window, cx);
                }
            }
        });
        let on_delete: ClickHandler = Rc::new({
            let entity = entity.clone();
            let profile = profile.clone();
            let session_id = session_id.clone();
            let label = if current_title.is_empty() {
                "this chat".to_owned()
            } else {
                current_title
            };
            move |_, cx| {
                let actions_confirm = actions.clone();
                let profile_confirm = profile.clone();
                let sid_confirm = session_id.clone();
                entity.update(cx, |this, cx| {
                    this.confirm = Some(ConfirmSpec {
                        title: format!("Delete {label}?").into(),
                        body: "This chat will be permanently removed.".into(),
                        confirm_label: "Delete",
                        danger: true,
                        on_confirm: Rc::new(move |window, cx| {
                            if let Some(h) = actions_confirm.on_delete_chat.clone() {
                                h(&profile_confirm, &sid_confirm, window, cx);
                            }
                        }),
                    });
                    cx.notify();
                });
            }
        });

        self.context_menu = Some(build_chat_menu(
            &chat,
            position,
            ChatMenuCallbacks {
                copy: self.chat_copy_actions(&profile, &chat),
                on_rename,
                on_pin_toggle,
                on_unread_toggle,
                on_delete,
            },
        ));
        cx.notify();
    }

    fn open_section_context(
        &mut self,
        name: String,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_menu(window, cx);
        let entity = cx.entity();
        let on_rename: ClickHandler = Rc::new({
            let entity = entity.clone();
            let name = name.clone();
            move |window, cx| {
                entity.update(cx, |this, cx| {
                    this.begin_inline_rename(
                        InlineRenameTarget::Section { name: name.clone() },
                        &name,
                        window,
                        cx,
                    );
                });
            }
        });
        let on_delete: ClickHandler = Rc::new(move |window, cx| {
            entity.update(cx, |this, cx| this.delete_section(&name, window, cx));
        });
        self.context_menu = Some(build_section_menu(position, on_rename, on_delete));
        cx.notify();
    }

    fn open_server_menu(
        &mut self,
        anchor: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_menu(window, cx);
        self.context_menu = Some(build_server_menu(
            anchor,
            ServerMenuCallbacks {
                on_settings: Self::handler(cx, |this, window, cx| {
                    this.open_settings_modal(SettingsTab::General, window, cx)
                }),
                on_reconnect: self.on_reconnect.clone(),
                on_sign_out: self.on_sign_out.clone(),
            },
        ));
        cx.notify();
    }

    fn handle_bot_drop(
        &mut self,
        drag: DraggedBot,
        target: DropTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.drop_hover = None;
        if target == DropTarget::Hide {
            if let Some(hide) = self.sidebar_actions.on_hide_bot.clone() {
                hide(&drag.profile, window, cx);
            }
            cx.notify();
            return;
        }
        let (pinned, _) = roster_order(self.bots.iter().filter(|b| !b.hidden));
        let order: Vec<String> = pinned.into_iter().map(|b| b.profile.clone()).collect();
        let section = self
            .bots
            .iter()
            .find(|b| b.profile == drag.profile)
            .and_then(|b| b.section.clone());
        let pin_index = match target {
            DropTarget::PinAt(index) => Some(index),
            DropTarget::PinEmpty => Some(0),
            DropTarget::Section(_) | DropTarget::Uncategorized | DropTarget::Hide => None,
        };
        let to_section = match &target {
            DropTarget::Section(name) => Some(name.as_str()),
            _ => None,
        };
        let unchanged = match pin_index {
            Some(index) => order.get(index) == Some(&drag.profile),
            None => !drag.was_pinned && section.as_deref() == to_section,
        };
        if unchanged {
            self.select(&drag.profile, window, cx);
            return;
        }
        let actions = self.sidebar_actions.clone();
        cx.notify();
        if let Some(index) = pin_index {
            if !drag.was_pinned {
                self.avatars
                    .settle_at(&drag.profile, window.mouse_position());
            }
            let mut order = order;
            order.retain(|p| p != &drag.profile);
            order.insert(index.min(order.len()), drag.profile);
            let Some(pin) = actions.on_pin_bot else {
                return;
            };
            for (pos, profile) in order.iter().enumerate() {
                pin(profile, Some(pos as u64), window, cx);
            }
            return;
        }
        if drag.was_pinned
            && let Some(unpin) = actions.on_unpin_bot
        {
            unpin(&drag.profile, window, cx);
        }
        if let Some(move_to) = actions.on_move_bot_section {
            let slug = to_section.map(section_slug);
            move_to(&drag.profile, slug.as_deref(), to_section, window, cx);
        }
    }
}

impl Render for BotWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = tokens::palette(self.appearance);
        let window_width = tokens::unzoom(window.viewport_size().width);
        let effective_sidebar_w = self.effective_sidebar_width(window_width);
        let sidebar_policy = if self.drag == Some(ResizeDrag::Sidebar) {
            Transition::new(Duration::ZERO)
        } else {
            Transition::new(tokens::DURATION_SIDEBAR).easing(tokens::EASE_DECEL)
        };
        let animated_sidebar_w = self
            .sidebar_motion
            .sample(effective_sidebar_w, sidebar_policy, window, cx)
            .value;
        let rail = animated_sidebar_w <= RAIL_TRANSITION_THRESHOLD;
        if !rail || self.context_menu.is_some() {
            self.close_preview();
        }
        if !cx.has_active_drag() && self.drop_hover.is_some() {
            self.drop_hover = None;
        }

        let entity = cx.entity();
        let on_select: SelectBotHandler = Rc::new({
            let entity = entity.clone();
            move |profile, window, cx| {
                entity.update(cx, |this, cx| this.select(profile, window, cx));
            }
        });
        let on_rail_hover: RailHover = Rc::new({
            let entity = entity.clone();
            move |profile, part, inside, _, cx| {
                entity.update(cx, |this, cx| this.hover_rail(profile, part, inside, cx));
            }
        });
        let on_select_chat = Rc::new({
            let entity = entity.clone();
            move |profile: &str, sid: &str, window: &mut Window, cx: &mut App| {
                entity.update(cx, |this, cx| {
                    this.select_bot_and_chat(profile, Some(sid), window, cx)
                });
            }
        });
        let on_create_chat = self
            .sidebar_actions
            .on_create_chat
            .clone()
            .unwrap_or_else(|| Rc::new(|_, _, _| {}));
        let on_bot_context = Rc::new({
            let entity = entity.clone();
            move |bot: BotSummary, pos: Point<Pixels>, window: &mut Window, cx: &mut App| {
                entity.update(cx, |this, cx| {
                    this.open_bot_context(bot, MenuAnchor::Pointer(pos), rail, window, cx)
                });
            }
        });
        let on_chat_context = Rc::new({
            let entity = entity.clone();
            move |profile: String,
                  chat: ChatSummary,
                  pos: Point<Pixels>,
                  window: &mut Window,
                  cx: &mut App| {
                entity.update(cx, |this, cx| {
                    this.open_chat_context(profile, chat, pos, window, cx)
                });
            }
        });
        let on_section_context = Rc::new({
            let entity = entity.clone();
            move |name: String, pos: Point<Pixels>, window: &mut Window, cx: &mut App| {
                entity.update(cx, |this, cx| {
                    this.open_section_context(name, pos, window, cx)
                });
            }
        });
        let on_toggle_section = Rc::new({
            let entity = entity.clone();
            move |name: &str, _: &mut Window, cx: &mut App| {
                entity.update(cx, |this, cx| this.toggle_section(name, cx));
            }
        });
        let on_unhide_bot = self
            .sidebar_actions
            .on_show_bot
            .clone()
            .unwrap_or_else(|| Rc::new(|_, _, _| {}));
        let on_drop_bot = Rc::new({
            let entity = entity.clone();
            move |drag: DraggedBot, target: DropTarget, window: &mut Window, cx: &mut App| {
                entity.update(cx, |this, cx| {
                    this.handle_bot_drop(drag, target, window, cx)
                });
            }
        });
        let on_drop_hover = Rc::new({
            let entity = entity.clone();
            move |target: Option<DropTarget>, _: &mut Window, cx: &mut App| {
                entity.update(cx, |this, cx| {
                    if this.drop_hover != target {
                        this.drop_hover = target;
                        cx.notify();
                    }
                });
            }
        });
        let resize_entity = cx.entity();
        let on_sidebar_resize = Rc::new(move |_: Point<Pixels>, _: &mut Window, cx: &mut App| {
            resize_entity.update(cx, |this, cx| {
                this.drag = Some(ResizeDrag::Sidebar);
                cx.notify();
            });
        });
        let on_new_bot = Self::handler(cx, |this, window, cx| this.new_bot(window, cx));
        let on_search = Self::handler(cx, |this, window, cx| this.open_palette(window, cx));
        let on_server: BoundsHandler = Rc::new({
            let entity = entity.clone();
            move |anchor, window, cx| {
                entity.update(cx, |this, cx| this.open_server_menu(anchor, window, cx));
            }
        });
        let on_toggle_hidden = Self::handler(cx, |this, _, cx| this.toggle_hidden(cx));
        let inline_rename = self
            .inline_rename
            .as_ref()
            .map(|(target, input, _)| InlineRename { target, input });

        let listed = listed_chats(&self.chats, self.selected.as_deref(), &self.drafts);
        let rail_popover = self.rail_preview.as_ref().and_then(|preview| {
            let bot = self
                .bots
                .iter()
                .find(|bot| bot.profile == preview.profile)?;
            let other;
            let (chats, selected_chat) = if self.selected.as_ref() == Some(&preview.profile) {
                (&listed, self.selected_chat.as_deref())
            } else {
                other = listed_chats(&preview.chats, Some(&preview.profile), &self.drafts);
                (&other, None)
            };
            let panel = rail_chats_popover(
                RailPopoverSpec {
                    bot,
                    on_hover: on_rail_hover.clone(),
                    chats,
                    selected_chat,
                    palette,
                    on_select_chat: on_select_chat.clone(),
                    on_create_chat: on_create_chat.clone(),
                    on_chat_context: on_chat_context.clone(),
                    on_dismiss: Self::handler(cx, |this, _, cx| {
                        this.close_preview();
                        cx.notify();
                    }),
                },
                window,
                cx,
            );
            Some((bot.profile.as_str(), panel.into_any_element()))
        });
        let side = sidebar(
            Sidebar {
                bots: &self.bots,
                selected: self.selected.as_deref(),
                chats: &listed,
                selected_chat: self.selected_chat.as_deref(),
                server: &self.server,
                appearance: self.appearance,
                width: animated_sidebar_w,
                rail,
                rail_popover,
                collapsed_sections: &self.collapsed_sections,
                hidden_expanded: self.hidden_expanded,
                inline_rename,
                drop_hover: self.drop_hover.as_ref(),
                avatars: &mut self.avatars,
                on_select,
                on_rail_hover,
                on_select_chat,
                on_create_chat,
                on_new_bot,
                on_search,
                on_server,
                on_resize_start: on_sidebar_resize,
                on_bot_context,
                on_chat_context,
                on_section_context,
                on_toggle_section,
                on_toggle_hidden,
                on_unhide_bot,
                on_drop_bot,
                on_drop_hover,
            },
            window,
            cx,
        )
        .into_any_element();
        let main = self.chat_pane(
            window_width,
            animated_sidebar_w,
            effective_sidebar_w,
            palette,
            window,
            cx,
        );

        let model_menu_el = self.model.menu.clone().map(|(menu, anchor)| {
            let dismiss = Self::handler(cx, |this, window, cx| {
                this.model.menu = None;
                this.restore_focus(window, cx);
                cx.notify();
            });
            div()
                .id("model-menu-backdrop")
                .absolute()
                .inset_0()
                .occlude()
                .on_mouse_down(MouseButton::Left, move |_, window, cx| dismiss(window, cx))
                .child(
                    anchored()
                        .attach(anchor, Anchor::BottomRight)
                        .anchor(Anchor::TopRight)
                        .offset(point(px(0.0), px(tokens::MENU_ANCHOR_GAP)))
                        .snap_to_window_with_margin(px(tokens::MENU_VIEWPORT_MARGIN))
                        .child(menu),
                )
        });
        let menu_el = self.context_menu.as_ref().map(|menu| {
            let dismiss = Self::handler(cx, Self::close_menu);
            let entity = cx.entity();
            let on_submenu = Rc::new(
                move |sub: Option<SharedString>, _: &mut Window, cx: &mut App| {
                    entity.update(cx, |this, cx| {
                        if let Some(m) = &mut this.context_menu
                            && m.open_submenu != sub
                        {
                            m.open_submenu = sub;
                            m.cursor = None;
                            cx.notify();
                        }
                    });
                },
            );
            context_menu_overlay(menu, window.viewport_size(), palette, dismiss, on_submenu)
                .into_any_element()
        });
        let confirm_el = self.confirm.clone().map(|spec| {
            let on_close = Self::handler(cx, |this, window, cx| {
                this.confirm = None;
                if this.model.confirm.take().is_some()
                    && let Some(dismiss) = this.model.on_dismiss_confirm.clone()
                {
                    dismiss(window, cx);
                }
                cx.notify();
            });
            confirm_dialog(&spec, palette, on_close, window, cx).into_any_element()
        });

        let routine_editor = self.routine_editor_view(window, cx);
        let file_preview = self.file_preview_view(palette, window, cx);
        titlebar_drag(div().id("app-window"), window, cx)
            .test_support()
            .key_context("BotWindow")
            .on_action(cx.listener(Self::find_action))
            .on_action(cx.listener(Self::next_match))
            .on_action(cx.listener(Self::previous_match))
            .on_action(cx.listener(Self::previous_chat))
            .on_action(cx.listener(Self::next_chat))
            .on_action(
                cx.listener(|this, _: &crate::shortcuts::GoBack, window, cx| {
                    this.navigate(-1, window, cx)
                }),
            )
            .on_action(
                cx.listener(|this, _: &crate::shortcuts::GoForward, window, cx| {
                    this.navigate(1, window, cx)
                }),
            )
            .on_action(cx.listener(Self::toggle_read))
            .on_action(cx.listener(Self::open_skills))
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::menu_key))
            .on_action(cx.listener(|this, _: &ToggleSidebar, window, cx| {
                this.toggle_sidebar(window, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenPalette, window, cx| {
                this.open_palette(window, cx);
            }))
            .on_action(cx.listener(|this, _: &NewBotAction, window, cx| {
                this.new_bot(window, cx);
            }))
            .on_action(cx.listener(|this, _: &NewChatAction, window, cx| {
                this.new_chat(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleDetails, window, cx| {
                this.toggle_details(window, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenSettings, window, cx| {
                this.open_settings_modal(SettingsTab::General, window, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenShortcuts, window, cx| {
                this.open_shortcuts(window, cx);
            }))
            .on_action(cx.listener(|this, _: &SearchBots, window, cx| {
                this.open_palette(window, cx);
            }))
            .on_action(cx.listener(|this, _: &FocusComposer, window, cx| {
                this.focus_composer(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ZoomIn, window, cx| {
                this.zoom_by(1.0, window, cx);
            }))
            .on_action(cx.listener(|this, _: &ZoomOut, window, cx| {
                this.zoom_by(-1.0, window, cx);
            }))
            .on_action(cx.listener(|this, _: &ResetZoom, window, cx| {
                this.reset_zoom(window, cx);
            }))
            .on_action(cx.listener(|this, _: &PreviousBot, window, cx| {
                this.step_bot(-1, window, cx);
            }))
            .on_action(cx.listener(|this, _: &NextBot, window, cx| {
                this.step_bot(1, window, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectBot1, window, cx| {
                this.select_bot_index(0, window, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectBot2, window, cx| {
                this.select_bot_index(1, window, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectBot3, window, cx| {
                this.select_bot_index(2, window, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectBot4, window, cx| {
                this.select_bot_index(3, window, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectBot5, window, cx| {
                this.select_bot_index(4, window, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectBot6, window, cx| {
                this.select_bot_index(5, window, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectBot7, window, cx| {
                this.select_bot_index(6, window, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectBot8, window, cx| {
                this.select_bot_index(7, window, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectBot9, window, cx| {
                this.select_bot_index(8, window, cx);
            }))
            .on_action(cx.listener(|this, _: &DismissOverlay, window, cx| {
                this.dismiss_top_overlay(window, cx);
            }))
            .on_action(cx.listener(|_, _: &CloseWindow, window, _| {
                window.remove_window();
            }))
            .on_action(cx.listener(|this, _: &PageUp, _, cx| {
                this.transcript
                    .update(cx, |transcript, cx| transcript.scroll_pages(-1.0, cx));
            }))
            .on_action(cx.listener(|this, _: &PageDown, _, cx| {
                this.transcript
                    .update(cx, |transcript, cx| transcript.scroll_pages(1.0, cx));
            }))
            .on_action(cx.listener(|this, _: &ScrollToTop, _, cx| {
                this.transcript.update(cx, Transcript::scroll_to_top);
            }))
            .on_action(cx.listener(|this, _: &ScrollToBottom, _, cx| {
                this.transcript.update(cx, Transcript::scroll_to_bottom);
            }))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                if event.pressed_button == Some(MouseButton::Left) {
                    this.handle_drag_move(event.position, window, cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| this.finish_drag(window, cx)),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.composer.update(cx, |c, cx| c.close_popups(cx));
                }),
            )
            .on_drop::<ExternalPaths>(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                this.attach_paths(paths.paths().to_vec(), window, cx);
            }))
            .relative()
            .size_full()
            .flex()
            .flex_row()
            .bg(rgb(palette.bg_pane))
            .text_color(rgb(palette.text_primary))
            .child(side)
            .child(main)
            .children(menu_el)
            .children(model_menu_el)
            .children(self.new_bot.clone())
            .children(self.avatar_editor.clone())
            .children(self.name_prompt.clone())
            .children(confirm_el)
            .children(self.routine_dialog.clone())
            .children(routine_editor)
            .children(self.settings_modal.clone())
            .children(self.shortcuts.clone())
            .children(self.palette.clone())
            .children(file_preview)
    }
}

fn bind_keys_once(cx: &mut App) {
    let bound = cx.default_global::<KeysBound>();
    if bound.0 {
        return;
    }
    bound.0 = true;
    let bindings = crate::shortcuts::key_bindings(cx);
    cx.bind_keys(bindings);
}

fn listed_chats<'a>(
    chats: &'a [ChatSummary],
    profile: Option<&str>,
    drafts: &BTreeMap<String, String>,
) -> std::borrow::Cow<'a, [ChatSummary]> {
    if chats
        .iter()
        .all(|chat| chat.is_bot_chat || !chat.title.trim().is_empty())
    {
        return std::borrow::Cow::Borrowed(chats);
    }
    let mut listed = Vec::with_capacity(chats.len());
    for chat in chats {
        let mut row = chat.clone();
        if !chat.is_bot_chat && chat.title.trim().is_empty() {
            let draft = profile
                .and_then(|p| drafts.get(&format!("{p}\0{}", chat.id)))
                .or_else(|| drafts.get(&chat.id));
            row.title = if !chat.preview.trim().is_empty() {
                chat.preview
                    .trim()
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .to_owned()
            } else if draft.is_some_and(|text| !text.trim().is_empty()) {
                "Draft".to_owned()
            } else if chat.activity != Activity::Idle || chat.unread || chat.pinned {
                "New chat".to_owned()
            } else {
                continue;
            };
        }
        listed.push(row);
    }
    std::borrow::Cow::Owned(listed)
}

fn sidebar_bots(bots: &[BotSummary]) -> Vec<BotSummary> {
    let (pinned, unpinned) = roster_order(bots.iter().filter(|bot| !bot.hidden));
    pinned.into_iter().chain(unpinned).cloned().collect()
}

fn ordered_visible_profiles(bots: &[BotSummary]) -> Vec<String> {
    sidebar_bots(bots)
        .into_iter()
        .map(|bot| bot.profile)
        .collect()
}

fn section_slug(name: &str) -> String {
    let mut slug = String::new();
    for ch in name.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    slug.trim_matches('-').to_owned()
}

fn can_dock_details(window_width: f32, sidebar_width: f32) -> bool {
    window_width >= sidebar_width + tokens::CHAT_MIN_WIDTH + tokens::DETAILS_MIN_WIDTH
}

fn max_details_width(window_width: f32, sidebar_width: f32, docked: bool) -> f32 {
    let available = (window_width - sidebar_width).max(0.0);
    if docked {
        (available / 2.0)
            .floor()
            .min(available - tokens::CHAT_MIN_WIDTH)
            .max(tokens::DETAILS_MIN_WIDTH)
    } else {
        (available - tokens::DETAILS_OVERLAY_INSET * 2.0).max(tokens::DETAILS_MIN_WIDTH)
    }
}

fn active_activity(bots: &[BotSummary], selected: Option<&str>) -> Activity {
    selected
        .and_then(|profile| bots.iter().find(|bot| bot.profile == profile))
        .map_or(Activity::Idle, |bot| bot.activity.clone())
}

fn active_bot_color(bots: &[BotSummary], selected: Option<&str>) -> Color {
    selected
        .and_then(|profile| bots.iter().find(|bot| bot.profile == profile))
        .map_or(Color::Blue, |bot| bot_identity(bot).color)
}

fn active_bot_identity(bots: &[BotSummary], selected: Option<&str>) -> Identity {
    selected
        .and_then(|profile| bots.iter().find(|bot| bot.profile == profile))
        .map_or_else(|| Identity::from_name("bot"), bot_identity)
}

fn active_bot_model(bots: &[BotSummary], selected: Option<&str>) -> String {
    selected
        .and_then(|profile| bots.iter().find(|bot| bot.profile == profile))
        .map_or_else(String::new, |bot| bot.model.clone())
}

fn composer_placeholder(bots: &[BotSummary], selected: Option<&str>) -> String {
    let name = selected
        .and_then(|profile| bots.iter().find(|bot| bot.profile == profile))
        .map(|bot| bot.name.as_str());
    match name {
        Some(name) => format!("Message {name}"),
        None => "Message".to_owned(),
    }
}

fn chat_empty(
    bot: &BotSummary,
    avatar_t: f32,
    appearance: Appearance,
    palette: Palette,
) -> impl IntoElement {
    let avatar_pose = pose(
        bot_identity(bot),
        activity_to_avatar_state(&bot.activity),
        avatar_t,
    );
    div()
        .id("chat-empty")
        .test_support()
        .role(Role::Group)
        .aria_label(bot.name.clone())
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(tokens::EMPTY_CHAT_GAP))
        .child(
            div()
                .id("chat-empty-avatar")
                .test_support()
                .w(px(tokens::EMPTY_AVATAR_SIZE))
                .h(px(tokens::EMPTY_AVATAR_SIZE))
                .flex_shrink_0()
                .child(Avatar::themed(
                    avatar_pose,
                    px(tokens::EMPTY_AVATAR_SIZE),
                    appearance,
                )),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(tokens::EMPTY_TEXT_GAP))
                .child(
                    div()
                        .id("chat-empty-name")
                        .test_support()
                        .text_size(px(tokens::FONT_SIZE_XXL))
                        .line_height(px(tokens::LINE_HEIGHT_XXL))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(palette.text_primary))
                        .child(bot.name.clone()),
                )
                .child(
                    div()
                        .id("chat-empty-subtitle")
                        .test_support()
                        .text_size(px(tokens::FONT_SIZE_BASE))
                        .line_height(px(tokens::LINE_HEIGHT_BASE))
                        .text_color(rgba(palette.text_secondary))
                        .child(EMPTY_SUBTITLE),
                ),
        )
}

fn no_bot(link: Link, server: &str, palette: Palette) -> impl IntoElement {
    let (headline, detail) = match link {
        Link::Connecting => ("Connecting".to_owned(), server.to_owned()),
        Link::Offline => (
            "You're offline".to_owned(),
            "Your Bots will appear when the connection is back.".to_owned(),
        ),
        Link::Refused => (REFUSED.to_owned(), REFUSED_ADVICE.to_owned()),
        Link::Online => (
            "No Bots yet".to_owned(),
            "Create one with the + button.".to_owned(),
        ),
    };
    div()
        .id("chat-blank")
        .test_support()
        .role(Role::Status)
        .aria_label(headline.clone())
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(tokens::EMPTY_TEXT_GAP))
        .child(
            div()
                .text_size(px(tokens::FONT_SIZE_BASE))
                .line_height(px(tokens::LINE_HEIGHT_BASE))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(palette.text_primary))
                .child(headline),
        )
        .child(
            div()
                .text_size(px(tokens::FONT_SIZE_SM))
                .line_height(px(tokens::LINE_HEIGHT_SM))
                .text_color(rgba(palette.text_secondary))
                .child(detail),
        )
}

fn link_banner(
    link: Link,
    palette: Palette,
    on_reconnect: Option<ClickHandler>,
) -> Option<impl IntoElement> {
    let (bg, fg, label, can_retry) = match link {
        Link::Online => return None,
        Link::Connecting => (
            palette.warn_secondary,
            palette.warn_text,
            "Connecting to Hermes...".to_owned(),
            true,
        ),
        Link::Offline => (
            palette.danger_secondary,
            palette.danger_text,
            "Offline. Showing saved messages.".to_owned(),
            true,
        ),
        Link::Refused => (
            palette.danger_secondary,
            palette.danger_text,
            format!("Sign-in needed. {REFUSED_ADVICE}"),
            false,
        ),
    };

    Some(
        div()
            .id("link-banner")
            .test_support()
            .role(Role::Status)
            .aria_label(label.clone())
            .mt(px(tokens::TRANSCRIPT_PAD_TOP))
            .h(px(tokens::BANNER_HEIGHT))
            .w_full()
            .px(px(tokens::BANNER_PAD_X))
            .flex_shrink_0()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(tokens::BANNER_GAP))
            .bg(rgba(bg))
            .border_y(px(tokens::BORDER_HAIRLINE))
            .border_color(rgba(palette.border_tertiary))
            .child(
                div()
                    .w(px(tokens::BANNER_DOT_SIZE))
                    .h(px(tokens::BANNER_DOT_SIZE))
                    .rounded_full()
                    .flex_shrink_0()
                    .bg(rgb(fg)),
            )
            .child(
                div()
                    .id("link-banner-label")
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(tokens::FONT_SIZE_XS))
                    .line_height(px(tokens::LINE_HEIGHT_XS))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(fg))
                    .child(label),
            )
            .when(can_retry, |d| {
                d.child(
                    div()
                        .id("link-banner-retry")
                        .test_support()
                        .role(Role::Button)
                        .aria_label("Retry")
                        .flex_shrink_0()
                        .h(px(tokens::BANNER_RETRY_HEIGHT))
                        .px(px(tokens::BANNER_RETRY_PAD_X))
                        .rounded_full()
                        .bg(rgba(palette.bg_secondary))
                        .hover(|s| s.bg(rgba(palette.bg_secondary_hover)))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .text_size(px(tokens::FONT_SIZE_XS))
                        .line_height(px(tokens::LINE_HEIGHT_XS))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(fg))
                        .when_some(on_reconnect, |d, handler| {
                            d.on_click(move |_, window, cx| handler(window, cx))
                        })
                        .child("Retry"),
                )
            }),
    )
}

pub(crate) fn titlebar_drag(
    root: Stateful<Div>,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let pressed = window.use_keyed_state("titlebar-pressed", cx, |_, _| false);
    let down = pressed.clone();
    let up = pressed.clone();
    root.on_mouse_down(MouseButton::Left, move |event, window, cx| {
        if window.default_prevented() || tokens::unzoom(event.position.y) >= tokens::TITLEBAR_HEIGHT
        {
            return;
        }
        if event.click_count == 2 {
            window.titlebar_double_click();
        } else {
            down.update(cx, |pressed, _| *pressed = true);
        }
    })
    .on_mouse_up(MouseButton::Left, move |_, _, cx| {
        up.update(cx, |pressed, _| *pressed = false);
    })
    .on_mouse_move(move |event, window, cx| {
        if event.pressed_button == Some(MouseButton::Left) && *pressed.read(cx) {
            pressed.update(cx, |pressed, _| *pressed = false);
            window.start_window_move();
        }
    })
}
