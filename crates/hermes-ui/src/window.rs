use std::collections::HashSet;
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
    Activity, Attention, BotSummary, ChatSummary, Creation, Link, Plugin, Routine, Row,
};

use crate::avatar::Avatar;
use crate::avatar_editor::{AvatarEditor, bot_look};
use crate::composer::{Composer, InterruptHandler};
use crate::context_menu::{
    BotMenuCallbacks, ChatMenuCallbacks, ConfirmSpec, ContextMenuState, NamePrompt,
    NamePromptConfig, NameSubmitHandler, SectionChoiceHandler, build_bot_menu, build_chat_menu,
    build_section_menu, confirm_dialog, context_menu_overlay,
};
use crate::form::field_editor_style;
use crate::header::{ChatHeader, chat_header, page_header, panel_header};
use crate::inspector::{DetailsPanel, inspector};
use crate::motion::WindowPrefs;
use crate::new_bot::{CreateBotHandler, CreateBotWithLookHandler, NewBot, NewBotConfig};
use crate::pages::{plugins_page, settings_page};
use crate::sidebar::{
    ClickHandler, DraggedBot, DropTarget, FooterRow, InlineRename, InlineRenameTarget,
    MessageSearchHit, RailPopoverSpec, SelectBotHandler, Sidebar, SidebarActions, SidebarAvatars,
    activity_to_avatar_state, rail_chats_popover, sidebar,
};
use crate::tokens::{self, Appearance, Palette};
use crate::transcript::{AnswerHandler, Transcript};

actions!(hermes_ui, [ToggleSidebar, NewChat]);

pub type PrefsHandler = Rc<dyn Fn(WindowPrefs, &mut Window, &mut App)>;

const EMPTY_SUBTITLE: &str = "Send a message to start chatting.";
const SEARCH_PLACEHOLDER: &str = "Search";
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
enum Pane {
    Chat,
    Plugins,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ResizeDrag {
    Sidebar,
    Details,
}

pub struct BotWindow {
    bots: Vec<BotSummary>,
    selected: Option<String>,
    shown: Option<String>,
    link: Link,
    server: String,
    appearance: Appearance,
    now_unix: i64,
    utc_offset: i64,
    avatar_t: f32,
    pane: Pane,
    prefs: WindowPrefs,
    drag: Option<ResizeDrag>,
    sidebar_motion: TransitionState<f32>,
    details_motion: TransitionState<f32>,
    inspector_open: bool,
    routines: Option<Vec<Routine>>,
    plugins: Option<Vec<Plugin>>,
    creation: Creation,
    new_bot: Option<Entity<NewBot>>,
    transcript: Entity<Transcript>,
    composer: Entity<Composer>,
    search: Entity<InputState>,
    focus_handle: FocusHandle,
    on_select: Option<SelectBotHandler>,
    on_create: Option<CreateBotHandler>,
    on_inspect: Option<ClickHandler>,
    on_plugins: Option<ClickHandler>,
    on_sign_out: Option<ClickHandler>,
    on_prefs: Option<PrefsHandler>,
    chats: Vec<ChatSummary>,
    selected_chat: Option<String>,
    shown_chat: Option<String>,
    message_hits: Vec<MessageSearchHit>,
    avatars: SidebarAvatars,
    collapsed_sections: HashSet<String>,
    hidden_expanded: bool,
    rail_chats_open: bool,
    context_menu: Option<ContextMenuState>,
    confirm: Option<ConfirmSpec>,
    name_prompt: Option<Entity<NamePrompt>>,
    inline_rename: Option<(InlineRenameTarget, Entity<InputState>, Subscription)>,
    avatar_editor: Option<Entity<AvatarEditor>>,
    drop_hover: Option<DropTarget>,
    on_create_with_look: Option<CreateBotWithLookHandler>,
    sidebar_actions: SidebarActions,
    _subscriptions: [Subscription; 3],
}

impl BotWindow {
    pub fn new(
        state: WindowState,
        on_send: impl Fn(String, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        bind_keys_once(cx);
        let appearance = Appearance::from(window.appearance());
        let prefs = state.prefs.clamped();
        let placeholder = composer_placeholder(&state.bots, state.selected.as_deref());
        let active_activity = active_activity(&state.bots, state.selected.as_deref());
        let bot_color = active_bot_color(&state.bots, state.selected.as_deref());
        let bot_model = active_bot_model(&state.bots, state.selected.as_deref());
        let running = active_activity != Activity::Idle;
        let transcript = cx.new(|cx| {
            let mut transcript = Transcript::new(&state.rows, appearance, bot_color, cx);
            transcript.set_activity(&active_activity, cx);
            transcript.set_avatar_t(state.avatar_t, cx);
            transcript
        });
        let composer = cx.new(|cx| {
            let mut composer = Composer::new(placeholder, appearance, on_send, window, cx);
            composer.set_running(running, cx);
            composer.set_bot_color(bot_color, cx);
            composer.set_model(bot_model, cx);
            composer
        });
        let search = cx.new(|cx| {
            let mut input = InputState::new(window, cx)
                .placeholder(SEARCH_PLACEHOLDER)
                .clean_on_escape();
            input.set_editor_style(field_editor_style(appearance));
            input.set_accessibility(
                InputAccessibility::new(Some(Role::SearchInput))
                    .with_label(Some(SEARCH_PLACEHOLDER.into()))
                    .with_placeholder(Some(SEARCH_PLACEHOLDER.into()))
                    .with_value_exposed(true),
            );
            input
        });
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        let search_changed = cx.subscribe_in(
            &search,
            window,
            |this, input, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::Change) {
                    let query = input.read(cx).value().trim().to_owned();
                    if query.is_empty() {
                        this.message_hits.clear();
                    } else if let Some(handler) = this.sidebar_actions.on_message_search.clone() {
                        handler(&query, window, cx);
                    }
                    cx.notify();
                }
            },
        );
        let appearance_changed = cx.observe_window_appearance(window, |this, window, cx| {
            this.set_appearance(window.appearance().into(), cx);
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
            pane: Pane::Chat,
            prefs,
            drag: None,
            sidebar_motion: TransitionState::default(),
            details_motion,
            inspector_open: false,
            routines: None,
            plugins: None,
            creation: Creation::Idle,
            new_bot: None,
            transcript,
            composer,
            search,
            focus_handle,
            on_select: None,
            on_create: None,
            on_inspect: None,
            on_plugins: None,
            on_sign_out: None,
            on_prefs: None,
            chats: Vec::new(),
            selected_chat: None,
            shown_chat: None,
            message_hits: Vec::new(),
            avatars: SidebarAvatars::default(),
            collapsed_sections: HashSet::new(),
            hidden_expanded: false,
            rail_chats_open: false,
            context_menu: None,
            confirm: None,
            name_prompt: None,
            inline_rename: None,
            avatar_editor: None,
            drop_hover: None,
            on_create_with_look: None,
            sidebar_actions: SidebarActions::default(),
            _subscriptions: [search_changed, appearance_changed, bounds_changed],
        }
    }

    pub fn set_on_answer(&mut self, handler: AnswerHandler, cx: &mut Context<Self>) {
        self.transcript
            .update(cx, |transcript, _| transcript.set_on_answer(handler));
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

    pub fn set_on_inspect(&mut self, handler: ClickHandler) {
        self.on_inspect = Some(handler);
    }

    pub fn set_on_plugins(&mut self, handler: ClickHandler) {
        self.on_plugins = Some(handler);
    }

    pub fn set_on_sign_out(&mut self, handler: ClickHandler) {
        self.on_sign_out = Some(handler);
    }

    pub fn set_on_prefs_change(&mut self, handler: PrefsHandler) {
        self.on_prefs = Some(handler);
    }

    pub fn set_on_create_with_look(&mut self, handler: CreateBotWithLookHandler) {
        self.on_create_with_look = Some(handler);
    }

    pub fn set_sidebar_actions(&mut self, actions: SidebarActions) {
        self.sidebar_actions = actions;
    }

    pub fn set_chats(&mut self, chats: &[ChatSummary], cx: &mut Context<Self>) {
        if self.chats.as_slice() == chats {
            return;
        }
        self.chats = chats.to_vec();
        cx.notify();
    }

    pub fn set_selected_chat(&mut self, selected: Option<String>, cx: &mut Context<Self>) {
        if self.selected_chat == selected {
            return;
        }
        self.selected_chat = selected;
        cx.notify();
    }

    pub fn set_message_search_results(
        &mut self,
        hits: Vec<MessageSearchHit>,
        cx: &mut Context<Self>,
    ) {
        if self.message_hits == hits {
            return;
        }
        self.message_hits = hits;
        cx.notify();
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

    pub fn create_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(profile) = self.selected.clone() else {
            return;
        };
        if let Some(handler) = self.sidebar_actions.on_create_chat.clone() {
            handler(&profile, window, cx);
        }
    }

    pub fn active_sidebar_avatar_count(&self) -> usize {
        self.avatars.count()
    }

    pub fn any_idle_sidebar_avatar_animating(&self) -> bool {
        self.avatars.any_idle_animating()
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
        self.bots = bots.to_vec();
        self.sync_active_bot(cx);
        cx.notify();
    }

    pub fn set_clock(
        &mut self,
        now_unix: i64,
        utc_offset: i64,
        avatar_t: f32,
        cx: &mut Context<Self>,
    ) {
        self.now_unix = now_unix;
        self.utc_offset = utc_offset;
        self.avatar_t = avatar_t;
        self.transcript
            .update(cx, |transcript, cx| transcript.set_avatar_t(avatar_t, cx));
        cx.notify();
    }

    pub fn set_rows(&mut self, rows: &[Row], cx: &mut Context<Self>) {
        let same_chat = self.shown == self.selected && self.shown_chat == self.selected_chat;
        self.shown.clone_from(&self.selected);
        self.shown_chat.clone_from(&self.selected_chat);
        self.transcript.update(cx, |transcript, cx| {
            if same_chat {
                transcript.set_rows(rows, cx);
            } else {
                transcript.show(rows, cx);
            }
        });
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
        cx.notify();
    }

    pub fn set_routines(&mut self, routines: Option<&[Routine]>, cx: &mut Context<Self>) {
        if self.routines.as_deref() == routines {
            return;
        }
        self.routines = routines.map(<[Routine]>::to_vec);
        cx.notify();
    }

    pub fn set_plugins(&mut self, plugins: Option<&[Plugin]>, cx: &mut Context<Self>) {
        if self.plugins.as_deref() == plugins {
            return;
        }
        self.plugins = plugins.map(<[Plugin]>::to_vec);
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
        if self.on_create.is_none() && self.on_create_with_look.is_none() {
            return;
        }
        let pending = matches!(self.creation, Creation::Pending { .. });
        let on_create = self.on_create.clone();
        let on_create_with_look = self.on_create_with_look.clone();
        let on_close = Self::handler(cx, |this, window, cx| this.close_new_bot(window, cx));
        let on_exited = Self::handler(cx, |this, window, cx| this.finish_close_new_bot(window, cx));
        let appearance = self.appearance;
        self.new_bot = Some(cx.new(|cx| {
            NewBot::new(
                NewBotConfig {
                    pending,
                    appearance,
                    on_create,
                    on_create_with_look,
                    on_close,
                    on_exited,
                },
                window,
                cx,
            )
        }));
        cx.notify();
    }

    pub fn show_settings(&mut self, cx: &mut Context<Self>) {
        self.pane = Pane::Settings;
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
        self.selected = selected;
        let placeholder = composer_placeholder(&self.bots, self.selected.as_deref());
        self.composer.update(cx, |composer, cx| {
            composer.set_placeholder(placeholder, window, cx);
        });
        self.routines = None;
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
        self.search.update(cx, |search, cx| {
            search.set_editor_style(field_editor_style(appearance));
            cx.notify();
        });
        if let Some(dialog) = &self.new_bot {
            dialog.update(cx, |dialog, cx| dialog.set_appearance(appearance, cx));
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

    fn active_bot(&self) -> Option<&BotSummary> {
        let profile = self.selected.as_deref()?;
        self.bots.iter().find(|bot| bot.profile == profile)
    }

    fn sync_active_bot(&mut self, cx: &mut Context<Self>) {
        let activity = active_activity(&self.bots, self.selected.as_deref());
        let color = active_bot_color(&self.bots, self.selected.as_deref());
        let model = active_bot_model(&self.bots, self.selected.as_deref());
        let running = activity != Activity::Idle;
        self.composer.update(cx, |composer, cx| {
            composer.set_running(running, cx);
            composer.set_bot_color(color, cx);
            composer.set_model(model, cx);
        });
        self.transcript.update(cx, |transcript, cx| {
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
        self.pane = Pane::Chat;
        self.set_selected(Some(profile.to_owned()), window, cx);
        if let Some(handler) = self.on_select.clone() {
            handler(profile, window, cx);
        }
        cx.notify();
    }

    fn toggle_inspector(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.inspector_open = !self.inspector_open;
        self.refresh_details(window, cx);
        cx.notify();
    }

    fn close_inspector(&mut self, cx: &mut Context<Self>) {
        if !self.inspector_open {
            return;
        }
        self.inspector_open = false;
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
        let window_width: f32 = window.viewport_size().width.into();
        let x: f32 = position.x.into();
        match kind {
            ResizeDrag::Sidebar => {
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
            ResizeDrag::Details => {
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
        }
        cx.notify();
    }

    fn finish_drag(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.drag.take().is_some() {
            self.emit_prefs(window, cx);
            cx.notify();
        }
    }

    fn effective_sidebar_width(&self, window_width: f32) -> f32 {
        let auto_rail = window_width < self.prefs.sidebar_width + tokens::CHAT_MIN_WIDTH;
        if self.prefs.sidebar_compact || auto_rail {
            tokens::SIDEBAR_RAIL_WIDTH
        } else {
            self.prefs.sidebar_width
        }
    }

    fn refresh_details(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.inspector_open
            && let Some(inspect) = self.on_inspect.clone()
        {
            inspect(window, cx);
        }
        if self.pane == Pane::Plugins
            && let Some(plugins) = self.on_plugins.clone()
        {
            plugins(window, cx);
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

    fn show_plugins(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pane = Pane::Plugins;
        self.refresh_details(window, cx);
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
        let active_bot = self.active_bot().cloned();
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
        self.transcript
            .update(cx, |transcript, _| transcript.set_pane_width(chat_col_w));

        let body = match active_bot.as_ref() {
            Some(bot) if self.transcript.read(cx).is_empty() => {
                chat_empty(bot, self.avatar_t, palette).into_any_element()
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
                inspector_open: self.inspector_open,
                header_width: chat_col_w,
                palette,
                on_toggle_inspector: toggle.clone(),
            },
            window,
            cx,
        );
        let details_panel = active_bot.as_ref().filter(|_| details_visible).map(|bot| {
            let panel_hdr = panel_header(palette, close_details.clone(), window, cx);
            inspector(
                DetailsPanel {
                    bot,
                    routines: self.routines.as_deref(),
                    avatar_t: self.avatar_t,
                    width: details_w,
                    docked: details_docked,
                    progress: details_progress,
                    palette,
                    on_close: close_details,
                    on_resize_start: start_details_resize,
                    on_resize_reset: reset_details,
                },
                panel_hdr,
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
            .when_some(link_banner(self.link, palette), |d, banner| d.child(banner))
            .child(body)
            .when(active_bot.is_some(), |d| d.child(self.composer.clone()))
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

    fn page(&self, palette: Palette) -> AnyElement {
        let (name, body) = match self.pane {
            Pane::Plugins => (
                "Plugins",
                plugins_page(self.plugins.as_deref(), self.link, palette).into_any_element(),
            ),
            Pane::Chat | Pane::Settings => (
                "Settings",
                settings_page(&self.server, self.link, palette, self.on_sign_out.clone())
                    .into_any_element(),
            ),
        };
        div()
            .id("page")
            .test_support()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .bg(rgb(palette.bg_pane))
            .child(page_header(name, palette))
            .child(body)
            .into_any_element()
    }

    fn rail_select(&mut self, profile: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected.as_deref() == Some(profile) && self.pane == Pane::Chat {
            self.rail_chats_open = !self.rail_chats_open;
            cx.notify();
            return;
        }
        self.select(profile, window, cx);
        self.rail_chats_open = true;
        cx.notify();
    }

    fn select_chat(
        &mut self,
        profile: &str,
        session_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pane = Pane::Chat;
        self.selected_chat = Some(session_id.to_owned());
        self.rail_chats_open = false;
        if let Some(handler) = self.sidebar_actions.on_select_chat.clone() {
            handler(profile, session_id, window, cx);
        }
        cx.notify();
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

    fn handle_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.context_menu.take().is_some()
            || self.confirm.take().is_some()
            || self.name_prompt.take().is_some()
            || self.avatar_editor.take().is_some()
            || self.inline_rename.take().is_some()
        {
            window.focus(&self.focus_handle, cx);
            cx.notify();
            return;
        }
        if self.rail_chats_open {
            self.rail_chats_open = false;
            window.focus(&self.focus_handle, cx);
            cx.notify();
        }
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

    fn open_bot_context(
        &mut self,
        bot: BotSummary,
        position: Point<Pixels>,
        rail: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle, cx);
        let sections = self.existing_sections();
        let profile = bot.profile.clone();
        let bot_name = bot.name.clone();
        let pinned = bot.pinned;
        let hidden = bot.hidden;
        let unread = bot.attention == Attention::Unread;
        let actions = self.sidebar_actions.clone();
        let next_pin_order = self.bots.iter().filter(|b| b.pinned).count() as u64;
        let entity = cx.entity();

        let on_pin_toggle: ClickHandler = Rc::new({
            let actions = actions.clone();
            let profile = profile.clone();
            move |window, cx| {
                if pinned {
                    if let Some(h) = actions.on_unpin_bot.clone() {
                        h(&profile, window, cx);
                    }
                } else if let Some(h) = actions.on_pin_bot.clone() {
                    h(&profile, Some(next_pin_order), window, cx);
                }
            }
        });
        let on_move_to_section: SectionChoiceHandler = Rc::new({
            let actions = actions.clone();
            let profile = profile.clone();
            move |section, window, cx| {
                if let Some(h) = actions.on_move_bot_section.clone() {
                    let slug = section.as_deref().map(section_slug);
                    h(&profile, slug.as_deref(), section.as_deref(), window, cx);
                }
            }
        });
        let on_new_section: ClickHandler = Rc::new({
            let entity = entity.clone();
            let actions = actions.clone();
            let profile = profile.clone();
            move |window, cx| {
                let actions_submit = actions.clone();
                let profile_submit = profile.clone();
                entity.update(cx, |this, cx| {
                    this.open_name_prompt(
                        "New section",
                        "Section name",
                        "",
                        Rc::new(move |name, window, cx| {
                            if let Some(h) = actions_submit.on_move_bot_section.clone() {
                                let slug = section_slug(&name);
                                h(&profile_submit, Some(&slug), Some(&name), window, cx);
                            }
                        }),
                        window,
                        cx,
                    );
                });
            }
        });
        let on_unread_toggle: ClickHandler = Rc::new({
            let actions = actions.clone();
            let profile = profile.clone();
            move |window, cx| {
                if let Some(h) = actions.on_mark_bot_unread.clone() {
                    h(&profile, !unread, window, cx);
                }
            }
        });
        let on_rename: ClickHandler = Rc::new({
            let entity = entity.clone();
            let actions = actions.clone();
            let profile = profile.clone();
            let current_name = bot_name.clone();
            move |window, cx| {
                if pinned || rail || hidden {
                    let actions_submit = actions.clone();
                    let profile_submit = profile.clone();
                    entity.update(cx, |this, cx| {
                        this.open_name_prompt(
                            "Rename Bot",
                            "Bot name",
                            &current_name,
                            Rc::new(move |name, window, cx| {
                                if let Some(h) = actions_submit.on_rename_bot.clone() {
                                    h(&profile_submit, &name, window, cx);
                                }
                            }),
                            window,
                            cx,
                        );
                    });
                } else {
                    entity.update(cx, |this, cx| {
                        this.begin_inline_rename(
                            InlineRenameTarget::Bot {
                                profile: profile.clone(),
                            },
                            &current_name,
                            window,
                            cx,
                        );
                    });
                }
            }
        });
        let on_edit_avatar: ClickHandler = Rc::new({
            let entity = entity.clone();
            let profile = profile.clone();
            move |window, cx| {
                entity.update(cx, |this, cx| this.open_avatar_editor(&profile, window, cx));
            }
        });
        let on_hide_toggle: ClickHandler = Rc::new({
            let actions = actions.clone();
            let profile = profile.clone();
            move |window, cx| {
                if hidden {
                    if let Some(h) = actions.on_show_bot.clone() {
                        h(&profile, window, cx);
                    }
                } else if let Some(h) = actions.on_hide_bot.clone() {
                    h(&profile, window, cx);
                }
            }
        });
        let on_delete: ClickHandler = Rc::new({
            let entity = entity.clone();
            let profile = profile.clone();
            let bot_name = bot_name.clone();
            move |_, cx| {
                let actions_confirm = actions.clone();
                let profile_confirm = profile.clone();
                entity.update(cx, |this, cx| {
                    this.confirm = Some(ConfirmSpec {
                        title: format!("Delete {bot_name}?").into(),
                        body: "This removes the Bot and its chats from Hermes.".into(),
                        confirm_label: "Delete".into(),
                        danger: true,
                        on_confirm: Rc::new(move |window, cx| {
                            if let Some(h) = actions_confirm.on_delete_bot.clone() {
                                h(&profile_confirm, window, cx);
                            }
                        }),
                    });
                    cx.notify();
                });
            }
        });

        self.context_menu = Some(build_bot_menu(
            &bot,
            &sections,
            position,
            BotMenuCallbacks {
                on_pin_toggle,
                on_move_to_section,
                on_new_section,
                on_unread_toggle,
                on_rename,
                on_edit_avatar,
                on_hide_toggle,
                on_delete,
            },
        ));
        cx.notify();
    }

    fn open_chat_context(
        &mut self,
        profile: String,
        chat: ChatSummary,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle, cx);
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
                    this.rail_chats_open = false;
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
                        confirm_label: "Delete".into(),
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
        window.focus(&self.focus_handle, cx);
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

    fn handle_bot_drop(
        &mut self,
        drag: DraggedBot,
        target: DropTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.drop_hover = None;
        match target {
            DropTarget::PinEmpty => {
                if let Some(h) = self.sidebar_actions.on_pin_bot.clone() {
                    h(&drag.profile, Some(0), window, cx);
                }
            }
            DropTarget::PinAt(target_index) => {
                let mut order: Vec<String> = {
                    let mut pinned: Vec<&BotSummary> =
                        self.bots.iter().filter(|b| !b.hidden && b.pinned).collect();
                    pinned.sort_by(|a, b| {
                        a.pin_order
                            .unwrap_or(u64::MAX)
                            .cmp(&b.pin_order.unwrap_or(u64::MAX))
                            .then_with(|| a.profile.cmp(&b.profile))
                    });
                    pinned.into_iter().map(|b| b.profile.clone()).collect()
                };
                order.retain(|p| p != &drag.profile);
                let idx = target_index.min(order.len());
                order.insert(idx, drag.profile);
                if let Some(h) = self.sidebar_actions.on_pin_bot.clone() {
                    for (pos, profile) in order.iter().enumerate() {
                        h(profile, Some(pos as u64), window, cx);
                    }
                }
            }
            DropTarget::Section(section_name) => {
                if drag.was_pinned
                    && let Some(h) = self.sidebar_actions.on_unpin_bot.clone()
                {
                    h(&drag.profile, window, cx);
                }
                if let Some(h) = self.sidebar_actions.on_move_bot_section.clone() {
                    let slug = section_slug(&section_name);
                    h(&drag.profile, Some(&slug), Some(&section_name), window, cx);
                }
            }
            DropTarget::Uncategorized => {
                if drag.was_pinned
                    && let Some(h) = self.sidebar_actions.on_unpin_bot.clone()
                {
                    h(&drag.profile, window, cx);
                }
                if let Some(h) = self.sidebar_actions.on_move_bot_section.clone() {
                    h(&drag.profile, None, None, window, cx);
                }
            }
        }
        cx.notify();
    }
}

impl Render for BotWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = tokens::palette(self.appearance);
        let window_width: f32 = window.viewport_size().width.into();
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
        if !rail && self.rail_chats_open {
            self.rail_chats_open = false;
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
        let on_rail_select: SelectBotHandler = Rc::new({
            let entity = entity.clone();
            move |profile, window, cx| {
                entity.update(cx, |this, cx| this.rail_select(profile, window, cx));
            }
        });
        let on_select_chat = Rc::new({
            let entity = entity.clone();
            move |profile: &str, sid: &str, window: &mut Window, cx: &mut App| {
                entity.update(cx, |this, cx| this.select_chat(profile, sid, window, cx));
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
                    this.open_bot_context(bot, pos, rail, window, cx)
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
        let active_footer = match self.pane {
            Pane::Chat => None,
            Pane::Plugins => Some(FooterRow::Plugins),
            Pane::Settings => Some(FooterRow::Account),
        };
        let on_new_bot = Self::handler(cx, |this, window, cx| this.new_bot(window, cx));
        let on_toggle_compact =
            Self::handler(cx, |this, window, cx| this.toggle_sidebar(window, cx));
        let on_plugins = Self::handler(cx, |this, window, cx| this.show_plugins(window, cx));
        let on_account = Self::handler(cx, |this, _, cx| this.show_settings(cx));
        let on_toggle_hidden = Self::handler(cx, |this, _, cx| this.toggle_hidden(cx));
        let inline_rename = self
            .inline_rename
            .as_ref()
            .map(|(target, input, _)| InlineRename { target, input });

        let side = sidebar(
            Sidebar {
                bots: &self.bots,
                selected: self.selected.as_deref().filter(|_| self.pane == Pane::Chat),
                chats: &self.chats,
                selected_chat: self.selected_chat.as_deref(),
                message_hits: &self.message_hits,
                active_footer,
                search: &self.search,
                account: &self.server,
                appearance: self.appearance,
                width: animated_sidebar_w,
                rail,
                now_unix: self.now_unix,
                utc_offset: self.utc_offset,
                collapsed_sections: &self.collapsed_sections,
                hidden_expanded: self.hidden_expanded,
                inline_rename,
                drop_hover: self.drop_hover.as_ref(),
                avatars: &mut self.avatars,
                on_select,
                on_rail_select,
                on_select_chat: on_select_chat.clone(),
                on_create_chat: on_create_chat.clone(),
                on_new_bot,
                on_toggle_compact,
                on_plugins,
                on_account,
                on_resize_start: on_sidebar_resize,
                on_bot_context,
                on_chat_context: on_chat_context.clone(),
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
        let main = match self.pane {
            Pane::Chat => self.chat_pane(
                window_width,
                animated_sidebar_w,
                effective_sidebar_w,
                palette,
                window,
                cx,
            ),
            Pane::Plugins | Pane::Settings => self.page(palette),
        };

        let rail_popover = (rail && self.rail_chats_open)
            .then(|| self.active_bot().cloned())
            .flatten()
            .map(|bot| {
                rail_chats_popover(RailPopoverSpec {
                    bot: &bot,
                    chats: &self.chats,
                    selected_chat: self.selected_chat.as_deref(),
                    palette,
                    on_select_chat,
                    on_create_chat,
                    on_chat_context,
                    on_dismiss: Self::handler(cx, |this, _, cx| {
                        this.rail_chats_open = false;
                        cx.notify();
                    }),
                })
                .into_any_element()
            });
        let menu_el = self.context_menu.as_ref().map(|menu| {
            let dismiss = Self::handler(cx, |this, _, cx| {
                this.context_menu = None;
                cx.notify();
            });
            let entity = cx.entity();
            let on_submenu = Rc::new(
                move |sub: Option<SharedString>, _: &mut Window, cx: &mut App| {
                    entity.update(cx, |this, cx| {
                        if let Some(m) = &mut this.context_menu
                            && m.open_submenu != sub
                        {
                            m.open_submenu = sub;
                            cx.notify();
                        }
                    });
                },
            );
            context_menu_overlay(menu, window.viewport_size(), palette, dismiss, on_submenu)
                .into_any_element()
        });
        let confirm_el = self.confirm.clone().map(|spec| {
            let on_close = Self::handler(cx, |this, _, cx| {
                this.confirm = None;
                cx.notify();
            });
            confirm_dialog(&spec, palette, on_close, window, cx).into_any_element()
        });

        div()
            .id("app-window")
            .test_support()
            .key_context("BotWindow")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &ToggleSidebar, window, cx| {
                this.toggle_sidebar(window, cx);
            }))
            .on_action(cx.listener(|this, _: &NewChat, window, cx| {
                this.create_chat(window, cx);
            }))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    this.handle_escape(window, cx);
                }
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
            .relative()
            .size_full()
            .flex()
            .flex_row()
            .bg(rgb(palette.bg_pane))
            .text_color(rgb(palette.text_primary))
            .child(side)
            .child(main)
            .children(rail_popover)
            .children(menu_el)
            .children(self.new_bot.clone())
            .children(self.avatar_editor.clone())
            .children(self.name_prompt.clone())
            .children(confirm_el)
    }
}

fn bind_keys_once(cx: &mut App) {
    let bound = cx.default_global::<KeysBound>();
    if bound.0 {
        return;
    }
    bound.0 = true;
    cx.bind_keys([
        KeyBinding::new("cmd-b", ToggleSidebar, Some("BotWindow")),
        KeyBinding::new("cmd-t", NewChat, Some("BotWindow")),
    ]);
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
        .map_or(Color::Blue, |bot| {
            Color::parse(&bot.look_color).unwrap_or_else(|| Identity::from_name(&bot.profile).color)
        })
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

fn chat_empty(bot: &BotSummary, avatar_t: f32, palette: Palette) -> impl IntoElement {
    let avatar_pose = pose(
        Identity::from_name(&bot.profile),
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
                .child(Avatar::new(avatar_pose, px(tokens::EMPTY_AVATAR_SIZE))),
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

fn link_banner(link: Link, palette: Palette) -> Option<impl IntoElement> {
    let (bg, fg, label) = match link {
        Link::Online => return None,
        Link::Connecting => (
            palette.warn_secondary,
            palette.warn_text,
            "Connecting to Hermes...".to_owned(),
        ),
        Link::Offline => (
            palette.danger_secondary,
            palette.danger_text,
            "Offline. Showing saved messages.".to_owned(),
        ),
        Link::Refused => (
            palette.danger_secondary,
            palette.danger_text,
            format!("Sign-in needed. {REFUSED_ADVICE}"),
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
                    .text_size(px(tokens::FONT_SIZE_XS))
                    .line_height(px(tokens::LINE_HEIGHT_XS))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(fg))
                    .child(label),
            ),
    )
}
