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
use crate::motion::{RoundButton, round_button};
use crate::sidebar::{ClickHandler, activity_to_avatar_state, elevated_round_button};
use crate::tokens::px;
use crate::tokens::{self, Appearance, Palette};

#[derive(Default, Clone, Copy)]
struct HoverPress {
    hovered: bool,
    pressed: bool,
}

pub(crate) struct ChatHeader<'a> {
    pub bot: Option<&'a BotSummary>,
    pub avatar_t: f32,
    pub inspector_open: bool,
    pub header_width: f32,
    pub appearance: Appearance,
    pub palette: Palette,
    pub on_toggle_inspector: ClickHandler,
}

pub(crate) fn chat_header(props: ChatHeader<'_>, window: &mut Window, cx: &mut App) -> AnyElement {
    let ChatHeader {
        bot,
        avatar_t,
        inspector_open,
        header_width,
        appearance,
        palette,
        on_toggle_inspector,
    } = props;
    let narrow = header_width < tokens::HEADER_NARROW_BREAKPOINT;
    let pad_x = if narrow {
        tokens::HEADER_INLINE_PAD_NARROW
    } else {
        tokens::HEADER_INLINE_PAD
    };
    let (identity, details_btn) = match bot {
        Some(bot) => (
            Some(identity_capsule(
                bot,
                avatar_t,
                appearance,
                palette,
                on_toggle_inspector.clone(),
                window,
                cx,
            )),
            Some(details_button(
                narrow,
                inspector_open,
                palette,
                on_toggle_inspector,
                window,
                cx,
            )),
        ),
        None => (None, None),
    };

    div()
        .id("chat-header")
        .test_support()
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .px(px(pad_x))
        .py(px(tokens::HEADER_BLOCK_PAD))
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .children(identity)
        .when_some(details_btn, |d, btn| {
            d.child(
                div()
                    .id("chat-header-controls")
                    .test_support()
                    .absolute()
                    .right(px(pad_x))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(tokens::HEADER_BUTTON_GAP))
                    .child(btn),
            )
        })
        .into_any_element()
}

fn identity_capsule(
    bot: &BotSummary,
    avatar_t: f32,
    appearance: Appearance,
    palette: Palette,
    on_toggle: ClickHandler,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let state = window.use_keyed_state("chat-header-pill-state", cx, |_, _| HoverPress::default());
    let snap = *state.read(cx);
    let target_bg = if snap.hovered {
        Hsla::from(rgb(palette.bg_elevated_hover))
    } else {
        Hsla::from(rgb(palette.bg_elevated))
    };
    let bg = transition(
        SharedString::from(format!("chat-header-identity-bg-{:x}", palette.bg_pane)),
        target_bg,
        Transition::new(tokens::DURATION_BUTTON_COLOR).easing(Easing::EaseOut),
        window,
        cx,
    );
    let avatar_pose = pose(
        bot_identity(bot),
        activity_to_avatar_state(&bot.activity),
        avatar_t,
    );
    let hover_state = state.clone();
    let down_state = state.clone();
    let up_state = state.clone();
    let out_state = state;

    div()
        .id("chat-header-identity")
        .test_support()
        .role(Role::Button)
        .aria_label(bot.name.clone())
        .h(px(tokens::HEADER_PILL_HEIGHT))
        .pl(px(tokens::HEADER_PILL_PAD_LEFT))
        .pr(px(tokens::HEADER_PILL_PAD_RIGHT))
        .py(px(tokens::HEADER_PILL_PAD_Y))
        .rounded_full()
        .bg(bg)
        .shadow(tokens::header_pill_shadows(palette))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(tokens::HEADER_PILL_GAP))
        .cursor_pointer()
        .on_hover(move |&hovered, _, cx| {
            hover_state.update(cx, |s, cx| {
                s.hovered = hovered;
                if !hovered {
                    s.pressed = false;
                }
                cx.notify();
            });
        })
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            down_state.update(cx, |s, cx| {
                s.pressed = true;
                cx.notify();
            });
        })
        .on_mouse_up(MouseButton::Left, move |_, _, cx| {
            up_state.update(cx, |s, cx| {
                s.pressed = false;
                cx.notify();
            });
        })
        .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
            out_state.update(cx, |s, cx| {
                s.pressed = false;
                cx.notify();
            });
        })
        .on_click(move |_, window, cx| on_toggle(window, cx))
        .child(
            div()
                .id("chat-header-avatar")
                .test_support()
                .w(px(tokens::HEADER_AVATAR_SIZE))
                .h(px(tokens::HEADER_AVATAR_SIZE))
                .flex_shrink_0()
                .child(Avatar::themed(
                    avatar_pose,
                    px(tokens::HEADER_AVATAR_SIZE),
                    appearance,
                )),
        )
        .child(
            div()
                .id("chat-header-name")
                .test_support()
                .truncate()
                .text_size(px(tokens::FONT_SIZE_BASE))
                .line_height(px(tokens::LINE_HEIGHT_BASE))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(palette.text_primary))
                .child(bot.name.clone()),
        )
        .when(snap.hovered, |d| {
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

fn details_button(
    narrow: bool,
    inspector_open: bool,
    palette: Palette,
    on_toggle: ClickHandler,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let glyph = icon(
        Icon::PanelRight,
        tokens::SIDEBAR_HEADER_ICON_SIZE,
        tokens::SIDEBAR_HEADER_ICON_SIZE,
        rgba(palette.icon_primary),
    );
    let base_bg: Hsla = if inspector_open {
        rgba(palette.bg_active).into()
    } else {
        rgb(palette.bg_elevated).into()
    };
    let hover_bg: Hsla = rgb(palette.bg_elevated_hover).into();

    if narrow {
        return round_button(
            RoundButton {
                id: "chat-header-inspector",
                label: "Show Bot details".into(),
                size: tokens::HEADER_BUTTON_SIZE,
                bg: base_bg,
                hover_bg,
                border: Some(rgba(palette.border_tertiary).into()),
                shadows: tokens::control_shadows(palette),
                enabled: true,
            },
            glyph,
            Some(Box::new(move |window, cx| on_toggle(window, cx))),
            window,
            cx,
        )
        .into_any_element();
    }

    let state = window.use_keyed_state("chat-header-inspector-state", cx, |_, _| {
        HoverPress::default()
    });
    let snap = *state.read(cx);
    let bg = transition(
        SharedString::from(format!("chat-header-inspector-bg-{:x}", palette.bg_pane)),
        if snap.hovered { hover_bg } else { base_bg },
        Transition::new(tokens::DURATION_BUTTON_COLOR).easing(Easing::EaseOut),
        window,
        cx,
    );
    let scale = if snap.pressed && !cx.reduce_motion() {
        tokens::BUTTON_PRESS_SCALE
    } else {
        1.0
    };
    let hover_state = state.clone();
    let down_state = state.clone();
    let up_state = state.clone();
    let out_state = state;

    div()
        .id("chat-header-inspector")
        .test_support()
        .role(Role::Button)
        .aria_label("Show Bot details")
        .h(px(tokens::HEADER_BUTTON_SIZE))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .on_hover(move |&hovered, _, cx| {
            hover_state.update(cx, |s, cx| {
                s.hovered = hovered;
                if !hovered {
                    s.pressed = false;
                }
                cx.notify();
            });
        })
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            down_state.update(cx, |s, cx| {
                s.pressed = true;
                cx.notify();
            });
        })
        .on_mouse_up(MouseButton::Left, move |_, _, cx| {
            up_state.update(cx, |s, cx| {
                s.pressed = false;
                cx.notify();
            });
        })
        .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
            out_state.update(cx, |s, cx| {
                s.pressed = false;
                cx.notify();
            });
        })
        .on_click(move |_, window, cx| on_toggle(window, cx))
        .child(
            div()
                .h(px(tokens::HEADER_BUTTON_SIZE * scale))
                .px(px(tokens::HEADER_BUTTON_PAD_X))
                .rounded_full()
                .bg(bg)
                .border(px(tokens::BORDER_CONTROL))
                .border_color(rgba(palette.border_tertiary))
                .shadow(tokens::control_shadows(palette))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(tokens::HEADER_BUTTON_GAP))
                .child(glyph)
                .child(
                    div()
                        .id("chat-header-inspector-label")
                        .test_support()
                        .text_size(px(tokens::FONT_SIZE_BASE))
                        .line_height(px(tokens::LINE_HEIGHT_BASE))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(palette.text_primary))
                        .child("Details"),
                ),
        )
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

pub(crate) fn panel_header(
    palette: Palette,
    on_close: ClickHandler,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let close_btn = elevated_round_button(
        "inspector-close",
        "Hide Bot details",
        icon(
            Icon::Close,
            tokens::CLOSE_ICON_SIZE,
            tokens::CLOSE_ICON_SIZE,
            rgba(palette.icon_secondary),
        ),
        palette,
        on_close,
        window,
        cx,
    );
    div()
        .id("inspector-header")
        .test_support()
        .h(px(tokens::DETAILS_HEADER_HEIGHT))
        .w_full()
        .px(px(tokens::DETAILS_PAD_X))
        .flex_shrink_0()
        .flex()
        .flex_row()
        .items_center()
        .justify_end()
        .child(close_btn)
        .into_any_element()
}
