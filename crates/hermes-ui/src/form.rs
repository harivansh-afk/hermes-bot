use gpui_kit::{
    base::{
        RoleOverride,
        input::{InputAccessibility, InputBase, InputEditorStyle, InputState},
    },
    prelude::FluentBuilder as _,
    *,
};
use hermes_avatar::Pose;

use crate::avatar::Avatar;
use crate::sidebar::ClickHandler;
use crate::tokens::{self, Appearance, Palette};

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
        .rounded(px(tokens::WINDOW_RADIUS))
        .bg(rgb(palette.sidebar))
        .border(px(tokens::SUBTLE_BORDER))
        .border_color(rgba(palette.ink_15))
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
                .text_size(px(tokens::FONT_SIZE_TITLE))
                .line_height(px(tokens::LINE_HEIGHT_TITLE))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(palette.ink))
                .child(title),
        )
        .child(
            div()
                .text_size(px(tokens::FONT_SIZE_SUB))
                .line_height(px(tokens::LINE_HEIGHT_SUB))
                .text_color(rgba(palette.ink_60))
                .child(subtitle),
        )
}

pub(crate) fn card_error(id: &'static str, message: String, palette: Palette) -> impl IntoElement {
    div()
        .id(id)
        .test_support()
        .role(Role::Status)
        .aria_label(message.clone())
        .text_size(px(tokens::FONT_SIZE_SUB))
        .line_height(px(tokens::LINE_HEIGHT_SUB))
        .text_color(rgb(palette.danger))
        .child(message)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ButtonKind {
    Primary,
    Quiet,
}

pub(crate) fn card_button(
    id: &'static str,
    label: &'static str,
    kind: ButtonKind,
    enabled: bool,
    palette: Palette,
    on_click: ClickHandler,
) -> impl IntoElement {
    let (fill, ink) = match kind {
        ButtonKind::Primary => (rgb(palette.primary), rgb(palette.on_primary)),
        ButtonKind::Quiet => (rgba(palette.control_fill), rgb(palette.ink)),
    };
    div()
        .id(id)
        .test_support()
        .role(Role::Button)
        .aria_label(label)
        .flex_1()
        .h(px(tokens::CONNECT_BUTTON_HEIGHT))
        .rounded(px(tokens::SEARCH_RADIUS))
        .bg(fill)
        .text_color(ink)
        .text_size(px(tokens::FONT_SIZE_BODY))
        .line_height(px(tokens::LINE_HEIGHT_BODY))
        .font_weight(FontWeight::MEDIUM)
        .flex()
        .items_center()
        .justify_center()
        .when(enabled, |d| d.cursor_pointer())
        .when(!enabled, |d| d.opacity(tokens::DISABLED_OPACITY))
        .on_click(move |_, window, cx| on_click(window, cx))
        .child(label)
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
                .text_size(px(tokens::FONT_SIZE_META))
                .line_height(px(tokens::LINE_HEIGHT_META))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgba(palette.ink_60))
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
                .rounded(px(tokens::SEARCH_RADIUS))
                .bg(rgba(palette.control_fill))
                .border(px(tokens::SUBTLE_BORDER))
                .border_color(rgba(palette.ink_10))
                .text_size(px(tokens::FONT_SIZE_BODY))
                .line_height(px(tokens::LINE_HEIGHT_BODY))
                .text_color(rgb(palette.ink))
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
        foreground: rgb(palette.ink).into(),
        muted_foreground: rgba(palette.ink_40).into(),
        background: rgba(palette.control_fill).into(),
        border: rgba(palette.ink_10).into(),
        selection: rgba(palette.selection_bg).into(),
        caret: rgb(palette.ink).into(),
        ..Default::default()
    }
}
