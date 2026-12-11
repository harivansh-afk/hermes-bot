use gpui_kit::{
    base::{
        RoleOverride,
        input::{InputAccessibility, InputBase, InputEditorStyle, InputState},
        motion::{Easing, Transition, transition},
    },
    prelude::FluentBuilder as _,
    *,
};
use hermes_avatar::Pose;

use crate::avatar::Avatar;
use crate::sidebar::ClickHandler;
use crate::tokens::px;
use crate::tokens::{self, Appearance, Palette};

#[derive(Default, Clone, Copy)]
struct CardButtonState {
    hovered: bool,
    pressed: bool,
}

pub(crate) fn text_field(
    label: &'static str,
    placeholder: &'static str,
    appearance: Appearance,
    window: &mut Window,
    cx: &mut App,
) -> Entity<InputState> {
    cx.new(|cx| {
        let mut state = InputState::new(window, cx).placeholder(placeholder);
        state.set_editor_style(field_editor_style(appearance));
        state.set_accessibility(
            InputAccessibility::new(Some(Role::TextInput))
                .with_label(Some(label.into()))
                .with_placeholder(Some(placeholder.into()))
                .with_value_exposed(true),
        );
        state
    })
}

pub(crate) fn card(palette: Palette) -> Div {
    div()
        .w(px(tokens::CONNECT_CARD_WIDTH))
        .p(px(tokens::CONNECT_CARD_PAD))
        .rounded(px(tokens::RADIUS_OVERLAY))
        .bg(rgb(palette.bg_elevated))
        .border(px(tokens::BORDER_HAIRLINE))
        .border_color(rgba(palette.border_secondary))
        .shadow(tokens::modal_shadows(palette))
        .flex()
        .flex_col()
        .gap(px(tokens::CONNECT_CARD_GAP))
}

pub(crate) fn card_header(
    pose: Pose,
    title: &'static str,
    subtitle: &'static str,
    palette: Palette,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(tokens::CONNECT_HEADER_GAP))
        .child(Avatar::new(pose, px(tokens::CONNECT_AVATAR_SIZE)))
        .child(
            div()
                .text_size(px(tokens::FONT_SIZE_XXL))
                .line_height(px(tokens::LINE_HEIGHT_XXL))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(palette.text_primary))
                .child(title),
        )
        .child(
            div()
                .text_size(px(tokens::FONT_SIZE_SM))
                .line_height(px(tokens::LINE_HEIGHT_SM))
                .text_color(rgba(palette.text_secondary))
                .child(subtitle),
        )
}

pub(crate) fn card_error(id: &'static str, message: String, palette: Palette) -> impl IntoElement {
    div()
        .id(id)
        .test_support()
        .role(Role::Status)
        .aria_label(message.clone())
        .text_size(px(tokens::FONT_SIZE_SM))
        .line_height(px(tokens::LINE_HEIGHT_SM))
        .text_color(rgb(palette.danger_text))
        .child(message)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ButtonKind {
    Primary,
    Quiet,
}

pub(crate) struct CardButton {
    pub id: &'static str,
    pub label: &'static str,
    pub kind: ButtonKind,
    pub enabled: bool,
    pub palette: Palette,
    pub on_click: ClickHandler,
}

pub(crate) fn card_button(spec: CardButton, window: &mut Window, cx: &mut App) -> AnyElement {
    let CardButton {
        id,
        label,
        kind,
        enabled,
        palette,
        on_click,
    } = spec;
    let (base_fill, hover_fill, ink) = match kind {
        ButtonKind::Primary => (
            Hsla::from(rgb(palette.bg_primary)),
            Hsla::from(rgb(palette.bg_primary_hover)),
            rgb(palette.text_inverted),
        ),
        ButtonKind::Quiet => (
            Hsla::from(rgba(palette.bg_secondary)),
            Hsla::from(rgba(palette.bg_secondary_hover)),
            rgb(palette.text_primary),
        ),
    };
    let state = window.use_keyed_state(SharedString::from(format!("{id}-card-btn")), cx, |_, _| {
        CardButtonState::default()
    });
    let snap = *state.read(cx);
    let target_bg = if enabled && snap.hovered {
        hover_fill
    } else {
        base_fill
    };
    let bg_key = SharedString::from(format!("{id}-card-bg-{:x}", palette.bg_pane));
    let bg = transition(
        bg_key,
        target_bg,
        Transition::new(tokens::DURATION_BUTTON_COLOR).easing(Easing::EaseOut),
        window,
        cx,
    );
    let scale = if enabled && snap.pressed && !cx.reduce_motion() {
        tokens::BUTTON_PRESS_SCALE
    } else {
        1.0
    };
    let hover_state = state.clone();
    let down_state = state.clone();
    let up_state = state.clone();
    let out_state = state.clone();
    let move_state = state;

    div()
        .id(id)
        .test_support()
        .role(Role::Button)
        .aria_label(label)
        .flex_1()
        .h(px(tokens::CONNECT_BUTTON_HEIGHT))
        .flex()
        .items_center()
        .justify_center()
        .when(enabled, |d| {
            d.cursor_pointer()
                .on_hover(move |&hovered, _, cx| {
                    hover_state.update(cx, |s, cx| {
                        s.hovered = hovered;
                        if !hovered {
                            s.pressed = false;
                        }
                        cx.notify();
                    });
                })
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    window.prevent_default();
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
                .on_mouse_move(move |event: &MouseMoveEvent, _, cx| {
                    if event.pressed_button.is_none() && move_state.read(cx).pressed {
                        move_state.update(cx, |s, cx| {
                            s.pressed = false;
                            cx.notify();
                        });
                    }
                })
        })
        .when(!enabled, |d| d.opacity(tokens::DISABLED_OPACITY))
        .on_click(move |_, window, cx| on_click(window, cx))
        .child(
            div()
                .w(relative(scale))
                .h(px(tokens::CONNECT_BUTTON_HEIGHT * scale))
                .rounded_full()
                .bg(bg)
                .text_color(ink)
                .text_size(px(tokens::FONT_SIZE_BASE))
                .line_height(px(tokens::LINE_HEIGHT_BASE))
                .font_weight(FontWeight::MEDIUM)
                .flex()
                .items_center()
                .justify_center()
                .child(label),
        )
        .into_any_element()
}

pub(crate) fn labeled_field(
    label: &str,
    id: &'static str,
    state: &Entity<InputState>,
    palette: Palette,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    let focused = state.read(cx).focus_handle(cx).is_focused(window);
    let input_entity = state.clone();

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(tokens::CONNECT_FIELD_GAP))
        .child(
            div()
                .text_size(px(tokens::FONT_SIZE_XS))
                .line_height(px(tokens::LINE_HEIGHT_XS))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgba(palette.text_secondary))
                .child(label.to_owned()),
        )
        .child(
            InputBase::new(id)
                .semantic_owner(state.entity_id())
                .role(RoleOverride::Presentational)
                .focused(focused)
                .flex()
                .items_center()
                .w_full()
                .h(px(tokens::CONNECT_FIELD_HEIGHT))
                .px(px(tokens::CONNECT_FIELD_PAD_X))
                .rounded(px(tokens::RADIUS_MD))
                .bg(rgba(palette.bg_secondary))
                .border(px(tokens::BORDER_HAIRLINE))
                .border_color(rgba(if focused {
                    palette.border_primary
                } else {
                    palette.border_secondary
                }))
                .text_size(px(tokens::FONT_SIZE_BASE))
                .line_height(px(tokens::LINE_HEIGHT_BASE))
                .text_color(rgb(palette.text_primary))
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    let handle = input_entity.read(cx).focus_handle(cx);
                    window.focus(&handle, cx);
                })
                .child(state.clone()),
        )
}

pub(crate) fn field_editor_style(appearance: Appearance) -> InputEditorStyle {
    let palette = tokens::palette(appearance);
    InputEditorStyle {
        foreground: rgb(palette.text_primary).into(),
        muted_foreground: rgba(palette.text_quaternary).into(),
        background: transparent_black(),
        border: rgba(palette.border_secondary).into(),
        selection: rgba(palette.accent_selection).into(),
        caret: rgb(palette.text_primary).into(),
        ..Default::default()
    }
}
