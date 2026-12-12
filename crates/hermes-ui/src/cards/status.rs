use gpui_kit::{prelude::FluentBuilder as _, *};
use hermes_avatar::{Identity, State as AvatarState, pose};
use hermes_core::{ChecklistItem, ChecklistStatus, RowId, SubagentStatus};

use crate::avatar::Avatar;
use crate::cards::{card_row_wrap, card_shell, focus_ring_color, handle_tab_key};
use crate::icon::{Icon, icon};
use crate::tokens::px;
use crate::tokens::{self, Appearance, Palette};

#[derive(IntoElement)]
pub(crate) struct SubagentCard {
    pub row_id: RowId,
    pub marks: crate::blocks::find::Marks,
    pub id: String,
    pub title: String,
    pub status: SubagentStatus,
    pub max_w: f32,
    pub appearance: Appearance,
    pub avatar_t: f32,
}

struct SubagentViewState {
    expanded: bool,
    focus_handle: FocusHandle,
}

impl RenderOnce for SubagentCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = tokens::palette(self.appearance);
        let state = window.use_keyed_state(
            SharedString::from(format!("card-subagent-{:?}", self.row_id)),
            cx,
            |_, cx| SubagentViewState {
                expanded: false,
                focus_handle: cx.focus_handle(),
            },
        );
        let (expanded, focus_handle) = {
            let s = state.read(cx);
            (s.expanded, s.focus_handle.clone())
        };
        let focused = focus_handle.is_focused(window);
        let toggle_focus = focus_handle.tab_stop(true).tab_index(0);
        let display_title = if self.title.trim().is_empty() {
            "Subagent".to_owned()
        } else {
            self.title.clone()
        };
        let (status_label, dot_color, text_color, av_state, shimmer) =
            subagent_visuals(self.status, palette);
        let status_opacity = if shimmer && !cx.reduce_motion() {
            shimmer_opacity(self.avatar_t)
        } else {
            1.0
        };
        let avatar_pose = pose(Identity::from_name(&self.id), av_state, self.avatar_t);
        let chevron = if expanded {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        };
        let click_state = state;

        card_row_wrap(
            card_shell("card-subagent", display_title.clone(), self.max_w, palette)
                .on_key_down(|event: &KeyDownEvent, window, cx| {
                    let _ = handle_tab_key(event, window, cx);
                })
                .child(
                    div()
                        .id("card-subagent-toggle")
                        .test_support()
                        .role(Role::Button)
                        .aria_label(format!("{display_title}, {status_label}"))
                        .aria_expanded(expanded)
                        .track_focus(&toggle_focus)
                        .w_full()
                        .px(px(tokens::CARD_TOGGLE_PAD_X))
                        .py(px(tokens::CARD_TOGGLE_PAD_Y))
                        .rounded(px(tokens::RADIUS_ROW))
                        .when(focused, |d| {
                            d.border(px(tokens::FOCUS_RING_WIDTH))
                                .border_color(rgb(focus_ring_color(self.appearance)))
                        })
                        .cursor_pointer()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(tokens::CARD_GAP))
                        .on_click(move |_, _, cx| {
                            click_state.update(cx, |s, cx| {
                                s.expanded = !s.expanded;
                                cx.notify();
                            });
                        })
                        .child(
                            div()
                                .id("card-subagent-avatar")
                                .test_support()
                                .w(px(tokens::MESSAGE_AVATAR_SIZE))
                                .h(px(tokens::MESSAGE_AVATAR_SIZE))
                                .flex_shrink_0()
                                .child(Avatar::new(avatar_pose, px(tokens::MESSAGE_AVATAR_SIZE))),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .id("card-subagent-title")
                                        .test_support()
                                        .truncate()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(rgb(palette.text_primary))
                                        .child(self.marks.text(&display_title)),
                                )
                                .child(
                                    div()
                                        .id("card-subagent-status")
                                        .test_support()
                                        .role(Role::Status)
                                        .aria_label(status_label)
                                        .opacity(status_opacity)
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(tokens::FOLD_ROW_GAP))
                                        .text_size(px(tokens::FONT_SIZE_XS))
                                        .line_height(px(tokens::LINE_HEIGHT_XS))
                                        .text_color(text_color)
                                        .child(
                                            div()
                                                .w(px(tokens::STATUS_DOT_SIZE))
                                                .h(px(tokens::STATUS_DOT_SIZE))
                                                .rounded_full()
                                                .bg(dot_color),
                                        )
                                        .child(status_label),
                                ),
                        )
                        .child(icon(
                            chevron,
                            tokens::HEADER_CHEVRON_SIZE,
                            tokens::HEADER_CHEVRON_SIZE,
                            rgba(palette.icon_secondary),
                        )),
                )
                .when(expanded, |d| {
                    d.child(
                        div()
                            .id("card-subagent-detail")
                            .test_support()
                            .w_full()
                            .pt(px(tokens::CARD_SECTION_GAP))
                            .border_t(px(tokens::BORDER_HAIRLINE))
                            .border_color(rgba(palette.border_tertiary))
                            .flex()
                            .flex_col()
                            .gap(px(tokens::FOLD_CALL_GAP))
                            .text_size(px(tokens::FONT_SIZE_SM))
                            .line_height(px(tokens::LINE_HEIGHT_SM))
                            .child(
                                div()
                                    .text_color(rgb(palette.text_primary))
                                    .child(display_title),
                            )
                            .child(
                                div()
                                    .text_size(px(tokens::FONT_SIZE_XS))
                                    .line_height(px(tokens::LINE_HEIGHT_XS))
                                    .text_color(rgba(palette.text_tertiary))
                                    .child(format!("ID: {} · {status_label}", self.id)),
                            ),
                    )
                }),
        )
    }
}

#[derive(IntoElement)]
pub(crate) struct ChecklistCard {
    pub revision: u64,
    pub items: Vec<ChecklistItem>,
    pub max_w: f32,
    pub appearance: Appearance,
    pub avatar_t: f32,
}

impl RenderOnce for ChecklistCard {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = tokens::palette(self.appearance);
        let total = self
            .items
            .iter()
            .filter(|item| item.status != ChecklistStatus::Cancelled)
            .count();
        let done = self
            .items
            .iter()
            .filter(|item| item.status == ChecklistStatus::Completed)
            .count();
        let count_text = format!("{done} / {total}");
        let pulse = if cx.reduce_motion() {
            1.0
        } else {
            shimmer_opacity(self.avatar_t)
        };
        let rows = self
            .items
            .iter()
            .enumerate()
            .map(|(idx, item)| render_checklist_item(idx, item, pulse, palette));

        card_row_wrap(
            card_shell(
                "card-checklist",
                format!("Tasks, {count_text}"),
                self.max_w,
                palette,
            )
            .child(
                div()
                    .id("card-checklist-header")
                    .test_support()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(tokens::FONT_SIZE_SM))
                            .line_height(px(tokens::LINE_HEIGHT_SM))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgba(palette.text_secondary))
                            .child("Tasks"),
                    )
                    .child(
                        div()
                            .id("card-checklist-count")
                            .test_support()
                            .role(Role::Status)
                            .aria_label(count_text.clone())
                            .text_size(px(tokens::FONT_SIZE_XS))
                            .line_height(px(tokens::LINE_HEIGHT_XS))
                            .text_color(rgba(palette.text_tertiary))
                            .child(count_text),
                    ),
            )
            .child(
                div()
                    .id(("card-checklist-items", self.revision as usize))
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(tokens::FOLD_CALL_GAP))
                    .children(rows),
            ),
        )
    }
}

fn render_checklist_item(
    idx: usize,
    item: &ChecklistItem,
    pulse: f32,
    palette: Palette,
) -> impl IntoElement {
    let status_word = checklist_status_word(item.status);
    let badge = checklist_badge(item.status, pulse, palette);
    let label = match item.status {
        ChecklistStatus::Pending => div()
            .text_color(rgb(palette.text_primary))
            .child(item.content.clone()),
        ChecklistStatus::InProgress => div()
            .font_weight(FontWeight::MEDIUM)
            .text_color(rgb(palette.text_primary))
            .child(item.content.clone()),
        ChecklistStatus::Completed => div()
            .line_through()
            .text_color(rgba(palette.text_secondary))
            .child(item.content.clone()),
        ChecklistStatus::Cancelled => div()
            .line_through()
            .text_color(rgba(palette.text_tertiary))
            .child(item.content.clone()),
    };

    div()
        .id(("card-checklist-item", idx))
        .test_support()
        .role(Role::ListItem)
        .aria_label(format!("{}, {status_word}", item.content))
        .w_full()
        .min_h(px(tokens::CHECKLIST_ROW_HEIGHT))
        .when(item.parent.is_some(), |d| {
            d.pl(px(tokens::FOLD_DETAIL_INDENT))
        })
        .flex()
        .flex_row()
        .items_center()
        .gap(px(tokens::CARD_SECTION_GAP))
        .text_size(px(tokens::FONT_SIZE_BASE))
        .line_height(px(tokens::LINE_HEIGHT_BASE))
        .child(badge)
        .child(div().flex_1().min_w_0().child(label))
}

fn checklist_badge(status: ChecklistStatus, pulse: f32, palette: Palette) -> AnyElement {
    let size = tokens::CHECKLIST_CHECK_SIZE;
    match status {
        ChecklistStatus::Pending => div()
            .w(px(size))
            .h(px(size))
            .flex_shrink_0()
            .rounded_full()
            .border(px(tokens::BORDER_CONTROL))
            .border_color(rgba(palette.border_primary))
            .into_any_element(),
        ChecklistStatus::InProgress => div()
            .w(px(size))
            .h(px(size))
            .flex_shrink_0()
            .rounded_full()
            .border(px(tokens::BORDER_CONTROL))
            .border_color(rgb(palette.accent_primary))
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .w(px(tokens::STATUS_DOT_SIZE))
                    .h(px(tokens::STATUS_DOT_SIZE))
                    .rounded_full()
                    .bg(rgb(palette.accent_primary))
                    .opacity(pulse),
            )
            .into_any_element(),
        ChecklistStatus::Completed => div()
            .w(px(size))
            .h(px(size))
            .flex_shrink_0()
            .rounded_full()
            .bg(rgb(palette.success_primary))
            .flex()
            .items_center()
            .justify_center()
            .child(icon(
                Icon::Check,
                tokens::CHECKLIST_GLYPH_SIZE,
                tokens::CHECKLIST_GLYPH_SIZE,
                rgb(palette.text_on_primary),
            ))
            .into_any_element(),
        ChecklistStatus::Cancelled => div()
            .w(px(size))
            .h(px(size))
            .flex_shrink_0()
            .rounded_full()
            .bg(rgba(palette.bg_secondary))
            .flex()
            .items_center()
            .justify_center()
            .child(icon(
                Icon::Close,
                tokens::CHECKLIST_CANCEL_GLYPH_SIZE,
                tokens::CHECKLIST_CANCEL_GLYPH_SIZE,
                rgba(palette.icon_tertiary),
            ))
            .into_any_element(),
    }
}

fn checklist_status_word(status: ChecklistStatus) -> &'static str {
    match status {
        ChecklistStatus::Pending => "pending",
        ChecklistStatus::InProgress => "in progress",
        ChecklistStatus::Completed => "done",
        ChecklistStatus::Cancelled => "cancelled",
    }
}

fn subagent_visuals(
    status: SubagentStatus,
    palette: Palette,
) -> (&'static str, Rgba, Rgba, AvatarState, bool) {
    match status {
        SubagentStatus::Queued => (
            "Queued",
            rgba(palette.text_tertiary),
            rgba(palette.text_secondary),
            AvatarState::Thinking,
            true,
        ),
        SubagentStatus::Running => (
            "Running",
            rgb(palette.accent_primary),
            rgba(palette.text_secondary),
            AvatarState::Working,
            true,
        ),
        SubagentStatus::Completed => (
            "Done",
            rgb(palette.success_primary),
            rgb(palette.success_primary),
            AvatarState::Done,
            false,
        ),
        SubagentStatus::Failed => (
            "Failed",
            rgb(palette.danger_primary),
            rgb(palette.danger_text),
            AvatarState::Idle,
            false,
        ),
    }
}

fn shimmer_opacity(t: f32) -> f32 {
    let phase = (t / tokens::SHIMMER_PERIOD_S) * std::f32::consts::TAU;
    let wave = 0.5 + 0.5 * phase.sin();
    tokens::SHIMMER_MIN_OPACITY + (1.0 - tokens::SHIMMER_MIN_OPACITY) * wave
}
