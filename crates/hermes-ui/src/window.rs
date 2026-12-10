use std::rc::Rc;

use gpui_kit::{
    base::input::{InputAccessibility, InputEvent, InputState},
    prelude::FluentBuilder as _,
    *,
};
use hermes_avatar::{Identity, pose};
use hermes_core::{Activity, BotSummary, Creation, Link, Plugin, Routine, Row};

use crate::avatar::Avatar;
use crate::composer::{Composer, InterruptHandler};
use crate::form::field_editor_style;
use crate::header::{chat_header, page_header, panel_header};
use crate::inspector::inspector;
use crate::new_bot::{CreateBotHandler, NewBot};
use crate::pages::{plugins_page, settings_page};
use crate::sidebar::{
    ClickHandler, FooterRow, SelectBotHandler, Sidebar, activity_to_avatar_state, sidebar,
};
use crate::tokens::{self, Appearance, Palette};
use crate::transcript::{AnswerHandler, Transcript};

const EMPTY_SUBTITLE: &str = "Send a message to start chatting.";
const SEARCH_PLACEHOLDER: &str = "Search";
const REFUSED: &str = "The session token is missing or was refused.";
const REFUSED_ADVICE: &str = "Sign out in Settings and sign in again.";

pub struct WindowState {
    pub bots: Vec<BotSummary>,
    pub selected: Option<String>,
    pub rows: Vec<Row>,
    pub link: Link,
    pub server: String,
    pub now_unix: i64,
    pub utc_offset: i64,
    pub avatar_t: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pane {
    Chat,
    Plugins,
    Settings,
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
    inspector_open: bool,
    routines: Option<Vec<Routine>>,
    plugins: Option<Vec<Plugin>>,
    creation: Creation,
    new_bot: Option<Entity<NewBot>>,
    transcript: Entity<Transcript>,
    composer: Entity<Composer>,
    search: Entity<InputState>,
    on_select: Option<SelectBotHandler>,
    on_create: Option<CreateBotHandler>,
    on_inspect: Option<ClickHandler>,
    on_plugins: Option<ClickHandler>,
    on_sign_out: Option<ClickHandler>,
    _subscriptions: [Subscription; 2],
}

impl BotWindow {
    pub fn new(
        state: WindowState,
        on_send: impl Fn(String, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let appearance = Appearance::from(window.appearance());
        let placeholder = composer_placeholder(&state.bots, state.selected.as_deref());
        let active_activity = active_activity(&state.bots, state.selected.as_deref());
        let running = active_activity != Activity::Idle;
        let transcript = cx.new(|cx| {
            let mut transcript = Transcript::new(&state.rows, appearance);
            transcript.set_activity(&active_activity, cx);
            transcript.set_avatar_t(state.avatar_t, cx);
            transcript
        });
        let composer = cx.new(|cx| {
            let mut composer = Composer::new(placeholder, appearance, on_send, window, cx);
            composer.set_running(running, cx);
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
        let search_changed = cx.subscribe(&search, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        let appearance_changed = cx.observe_window_appearance(window, |this, window, cx| {
            this.set_appearance(window.appearance().into(), cx);
        });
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
            inspector_open: false,
            routines: None,
            plugins: None,
            creation: Creation::Idle,
            new_bot: None,
            transcript,
            composer,
            search,
            on_select: None,
            on_create: None,
            on_inspect: None,
            on_plugins: None,
            on_sign_out: None,
            _subscriptions: [search_changed, appearance_changed],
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

    pub fn set_bots(&mut self, bots: &[BotSummary], cx: &mut Context<Self>) {
        self.bots = bots.to_vec();
        self.sync_active_activity(cx);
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
        let appearance = self.appearance;
        self.new_bot =
            Some(cx.new(|cx| NewBot::new(pending, appearance, on_create, on_close, window, cx)));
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
        self.sync_active_activity(cx);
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

    fn sync_active_activity(&mut self, cx: &mut Context<Self>) {
        let activity = active_activity(&self.bots, self.selected.as_deref());
        let running = activity != Activity::Idle;
        self.composer
            .update(cx, |composer, cx| composer.set_running(running, cx));
        self.transcript
            .update(cx, |transcript, cx| transcript.set_activity(&activity, cx));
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

    fn chat_pane(&self, palette: Palette, cx: &mut Context<Self>) -> AnyElement {
        let active_bot = self.active_bot();
        let body = match active_bot {
            Some(bot) if self.transcript.read(cx).is_empty() => {
                chat_empty(bot, self.avatar_t, palette).into_any_element()
            }
            Some(_) => self.transcript.clone().into_any_element(),
            None => no_bot(self.link, &self.server, palette).into_any_element(),
        };
        let toggle = Self::handler(cx, |this, window, cx| this.toggle_inspector(window, cx));

        div()
            .id("chat-pane")
            .test_support()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_row()
            .bg(rgb(palette.panel))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(chat_header(
                        active_bot,
                        self.avatar_t,
                        self.inspector_open,
                        palette,
                        toggle.clone(),
                    ))
                    .when_some(link_banner(self.link, palette), |d, banner| d.child(banner))
                    .child(body)
                    .when(active_bot.is_some(), |d| d.child(self.composer.clone())),
            )
            .when_some(active_bot.filter(|_| self.inspector_open), |d, bot| {
                d.child(inspector(
                    bot,
                    self.routines.as_deref(),
                    self.avatar_t,
                    palette,
                    panel_header(palette, toggle),
                ))
            })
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
            .bg(rgb(palette.panel))
            .child(page_header(name, palette))
            .child(body)
            .into_any_element()
    }
}

impl Render for BotWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = tokens::palette(self.appearance);
        let entity = cx.entity();
        let on_select: SelectBotHandler = Rc::new(move |profile, window, cx| {
            entity.update(cx, |this, cx| this.select(profile, window, cx));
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
                now_unix: self.now_unix,
                utc_offset: self.utc_offset,
                avatar_t: self.avatar_t,
                on_select,
                on_new_bot: Self::handler(cx, |this, window, cx| this.new_bot(window, cx)),
                on_plugins: Self::handler(cx, |this, window, cx| this.show_plugins(window, cx)),
                on_account: Self::handler(cx, |this, _, cx| this.show_settings(cx)),
            },
            window,
            cx,
        )
        .into_any_element();
        let main = match self.pane {
            Pane::Chat => self.chat_pane(palette, cx),
            Pane::Plugins | Pane::Settings => self.page(palette),
        };

        div()
            .id("app-window")
            .test_support()
            .relative()
            .size_full()
            .flex()
            .flex_row()
            .bg(rgb(palette.panel))
            .text_color(rgb(palette.ink))
            .child(side)
            .child(main)
            .children(self.new_bot.clone())
    }
}

fn active_activity(bots: &[BotSummary], selected: Option<&str>) -> Activity {
    selected
        .and_then(|profile| bots.iter().find(|bot| bot.profile == profile))
        .map_or(Activity::Idle, |bot| bot.activity.clone())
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
                        .text_size(px(tokens::FONT_SIZE_TITLE))
                        .line_height(px(tokens::LINE_HEIGHT_TITLE))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(palette.ink))
                        .child(bot.name.clone()),
                )
                .child(
                    div()
                        .id("chat-empty-subtitle")
                        .test_support()
                        .text_size(px(tokens::FONT_SIZE_BODY))
                        .line_height(px(tokens::LINE_HEIGHT_BODY))
                        .text_color(rgba(palette.ink_60))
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
                .text_size(px(tokens::FONT_SIZE_BODY))
                .line_height(px(tokens::LINE_HEIGHT_BODY))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(palette.ink))
                .child(headline),
        )
        .child(
            div()
                .text_size(px(tokens::FONT_SIZE_SUB))
                .line_height(px(tokens::LINE_HEIGHT_SUB))
                .text_color(rgba(palette.ink_60))
                .child(detail),
        )
}

fn link_banner(link: Link, palette: Palette) -> Option<impl IntoElement> {
    let (bg, fg, label) = match link {
        Link::Online => return None,
        Link::Connecting => (
            palette.banner_connecting_bg,
            palette.banner_connecting_ink,
            "Connecting to Hermes...".to_owned(),
        ),
        Link::Offline => (
            palette.banner_offline_bg,
            palette.banner_offline_ink,
            "Offline. Showing saved messages.".to_owned(),
        ),
        Link::Refused => (
            palette.banner_offline_bg,
            palette.banner_offline_ink,
            format!("Sign-in needed. {REFUSED_ADVICE}"),
        ),
    };

    Some(
        div()
            .id("link-banner")
            .test_support()
            .role(Role::Status)
            .aria_label(label.clone())
            .h(px(tokens::BANNER_HEIGHT))
            .w_full()
            .px(px(tokens::BANNER_PAD_X))
            .flex_shrink_0()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(tokens::BANNER_GAP))
            .bg(rgb(bg))
            .border_b(px(tokens::SUBTLE_BORDER))
            .border_color(rgba(palette.ink_10))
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
                    .text_size(px(tokens::FONT_SIZE_META))
                    .line_height(px(tokens::LINE_HEIGHT_META))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(fg))
                    .child(label),
            ),
    )
}
