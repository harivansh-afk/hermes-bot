use gpui_kit::{prelude::FluentBuilder as _, *};
use hermes_core::{Inbox, InboxItem};

use super::{DetailsPanel, SectionLink, card, empty_row, row_shell, row_text, section};
use crate::icon::{Icon, icon};
use crate::tokens::{self, px};

pub(super) fn results(props: &DetailsPanel<'_>, inbox: &Inbox) -> impl IntoElement {
    let palette = props.palette;
    let unread = inbox.items.iter().filter(|item| item.unread).count();
    let refresh = props
        .callbacks
        .on_refresh_inbox
        .clone()
        .map(|on_click| SectionLink {
            id: "inbox-refresh",
            label: if unread == 0 {
                "Refresh".into()
            } else {
                format!("{unread} unread · Refresh").into()
            },
            on_click,
        });
    let message = inbox
        .error
        .or_else(|| inbox.items.is_empty().then_some("No results yet"));
    section(
        "inspector-inbox",
        "Routine results",
        refresh,
        palette,
        card(palette)
            .id("inbox-items")
            .max_h(px(tokens::DETAILS_ROW_HEIGHT_TWO_LINE * 3.5))
            .overflow_y_scroll()
            .when_some(message, |d, text| {
                d.child(empty_row("inbox-status", text, palette))
            })
            .children(
                inbox
                    .items
                    .iter()
                    .enumerate()
                    .map(|(i, item)| row(props, i, item)),
            ),
    )
}

fn row(props: &DetailsPanel<'_>, index: usize, item: &InboxItem) -> impl IntoElement {
    let palette = props.palette;
    let profile = props.bot.profile.clone();
    let session = item.session_id.clone();
    let open = props.callbacks.on_open_result.clone();
    let stamp = hermes_blocks::separator_before(
        None,
        item.delivered_at as i64,
        props.clock.0,
        props.clock.1,
    );
    let title = match stamp {
        Some(time) => format!("{} · {time}", item.job_name),
        None => item.job_name.clone(),
    };
    let preview = if item.running {
        "Running · Read only"
    } else {
        &item.preview
    };
    row_shell(true)
        .id(("inbox-result", index))
        .test_support()
        .role(Role::Button)
        .aria_label(format!("{title}, {preview}"))
        .cursor_pointer()
        .hover(|s| s.bg(rgba(palette.bg_hover)))
        .on_click(move |_, window, cx| open(&profile, &session, window, cx))
        .child(row_text(title, Some(preview.to_owned()), palette))
        .when_some(props.callbacks.on_mark_result.clone(), |d, mark| {
            let profile = props.bot.profile.clone();
            let session = item.session_id.clone();
            let unread = item.unread;
            let (action, glyph, color) = if unread {
                ("Mark read", Icon::Eye, rgb(palette.accent_primary))
            } else {
                ("Mark unread", Icon::EyeOff, rgba(palette.icon_secondary))
            };
            d.child(
                div()
                    .id(("inbox-mark", index))
                    .test_support()
                    .role(Role::Button)
                    .aria_label(action)
                    .p(px(tokens::DETAILS_CARD_PAD))
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        mark(&profile, &session, !unread, window, cx);
                    })
                    .child(icon(
                        glyph,
                        tokens::DETAILS_ROW_ICON_SIZE,
                        tokens::DETAILS_ROW_ICON_SIZE,
                        color,
                    )),
            )
        })
}
