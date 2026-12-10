use gpui_kit::*;
use hermes_avatar::{Identity, pose};
use hermes_core::BotSummary;

use crate::avatar::Avatar;
use crate::icon::{Icon, icon};
use crate::sidebar::{ClickHandler, activity_to_avatar_state, icon_button};
use crate::tokens::{self, Palette};

fn bar(
    id: &'static str,
    palette: Palette,
    left: Option<AnyElement>,
    right: Option<AnyElement>,
) -> impl IntoElement {
    div()
        .id(id)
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
        .border_b(px(tokens::HAIRLINE))
        .border_color(rgba(palette.ink_10))
        .child(div().flex().flex_row().items_center().children(left))
        .children(right)
}

fn title(id: &'static str, text: String, palette: Palette) -> impl IntoElement {
    div()
        .id(id)
        .test_support()
        .px(px(tokens::CHAT_HEADER_PILL_PAD_X))
        .py(px(tokens::CHAT_HEADER_PILL_PAD_Y))
        .text_size(px(tokens::FONT_SIZE_SUB))
        .line_height(px(tokens::LINE_HEIGHT_SUB))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgb(palette.ink))
        .child(text)
}

pub(crate) fn chat_header(
    bot: Option<&BotSummary>,
    avatar_t: f32,
    inspector_open: bool,
    palette: Palette,
    on_toggle_inspector: ClickHandler,
) -> impl IntoElement {
    let identity = bot.map(|bot| {
        let avatar_pose = pose(
            Identity::from_name(&bot.profile),
            activity_to_avatar_state(&bot.activity),
            avatar_t,
        );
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
                    .child(bot.name.clone()),
            )
            .into_any_element()
    });
    let toggle = (bot.is_some() && !inspector_open).then(|| {
        icon_button(
            "chat-header-inspector",
            "Show Bot details",
            icon(
                Icon::Monitor,
                tokens::MONITOR_ICON_WIDTH,
                tokens::MONITOR_ICON_HEIGHT,
                rgba(palette.ink_60),
            ),
            palette,
            on_toggle_inspector,
        )
        .into_any_element()
    });
    bar("chat-header", palette, identity, toggle)
}

pub(crate) fn page_header(name: &'static str, palette: Palette) -> impl IntoElement {
    bar(
        "page-header",
        palette,
        Some(title("page-header-title", name.to_owned(), palette).into_any_element()),
        None,
    )
}

pub(crate) fn panel_header(palette: Palette, on_close: ClickHandler) -> impl IntoElement {
    bar(
        "inspector-header",
        palette,
        None,
        Some(
            icon_button(
                "inspector-close",
                "Hide Bot details",
                icon(
                    Icon::Close,
                    tokens::CLOSE_ICON_SIZE,
                    tokens::CLOSE_ICON_SIZE,
                    rgba(palette.ink_60),
                ),
                palette,
                on_close,
            )
            .into_any_element(),
        ),
    )
}
