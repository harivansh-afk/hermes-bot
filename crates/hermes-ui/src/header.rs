use gpui_kit::{
    base::motion::{Easing, Transition, transition},
    prelude::FluentBuilder as _,
    *,
};
use hermes_avatar::pose;
use hermes_core::BotSummary;

use crate::avatar::Avatar;
use crate::avatar_editor::bot_identity;
use crate::icon::{Icon, icon};
use crate::sidebar::{ClickHandler, activity_to_avatar_state};
use crate::tokens::px;
use crate::tokens::{self, Appearance, Palette};

pub(crate) struct ChatHeader<'a> {
    pub bot: Option<&'a BotSummary>,
    pub avatar_t: f32,
    pub appearance: Appearance,
    pub palette: Palette,
    pub on_toggle_inspector: ClickHandler,
}

pub(crate) fn chat_header(props: ChatHeader<'_>, window: &mut Window, cx: &mut App) -> AnyElement {
    div()
        .id("chat-header")
        .test_support()
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .pt(px(tokens::HEADER_BLOCK_PAD))
        .flex()
        .flex_row()
        .justify_center()
        .children(props.bot.map(|bot| identity_pill(bot, &props, window, cx)))
        .into_any_element()
}

fn identity_pill(
    bot: &BotSummary,
    props: &ChatHeader<'_>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let palette = props.palette;
    let hovered = window.use_keyed_state("chat-header-pill-hovered", cx, |_, _| false);
    let is_hovered = *hovered.read(cx);
    let bg = transition(
        SharedString::from(format!("chat-header-identity-bg-{:x}", palette.bg_pane)),
        Hsla::from(rgb(if is_hovered {
            palette.bg_elevated_hover
        } else {
            palette.bg_elevated
        })),
        Transition::new(tokens::DURATION_BUTTON_COLOR).easing(Easing::EaseOut),
        window,
        cx,
    );
    let avatar_pose = pose(
        bot_identity(bot),
        activity_to_avatar_state(&bot.activity),
        props.avatar_t,
    );
    let on_toggle = props.on_toggle_inspector.clone();

    div()
        .id("chat-header-identity")
        .test_support()
        .role(Role::Button)
        .aria_label(bot.name.clone())
        .h(px(tokens::HEADER_PILL_HEIGHT))
        .pl(px(tokens::HEADER_PILL_PAD_LEFT))
        .pr(px(tokens::HEADER_PILL_PAD_RIGHT))
        .rounded_full()
        .bg(bg)
        .shadow(tokens::header_pill_shadows(palette))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(tokens::HEADER_PILL_GAP))
        .cursor_pointer()
        .on_hover(move |&now, _, cx| {
            hovered.update(cx, |state, cx| {
                *state = now;
                cx.notify();
            });
        })
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .on_click(move |_, window, cx| on_toggle(window, cx))
        .child(
            div()
                .id("chat-header-avatar")
                .test_support()
                .size(px(tokens::HEADER_AVATAR_SIZE))
                .flex_shrink_0()
                .child(Avatar::themed(
                    avatar_pose,
                    px(tokens::HEADER_AVATAR_SIZE),
                    props.appearance,
                )),
        )
        .child(
            div()
                .id("chat-header-name")
                .test_support()
                .truncate()
                .text_size(px(tokens::HEADER_NAME_FONT_SIZE))
                .line_height(px(tokens::HEADER_NAME_LINE_HEIGHT))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(palette.text_primary))
                .child(bot.name.clone()),
        )
        .when(is_hovered, |d| {
            d.child(
                div()
                    .id("chat-header-chevron")
                    .test_support()
                    .flex()
                    .items_center()
                    .child(icon(
                        Icon::ChevronRight,
                        tokens::HEADER_CHEVRON_SIZE,
                        tokens::HEADER_CHEVRON_SIZE,
                        rgba(palette.icon_secondary),
                    )),
            )
        })
        .into_any_element()
}

pub(crate) fn page_header(name: &'static str, palette: Palette) -> impl IntoElement {
    div()
        .id("page-header")
        .test_support()
        .h(px(tokens::PAGE_HEADER_HEIGHT))
        .w_full()
        .px(px(tokens::PAGE_PAD_X))
        .flex_shrink_0()
        .flex()
        .flex_row()
        .items_center()
        .child(
            div()
                .id("page-header-title")
                .test_support()
                .text_size(px(tokens::FONT_SIZE_BASE))
                .line_height(px(tokens::LINE_HEIGHT_BASE))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(palette.text_primary))
                .child(name),
        )
}
