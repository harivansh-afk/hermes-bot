use gpui_kit::{prelude::FluentBuilder as _, *};
use hermes_core::{Link, Plugin};

use crate::sidebar::ClickHandler;
use crate::tokens::{self, Palette};

fn page_body(id: &'static str, content: impl IntoElement) -> impl IntoElement {
    div()
        .id(id)
        .test_support()
        .flex_1()
        .min_h_0()
        .w_full()
        .overflow_y_scroll()
        .px(px(tokens::PAGE_PAD_X))
        .py(px(tokens::PAGE_PAD_Y))
        .flex()
        .flex_col()
        .items_center()
        .child(content)
}

fn group(palette: Palette) -> Div {
    div()
        .w_full()
        .max_w(px(tokens::PAGE_MAX_WIDTH))
        .rounded(px(tokens::PAGE_GROUP_RADIUS))
        .bg(rgb(palette.sidebar))
        .border(px(tokens::SUBTLE_BORDER))
        .border_color(rgba(palette.ink_10))
        .flex()
        .flex_col()
}

fn group_row(first: bool, palette: Palette) -> Div {
    div()
        .w_full()
        .min_h(px(tokens::PAGE_ROW_HEIGHT))
        .px(px(tokens::PAGE_ROW_PAD_X))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(tokens::PAGE_ROW_GAP))
        .text_size(px(tokens::FONT_SIZE_BODY))
        .line_height(px(tokens::LINE_HEIGHT_BODY))
        .when(!first, |d| {
            d.border_t(px(tokens::HAIRLINE))
                .border_color(rgba(palette.ink_10))
        })
}

fn value(id: &'static str, text: String, palette: Palette) -> impl IntoElement {
    div()
        .id(id)
        .test_support()
        .role(Role::Label)
        .aria_label(text.clone())
        .min_w_0()
        .truncate()
        .text_color(rgba(palette.ink_60))
        .child(text)
}

pub(crate) fn settings_page(
    server: &str,
    link: Link,
    palette: Palette,
    on_sign_out: Option<ClickHandler>,
) -> impl IntoElement {
    let status = match link {
        Link::Online => "Connected",
        Link::Connecting => "Connecting",
        Link::Offline => "Offline",
        Link::Refused => "Sign-in needed",
    };
    page_body(
        "settings-page",
        group(palette)
            .child(group_row(true, palette).child("Server").child(value(
                "settings-server",
                server.to_owned(),
                palette,
            )))
            .child(group_row(false, palette).child("Status").child(value(
                "settings-status",
                status.to_owned(),
                palette,
            )))
            .when_some(on_sign_out, |d, sign_out| {
                d.child(
                    group_row(false, palette).child(
                        div()
                            .id("settings-sign-out")
                            .test_support()
                            .role(Role::Button)
                            .aria_label("Sign out")
                            .cursor_pointer()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(palette.danger))
                            .on_click(move |_, window, cx| sign_out(window, cx))
                            .child("Sign out"),
                    ),
                )
            }),
    )
}

fn note(id: &'static str, text: &'static str, palette: Palette) -> impl IntoElement {
    div()
        .id(id)
        .test_support()
        .role(Role::Status)
        .aria_label(text)
        .w_full()
        .max_w(px(tokens::PAGE_MAX_WIDTH))
        .text_size(px(tokens::FONT_SIZE_SUB))
        .line_height(px(tokens::LINE_HEIGHT_SUB))
        .text_color(rgba(palette.ink_60))
        .child(text)
}

pub(crate) fn plugins_page(
    plugins: Option<&[Plugin]>,
    link: Link,
    palette: Palette,
) -> impl IntoElement {
    let content = match (plugins, link) {
        (Some([]), _) => {
            note("plugins-empty", "No plugins are installed.", palette).into_any_element()
        }
        (Some(plugins), _) => group(palette)
            .children(
                plugins
                    .iter()
                    .enumerate()
                    .map(|(index, plugin)| plugin_row(index, plugin, palette)),
            )
            .into_any_element(),
        (None, Link::Online) => div().into_any_element(),
        (None, Link::Connecting | Link::Offline | Link::Refused) => note(
            "plugins-offline",
            "Plugins appear when Hermes is connected.",
            palette,
        )
        .into_any_element(),
    };
    page_body("plugins-page", content)
}

fn plugin_row(index: usize, plugin: &Plugin, palette: Palette) -> impl IntoElement {
    let state = if plugin.enabled { "On" } else { "Off" };
    group_row(index == 0, palette)
        .id(("plugin-row", index))
        .test_support()
        .role(Role::ListItem)
        .aria_label(format!("{}, {state}", plugin.name))
        .child(
            div()
                .min_w_0()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(tokens::PAGE_ROW_GAP))
                .child(div().truncate().child(plugin.name.clone()))
                .child(
                    div()
                        .flex_shrink_0()
                        .text_size(px(tokens::FONT_SIZE_META))
                        .line_height(px(tokens::LINE_HEIGHT_META))
                        .text_color(rgba(palette.ink_40))
                        .child(plugin.version.clone()),
                ),
        )
        .child(
            div()
                .flex_shrink_0()
                .text_color(rgba(if plugin.enabled {
                    palette.ink_60
                } else {
                    palette.ink_40
                }))
                .child(state),
        )
}
