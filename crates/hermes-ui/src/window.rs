use std::cell::RefCell;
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
    Activity, ActivityLine, BotSummary, Creation, Link, Plugin, Routine, Row, RowId, Step,
};

use crate::avatar::Avatar;
use crate::blocks::{OpenFileHandler, OpenUrlHandler};
use crate::composer::{Composer, InterruptHandler};
use crate::form::field_editor_style;
use crate::header::{ChatHeader, chat_header, page_header, panel_header};
use crate::inspector::{DetailsPanel, inspector};
use crate::motion::WindowPrefs;
use crate::new_bot::{CreateBotHandler, NewBot};
use crate::pages::{plugins_page, settings_page};
use crate::sidebar::{
    ClickHandler, FooterRow, SelectBotHandler, Sidebar, activity_to_avatar_state, sidebar,
};
use crate::tokens::{self, Appearance, Palette};
use crate::transcript::{AnswerHandler, ReactHandler, ReplyHandler, Transcript};

actions!(hermes_ui, [ToggleSidebar]);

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
    on_reply: Option<ReplyHandler>,
    reply_quote: Rc<RefCell<Option<String>>>,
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
        let bot_identity = active_bot_identity(&state.bots, state.selected.as_deref());
        let bot_model = active_bot_model(&state.bots, state.selected.as_deref());
        let running = active_activity != Activity::Idle;
        let reply_quote: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
        let send_quote = reply_quote.clone();
        let transcript = cx.new(|cx| {
            let mut transcript = Transcript::new(&state.rows, appearance, bot_color, cx);
            transcript.set_bot_identity(bot_identity, cx);
            transcript.set_activity(&active_activity, cx);
            transcript.set_clock(state.now_unix, state.utc_offset, state.avatar_t, cx);
            transcript
        });
        let composer = cx.new(|cx| {
            let mut composer = Composer::new(
                placeholder,
                appearance,
                move |text, window, cx| {
                    let payload = match send_quote.borrow_mut().take() {
                        Some(quote) => format!("> {quote}\n\n{text}"),
                        None => text,
                    };
                    on_send(payload, window, cx);
                },
                window,
                cx,
            );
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
        let search_changed = cx.subscribe(&search, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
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
            on_reply: None,
            reply_quote,
            _subscriptions: [search_changed, appearance_changed, bounds_changed],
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
        self.transcript
            .update(cx, |transcript, _| transcript.set_on_open_file(handler));
    }

    pub fn set_activity_line(&mut self, line: Option<ActivityLine>, cx: &mut Context<Self>) {
        self.transcript
            .update(cx, |transcript, cx| transcript.set_activity_line(line, cx));
        cx.notify();
    }

    pub fn set_steps(&mut self, steps: Vec<Step>, cx: &mut Context<Self>) {
        self.transcript
            .update(cx, |transcript, cx| transcript.set_steps(steps, cx));
        cx.notify();
    }

    pub fn set_unread_first(&mut self, id: Option<RowId>, cx: &mut Context<Self>) {
        self.transcript
            .update(cx, |transcript, cx| transcript.set_unread_first(id, cx));
        cx.notify();
    }

    pub fn set_reply_quote(&mut self, quote: Option<String>, cx: &mut Context<Self>) {
        *self.reply_quote.borrow_mut() = quote;
        cx.notify();
    }

    fn apply_reply_quote(
        &mut self,
        row_id: RowId,
        quote: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let preview = quote.lines().next().unwrap_or("").trim().to_owned();
        if !preview.is_empty() {
            *self.reply_quote.borrow_mut() = Some(preview);
        }
        self.composer
            .update(cx, |composer, cx| composer.focus(window, cx));
        if let Some(handler) = self.on_reply.clone() {
            handler(row_id, quote, window, cx);
        }
        cx.notify();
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
        self.transcript.update(cx, |transcript, cx| {
            transcript.set_clock(now_unix, utc_offset, avatar_t, cx)
        });
        cx.notify();
    }

    pub fn set_rows(&mut self, rows: &[Row], cx: &mut Context<Self>) {
        let same_chat = self.shown == self.selected;
        self.shown.clone_from(&self.selected);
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
        let Some(on_create) = self.on_create.clone() else {
            return;
        };
        let pending = matches!(self.creation, Creation::Pending { .. });
        let on_close = Self::handler(cx, |this, window, cx| this.close_new_bot(window, cx));
        let on_exited = Self::handler(cx, |this, window, cx| this.finish_close_new_bot(window, cx));
        let appearance = self.appearance;
        self.new_bot = Some(cx.new(|cx| {
            NewBot::new(
                pending, appearance, on_create, on_close, on_exited, window, cx,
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
        let identity = active_bot_identity(&self.bots, self.selected.as_deref());
        let model = active_bot_model(&self.bots, self.selected.as_deref());
        let running = activity != Activity::Idle;
        self.composer.update(cx, |composer, cx| {
            composer.set_running(running, cx);
            composer.set_bot_color(color, cx);
            composer.set_model(model, cx);
        });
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

        let reply_bar = self.reply_quote.borrow().clone().map(|quote| {
            let clear = Self::handler(cx, |this, _, cx| {
                *this.reply_quote.borrow_mut() = None;
                cx.notify();
            });
            render_reply_quote_bar(&quote, palette, clear)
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
            .when(active_bot.is_some(), |d| d.children(reply_bar))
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

        let entity = cx.entity();
        let on_select: SelectBotHandler = Rc::new(move |profile, window, cx| {
            entity.update(cx, |this, cx| this.select(profile, window, cx));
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
        let side = sidebar(
            Sidebar {
                bots: &self.bots,
                selected: self.selected.as_deref().filter(|_| self.pane == Pane::Chat),
                active_footer,
                search: &self.search,
                account: &self.server,
                appearance: self.appearance,
                width: animated_sidebar_w,
                rail,
                now_unix: self.now_unix,
                utc_offset: self.utc_offset,
                avatar_t: self.avatar_t,
                on_select,
                on_new_bot: Self::handler(cx, |this, window, cx| this.new_bot(window, cx)),
                on_toggle_compact: Self::handler(cx, |this, window, cx| {
                    this.toggle_sidebar(window, cx)
                }),
                on_plugins: Self::handler(cx, |this, window, cx| this.show_plugins(window, cx)),
                on_account: Self::handler(cx, |this, _, cx| this.show_settings(cx)),
                on_resize_start: on_sidebar_resize,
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

        div()
            .id("app-window")
            .test_support()
            .key_context("BotWindow")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &ToggleSidebar, window, cx| {
                this.toggle_sidebar(window, cx);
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
            .children(self.new_bot.clone())
    }
}

fn bind_keys_once(cx: &mut App) {
    let bound = cx.default_global::<KeysBound>();
    if bound.0 {
        return;
    }
    bound.0 = true;
    cx.bind_keys([KeyBinding::new("cmd-b", ToggleSidebar, Some("BotWindow"))]);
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
        .map_or(Color::Blue, |bot| Identity::from_name(&bot.profile).color)
}

fn active_bot_identity(bots: &[BotSummary], selected: Option<&str>) -> Identity {
    selected
        .and_then(|profile| bots.iter().find(|bot| bot.profile == profile))
        .map_or_else(
            || Identity::from_name("bot"),
            |bot| Identity::from_name(&bot.profile),
        )
}

fn render_reply_quote_bar(quote: &str, palette: Palette, on_clear: ClickHandler) -> AnyElement {
    div()
        .w_full()
        .px(px(tokens::COMPOSER_GUTTER))
        .pb(px(6.0))
        .flex()
        .flex_row()
        .justify_center()
        .child(
            div()
                .id("composer-reply-quote")
                .test_support()
                .role(Role::Group)
                .aria_label(quote.to_owned())
                .w_full()
                .max_w(px(tokens::COMPOSER_MAX_WIDTH))
                .rounded(px(tokens::RADIUS_ROW))
                .bg(rgba(palette.bg_secondary))
                .border(px(tokens::BORDER_HAIRLINE))
                .border_color(rgba(palette.border_secondary))
                .px(px(12.0))
                .py(px(6.0))
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(tokens::FONT_SIZE_XS))
                        .line_height(px(tokens::LINE_HEIGHT_XS))
                        .text_color(rgba(palette.text_secondary))
                        .child(format!("Replying to: {quote}")),
                )
                .child(
                    div()
                        .id("composer-reply-clear")
                        .test_support()
                        .role(Role::Button)
                        .aria_label("Cancel reply")
                        .cursor_pointer()
                        .text_size(px(tokens::FONT_SIZE_XS))
                        .text_color(rgba(palette.text_tertiary))
                        .on_click(move |_, window, cx| on_clear(window, cx))
                        .child("×"),
                ),
        )
        .into_any_element()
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
