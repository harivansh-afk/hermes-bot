use gpui_kit::{
    base::{
        RoleOverride,
        input::{InputBase, InputEditorStyle, InputState},
    },
    *,
};

use crate::tokens::{self, Appearance, Palette};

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
