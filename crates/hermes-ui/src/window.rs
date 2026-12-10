use std::rc::Rc;

use gpui_kit::{prelude::FluentBuilder as _, *};
use hermes_avatar::{Identity, pose};
use hermes_core::{Activity, BotSummary, Link, Row};

use crate::avatar::Avatar;
use crate::composer::{Composer, InterruptHandler};
use crate::sidebar::{SelectBotHandler, activity_to_avatar_state, sidebar};
use crate::tokens::{self, Appearance, Palette};
use crate::transcript::{AnswerHandler, Transcript};

const EMPTY_SUBTITLE: &str = "Send a message to start chatting.";

pub struct WindowState {
    pub bots: Vec<BotSummary>,
    pub selected: Option<String>,
    pub rows: Vec<Row>,
    pub link: Link,
    pub appearance: Appearance,
    pub now_unix: i64,
    pub avatar_t: f32,
}

pub struct BotWindow {
    bots: Vec<BotSummary>,
    selected: Option<String>,
    link: Link,
    appearance: Appearance,
    now_unix: i64,
    avatar_t: f32,
    transcript: Entity<Transcript>,
    composer: Entity<Composer>,
    on_select: Option<SelectBotHandler>,
}

impl BotWindow {
    pub fn new(
        state: WindowState,
        on_send: impl Fn(String, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let placeholder = composer_placeholder(&state.bots, state.selected.as_deref());
        let active_activity = active_activity(&state.bots, state.selected.as_deref());
        let running = active_activity != Activity::Idle;
        let transcript = cx.new(|cx| {
            let mut transcript = Transcript::new(&state.rows, state.appearance, cx);
            transcript.set_activity(&active_activity, cx);
            transcript.set_avatar_t(state.avatar_t, cx);
            transcript
        });
        let composer = cx.new(|cx| {
            let mut composer = Composer::new(placeholder, state.appearance, on_send, window, cx);
            composer.set_running(running, cx);
            composer
        });
        Self {
            bots: state.bots,
            selected: state.selected,
            link: state.link,
            appearance: state.appearance,
            now_unix: state.now_unix,
            avatar_t: state.avatar_t,
            transcript,
            composer,
            on_select: None,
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

    pub fn set_bots(&mut self, bots: &[BotSummary], cx: &mut Context<Self>) {
        self.bots = bots.to_vec();
        self.sync_active_activity(cx);
        cx.notify();
    }

    pub fn set_clock(&mut self, now_unix: i64, avatar_t: f32, cx: &mut Context<Self>) {
        self.now_unix = now_unix;
        self.avatar_t = avatar_t;
        self.transcript
            .update(cx, |transcript, cx| transcript.set_avatar_t(avatar_t, cx));
        cx.notify();
    }

    pub fn set_rows(&mut self, rows: &[Row], cx: &mut Context<Self>) {
        self.transcript
            .update(cx, |transcript, cx| transcript.set_rows(rows, cx));
        cx.notify();
    }

    pub fn set_link(&mut self, link: Link, cx: &mut Context<Self>) {
        if self.link == link {
            return;
        }
        self.link = link;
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
        self.sync_active_activity(cx);
        cx.notify();
    }

    pub fn set_appearance(&mut self, appearance: Appearance, cx: &mut Context<Self>) {
        self.appearance = appearance;
        self.transcript.update(cx, |transcript, cx| {
            transcript.set_appearance(appearance, cx)
        });
        self.composer
            .update(cx, |composer, cx| composer.set_appearance(appearance, cx));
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
}

impl Render for BotWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = tokens::palette(self.appearance);
        let entity = cx.entity();
        let external_select = self.on_select.clone();
        let select_handler: SelectBotHandler = Rc::new(move |profile, window, cx| {
            entity.update(cx, |this, cx| {
                this.set_selected(Some(profile.to_owned()), window, cx);
            });
            if let Some(handler) = &external_select {
                handler(profile, window, cx);
            }
        });
        let active_bot = self.active_bot();
        let body = if let Some(bot) = active_bot
            && self.transcript.read(cx).is_empty()
        {
            chat_empty(bot, self.avatar_t, palette).into_any_element()
        } else {
            self.transcript.clone().into_any_element()
        };

        div()
            .id("app-window")
            .test_support()
            .size_full()
            .flex()
            .flex_row()
            .bg(rgb(palette.panel))
            .text_color(rgb(palette.ink))
            .child(sidebar(
                &self.bots,
                self.selected.as_deref(),
                self.appearance,
                self.now_unix,
                self.avatar_t,
                Some(select_handler),
            ))
            .child(
                div()
                    .id("chat-pane")
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .bg(rgb(palette.panel))
                    .child(chat_header(active_bot, self.avatar_t, palette))
                    .when_some(link_banner(self.link, palette), |d, banner| d.child(banner))
                    .child(body)
                    .child(self.composer.clone()),
            )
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

fn chat_header(bot: Option<&BotSummary>, avatar_t: f32, palette: Palette) -> impl IntoElement {
    let identity = bot.map(|bot| {
        let avatar_pose = pose(
            Identity::from_name(&bot.profile),
            activity_to_avatar_state(&bot.activity),
            avatar_t,
        );
        (avatar_pose, bot.name.clone())
    });

    div()
        .id("chat-header")
        .test_support()
        .h(px(tokens::CHAT_HEADER_HEIGHT))
        .w_full()
        .px(px(tokens::CHAT_HEADER_PAD_X))
        .flex_shrink_0()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .bg(rgb(palette.panel))
        .when_some(identity, |d, (avatar_pose, name)| {
            d.child(
                div()
                    .id("chat-header-identity")
                    .test_support()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(tokens::CHAT_HEADER_PILL_GAP))
                    .px(px(tokens::CHAT_HEADER_PILL_PAD_X))
                    .py(px(tokens::CHAT_HEADER_PILL_PAD_Y))
                    .child(
                        div()
                            .id("chat-header-avatar")
                            .test_support()
                            .w(px(tokens::CHAT_HEADER_AVATAR_SIZE))
                            .h(px(tokens::CHAT_HEADER_AVATAR_SIZE))
                            .flex_shrink_0()
                            .child(Avatar::new(
                                avatar_pose,
                                px(tokens::CHAT_HEADER_AVATAR_SIZE),
                            )),
                    )
                    .child(
                        div()
                            .id("chat-header-name")
                            .test_support()
                            .text_size(px(tokens::FONT_SIZE_SUB))
                            .line_height(px(tokens::LINE_HEIGHT_SUB))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(palette.ink))
                            .child(name),
                    ),
            )
        })
        .when(bot.is_none(), |d| {
            let empty_pose = pose(
                Identity::from_name("default"),
                activity_to_avatar_state(&Activity::Idle),
                avatar_t,
            );
            d.child(Avatar::new(empty_pose, px(tokens::CHAT_HEADER_AVATAR_SIZE)))
        })
}

fn link_banner(link: Link, palette: Palette) -> Option<impl IntoElement> {
    let (bg, fg, label) = match link {
        Link::Online => return None,
        Link::Connecting => (
            palette.banner_connecting_bg,
            palette.banner_connecting_ink,
            "Connecting to Hermes...",
        ),
        Link::Offline => (
            palette.banner_offline_bg,
            palette.banner_offline_ink,
            "Offline — showing cached messages",
        ),
    };

    Some(
        div()
            .id("link-banner")
            .test_support()
            .role(Role::Status)
            .aria_label(label)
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
                    .text_size(px(tokens::FONT_SIZE_META))
                    .line_height(px(tokens::LINE_HEIGHT_META))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(fg))
                    .child(label),
            ),
    )
}
