use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui_kit::{
    base::{Scrollbar, TextView, TextViewState, TextViewStyle},
    prelude::FluentBuilder as _,
    *,
};
use hermes_avatar::{Identity, still};
use hermes_core::{
    Activity, Question, Row, RowBody, RowId, ToolCall, ToolOutcome, close_open_markdown,
};

use crate::avatar::Avatar;
use crate::icon::{Icon, icon};
use crate::tokens::{self, Appearance, Palette};

pub type AnswerHandler = Rc<dyn Fn(&str, &str, &mut Window, &mut App)>;

const SECONDS_PER_MINUTE: u64 = 60;
const APPROVAL_LABELS: [(&str, &str); 4] = [
    ("once", "Allow once"),
    ("session", "Allow this session"),
    ("always", "Always allow"),
    ("deny", "Deny"),
];

pub struct Transcript {
    rows: Vec<Row>,
    appearance: Appearance,
    list_state: ListState,
    expanded_tools: HashSet<RowId>,
    expanded_reasoning: HashSet<RowId>,
    text_views: HashMap<RowId, Entity<TextViewState>>,
    on_answer: Option<AnswerHandler>,
    working_label: Option<String>,
    avatar_t: f32,
}

impl Transcript {
    pub fn new(rows: &[Row], appearance: Appearance, cx: &mut Context<Self>) -> Self {
        let list_state = ListState::new(
            rows.len(),
            ListAlignment::Top,
            px(tokens::TRANSCRIPT_OVERDRAW),
        )
        .measure_all();
        let mut this = Self {
            rows: rows.to_vec(),
            appearance,
            list_state,
            expanded_tools: HashSet::new(),
            expanded_reasoning: HashSet::new(),
            text_views: HashMap::new(),
            on_answer: None,
            working_label: None,
            avatar_t: 0.0,
        };
        this.sync_text_views(cx);
        this.list_state.set_follow_mode(FollowMode::Tail);
        this
    }

    pub fn set_rows(&mut self, rows: &[Row], cx: &mut Context<Self>) {
        let old_len = self.rows.len();
        let old_count = self.item_count();
        let common = self
            .rows
            .iter()
            .zip(rows)
            .take_while(|(old, new)| old.id == new.id)
            .count();
        let sent = rows.len() > old_len
            && matches!(rows.last().map(|row| &row.body), Some(RowBody::User { .. }));
        self.rows = rows.to_vec();
        self.sync_text_views(cx);
        let new_count = self.item_count();
        if common == old_len && old_count == new_count {
            self.list_state
                .remeasure_items(old_count.saturating_sub(1)..old_count);
        } else {
            self.list_state
                .splice(common..old_count, new_count - common);
        }
        if common == 0 || sent {
            self.list_state.set_follow_mode(FollowMode::Tail);
        }
        cx.notify();
    }

    pub fn set_activity(&mut self, activity: &Activity, cx: &mut Context<Self>) {
        let next = working_label(activity);
        if self.working_label == next {
            return;
        }
        let was_visible = self.working_visible();
        self.working_label = next;
        let now_visible = self.working_visible();
        if was_visible != now_visible {
            let rows = self.rows.len();
            self.list_state.splice(
                rows..rows + usize::from(was_visible),
                usize::from(now_visible),
            );
        }
        cx.notify();
    }

    pub fn set_avatar_t(&mut self, avatar_t: f32, cx: &mut Context<Self>) {
        self.avatar_t = avatar_t;
        if self.working_visible() {
            cx.notify();
        }
    }

    pub fn set_appearance(&mut self, appearance: Appearance, cx: &mut Context<Self>) {
        if self.appearance == appearance {
            return;
        }
        self.appearance = appearance;
        cx.notify();
    }

    pub fn set_on_answer(&mut self, handler: AnswerHandler) {
        self.on_answer = Some(handler);
    }

    pub fn list_state(&self) -> &ListState {
        &self.list_state
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.rows.is_empty() && !self.working_visible()
    }

    fn last_row_streaming(&self) -> bool {
        matches!(
            self.rows.last().map(|row| &row.body),
            Some(RowBody::Assistant {
                streaming: true,
                ..
            })
        )
    }

    fn working_visible(&self) -> bool {
        self.working_label.is_some() && !self.last_row_streaming()
    }

    fn item_count(&self) -> usize {
        self.rows.len() + usize::from(self.working_visible())
    }

    fn sync_text_views(&mut self, cx: &mut Context<Self>) {
        let mut live_ids = HashSet::new();
        for row in &self.rows {
            let text = match &row.body {
                RowBody::Assistant {
                    text,
                    streaming: true,
                    ..
                } => close_open_markdown(text),
                RowBody::Assistant { text, .. }
                | RowBody::Reasoning { text }
                | RowBody::Routine { text, .. }
                | RowBody::Relay { text, .. } => text.into(),
                RowBody::User { .. }
                | RowBody::Tools { .. }
                | RowBody::Failed { .. }
                | RowBody::Ask { .. } => continue,
            };
            live_ids.insert(row.id);
            if let Some(state) = self.text_views.get(&row.id) {
                state.update(cx, |state, cx| state.set_text(&text, cx));
            } else {
                let state = cx.new(|cx| TextViewState::markdown(&text, cx));
                self.text_views.insert(row.id, state);
            }
        }
        self.text_views.retain(|id, _| live_ids.contains(id));
    }

    fn toggle_tools(&mut self, id: RowId, index: usize, cx: &mut Context<Self>) {
        if !self.expanded_tools.remove(&id) {
            self.expanded_tools.insert(id);
        }
        self.list_state.remeasure_items(index..index + 1);
        cx.notify();
    }

    fn toggle_reasoning(&mut self, id: RowId, index: usize, cx: &mut Context<Self>) {
        if !self.expanded_reasoning.remove(&id) {
            self.expanded_reasoning.insert(id);
        }
        self.list_state.remeasure_items(index..index + 1);
        cx.notify();
    }

    fn render_row(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let palette = tokens::palette(self.appearance);
        let body = if index == self.rows.len() {
            let label = self.working_label.as_deref().unwrap_or("Thinking");
            render_working_row(label, self.avatar_t, palette).into_any_element()
        } else {
            self.render_body(index, palette, cx)
        };

        let gap = if self.is_assistant(index) && index > 0 && self.is_assistant(index - 1) {
            tokens::TRANSCRIPT_STACK_GAP
        } else {
            tokens::TRANSCRIPT_ROW_GAP
        };
        div()
            .id(("transcript-item", index))
            .w_full()
            .when(index > 0, |d| d.pt(px(gap)))
            .child(body)
            .into_any_element()
    }

    fn text_view(&self, id: RowId) -> &Entity<TextViewState> {
        self.text_views
            .get(&id)
            .expect("every markdown row has a TextViewState")
    }

    fn is_assistant(&self, index: usize) -> bool {
        matches!(
            self.rows.get(index).map(|row| &row.body),
            Some(RowBody::Assistant { .. })
        )
    }

    fn stack(&self, index: usize) -> Stack {
        let above = index > 0 && self.is_assistant(index - 1);
        let below = self.is_assistant(index + 1);
        match (above, below) {
            (false, false) => Stack::Single,
            (false, true) => Stack::First,
            (true, true) => Stack::Middle,
            (true, false) => Stack::Last,
        }
    }

    fn render_body(&self, index: usize, palette: Palette, cx: &mut Context<Self>) -> AnyElement {
        let row = &self.rows[index];
        match &row.body {
            RowBody::User { text, .. } => render_user_row(text, palette).into_any_element(),
            RowBody::Reasoning { .. } => {
                let expanded = self.expanded_reasoning.contains(&row.id);
                render_reasoning_row(
                    row.id,
                    index,
                    self.text_view(row.id),
                    expanded,
                    self.appearance,
                    cx,
                )
                .into_any_element()
            }
            RowBody::Tools { calls } => {
                let expanded = self.expanded_tools.contains(&row.id);
                render_tools_row(row.id, index, calls, expanded, palette, cx).into_any_element()
            }
            RowBody::Assistant { text, .. } => render_assistant_row(
                text,
                self.text_view(row.id),
                self.stack(index),
                self.appearance,
            )
            .into_any_element(),
            RowBody::Failed { text } => render_failed_row(text, palette).into_any_element(),
            RowBody::Routine { name, text } => render_delivered_row(
                "transcript-routine",
                icon(
                    Icon::Clock,
                    tokens::ROUTINE_ICON_SIZE,
                    tokens::ROUTINE_ICON_SIZE,
                    rgba(palette.ink_60),
                )
                .into_any_element(),
                name,
                text,
                self.text_view(row.id),
                self.appearance,
            )
            .into_any_element(),
            RowBody::Relay { from, text } => render_delivered_row(
                "transcript-relay",
                Avatar::new(
                    still(Identity::from_name(from)),
                    px(tokens::ROUTINE_ICON_SIZE),
                )
                .into_any_element(),
                from,
                text,
                self.text_view(row.id),
                self.appearance,
            )
            .into_any_element(),
            RowBody::Ask {
                prompt_id,
                question,
                settled,
                ..
            } => render_ask_row(
                prompt_id,
                question,
                *settled,
                self.on_answer.clone(),
                palette,
            )
            .into_any_element(),
        }
    }
}

impl Render for Transcript {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = tokens::palette(self.appearance);
        let entity = cx.entity();
        let list_element = list(self.list_state.clone(), move |index, _window, cx| {
            entity.update(cx, |this, cx| this.render_row(index, cx))
        })
        .size_full()
        .px(px(tokens::TRANSCRIPT_PAD_X))
        .pt(px(tokens::TRANSCRIPT_PAD_TOP))
        .pb(px(tokens::TRANSCRIPT_PAD_BOTTOM));

        let scrollbar = Scrollbar::vertical(&self.list_state).styles(|styles| {
            styles
                .track(|track| track.width(px(tokens::SCROLLBAR_TRACK_WIDTH)))
                .thumb(|thumb| {
                    thumb
                        .bg(rgba(palette.scrollbar_thumb))
                        .width(px(tokens::SCROLLBAR_THUMB_WIDTH))
                        .inset(px(tokens::SCROLLBAR_THUMB_INSET))
                        .radius(px(tokens::SCROLLBAR_THUMB_RADIUS))
                })
        });

        div()
            .id("transcript")
            .test_support()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(list_element)
            .child(scrollbar)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stack {
    Single,
    First,
    Middle,
    Last,
}

fn bubble_row(align_end: bool, bubble: impl IntoElement) -> impl IntoElement {
    div()
        .w_full()
        .flex()
        .flex_row()
        .when(align_end, |d| d.justify_end())
        .child(
            div()
                .max_w(relative(tokens::BUBBLE_MAX_FRACTION))
                .flex()
                .flex_row()
                .when(align_end, |d| d.justify_end())
                .child(bubble),
        )
}

fn render_user_row(text: &str, palette: Palette) -> impl IntoElement {
    let radius = if text.contains('\n') {
        tokens::BUBBLE_RADIUS
    } else {
        tokens::BUBBLE_RADIUS_SINGLE
    };
    bubble_row(
        true,
        div()
            .id("transcript-user")
            .test_support()
            .role(Role::Group)
            .aria_label(text.to_owned())
            .max_w(px(tokens::BUBBLE_MAX_WIDTH))
            .rounded(px(radius))
            .bg(rgb(palette.bubble_user))
            .px(px(tokens::BUBBLE_PAD_X))
            .py(px(tokens::BUBBLE_PAD_Y))
            .text_size(px(tokens::FONT_SIZE_BODY))
            .line_height(px(tokens::LINE_HEIGHT_BODY))
            .text_color(rgb(palette.on_bubble))
            .child(text.to_owned()),
    )
}

fn render_assistant_row(
    text: &str,
    state: &Entity<TextViewState>,
    stack: Stack,
    appearance: Appearance,
) -> impl IntoElement {
    let palette = tokens::palette(appearance);
    let (top_left, bottom_left) = match stack {
        Stack::Single => (tokens::BUBBLE_RADIUS, tokens::BUBBLE_RADIUS),
        Stack::First => (tokens::BUBBLE_RADIUS, tokens::BUBBLE_RADIUS_STACKED),
        Stack::Middle => (tokens::BUBBLE_RADIUS_STACKED, tokens::BUBBLE_RADIUS_STACKED),
        Stack::Last => (tokens::BUBBLE_RADIUS_STACKED, tokens::BUBBLE_RADIUS),
    };
    bubble_row(
        false,
        div()
            .id("transcript-assistant")
            .test_support()
            .role(Role::Group)
            .aria_label(text.to_owned())
            .max_w(px(tokens::BUBBLE_MAX_WIDTH))
            .rounded_tr(px(tokens::BUBBLE_RADIUS))
            .rounded_br(px(tokens::BUBBLE_RADIUS))
            .rounded_tl(px(top_left))
            .rounded_bl(px(bottom_left))
            .bg(rgb(palette.bubble_bot))
            .px(px(tokens::BUBBLE_PAD_X))
            .py(px(tokens::BUBBLE_PAD_Y))
            .text_size(px(tokens::FONT_SIZE_BODY))
            .line_height(px(tokens::LINE_HEIGHT_BODY))
            .text_color(rgb(palette.ink))
            .child(TextView::new(state).style(text_view_style(appearance))),
    )
}

fn render_delivered_row(
    id: &'static str,
    mark: AnyElement,
    sender: &str,
    text: &str,
    state: &Entity<TextViewState>,
    appearance: Appearance,
) -> impl IntoElement {
    let palette = tokens::palette(appearance);
    div()
        .w_full()
        .flex()
        .flex_col()
        .items_start()
        .gap(px(tokens::TRANSCRIPT_STACK_GAP))
        .child(
            div()
                .id("transcript-sender")
                .test_support()
                .role(Role::Label)
                .aria_label(sender.to_owned())
                .px(px(tokens::DELIVERED_CAPTION_PAD_X))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(tokens::DELIVERED_CAPTION_GAP))
                .text_size(px(tokens::FONT_SIZE_META))
                .line_height(px(tokens::LINE_HEIGHT_META))
                .text_color(rgba(palette.ink_60))
                .child(mark)
                .child(sender.to_owned()),
        )
        .child(bubble_row(
            false,
            div()
                .id(id)
                .test_support()
                .role(Role::Group)
                .aria_label(text.to_owned())
                .max_w(px(tokens::BUBBLE_MAX_WIDTH))
                .rounded(px(tokens::BUBBLE_RADIUS))
                .bg(rgb(palette.bubble_bot))
                .px(px(tokens::BUBBLE_PAD_X))
                .py(px(tokens::BUBBLE_PAD_Y))
                .text_size(px(tokens::FONT_SIZE_BODY))
                .line_height(px(tokens::LINE_HEIGHT_BODY))
                .text_color(rgb(palette.ink))
                .child(TextView::new(state).style(text_view_style(appearance))),
        ))
}

fn render_failed_row(text: &str, palette: Palette) -> impl IntoElement {
    div().w_full().flex().flex_row().justify_start().child(
        div()
            .id("transcript-failed")
            .test_support()
            .role(Role::Group)
            .aria_label(text.to_owned())
            .max_w(px(tokens::BUBBLE_MAX_WIDTH))
            .rounded(px(tokens::BUBBLE_RADIUS))
            .border(px(tokens::HAIRLINE))
            .border_color(rgb(palette.danger))
            .px(px(tokens::BUBBLE_PAD_X))
            .py(px(tokens::BUBBLE_PAD_Y))
            .text_size(px(tokens::FONT_SIZE_BODY))
            .line_height(px(tokens::LINE_HEIGHT_BODY))
            .text_color(rgb(palette.danger))
            .child(text.to_owned()),
    )
}

fn render_ask_row(
    prompt_id: &str,
    question: &Question,
    settled: bool,
    on_answer: Option<AnswerHandler>,
    palette: Palette,
) -> impl IntoElement {
    let (title, detail, choices) = match question {
        Question::Approval {
            command,
            description,
            choices,
        } => (description.clone(), Some(command.clone()), choices),
        Question::Clarify {
            question, choices, ..
        } => (question.clone(), None, choices),
    };
    let is_approval = matches!(question, Question::Approval { .. });
    let buttons = choices.iter().enumerate().map(|(index, choice)| {
        let label = if is_approval {
            approval_label(choice)
        } else {
            choice.as_str()
        };
        ask_choice(prompt_id, choice, label, index, on_answer.clone(), palette)
    });

    div().w_full().flex().flex_row().justify_start().child(
        div()
            .id("transcript-ask")
            .test_support()
            .role(Role::Group)
            .aria_label(title.clone())
            .max_w(px(tokens::BUBBLE_MAX_WIDTH))
            .rounded(px(tokens::BUBBLE_RADIUS))
            .bg(rgb(palette.card))
            .border(px(tokens::SUBTLE_BORDER))
            .border_color(rgba(palette.ink_15))
            .px(px(tokens::ASK_PAD))
            .py(px(tokens::ASK_PAD))
            .flex()
            .flex_col()
            .gap(px(tokens::ASK_GAP))
            .text_size(px(tokens::FONT_SIZE_BODY))
            .line_height(px(tokens::LINE_HEIGHT_BODY))
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(palette.ink))
                    .child(title),
            )
            .when_some(detail, |d, command| {
                d.child(
                    div()
                        .id("transcript-ask-command")
                        .test_support()
                        .rounded(px(tokens::FOLD_ROW_RADIUS))
                        .px(px(tokens::FOLD_ROW_PAD_X))
                        .py(px(tokens::FOLD_ROW_PAD_Y))
                        .bg(rgba(palette.control_fill))
                        .font_family("Menlo")
                        .text_size(px(tokens::FONT_SIZE_SUB))
                        .line_height(px(tokens::LINE_HEIGHT_SUB))
                        .text_color(rgb(palette.ink))
                        .child(command),
                )
            })
            .when(!settled, |d| {
                d.child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(tokens::ASK_CHOICE_GAP))
                        .children(buttons),
                )
            })
            .when(settled, |d| {
                d.child(
                    div()
                        .id("transcript-ask-settled")
                        .test_support()
                        .text_size(px(tokens::FONT_SIZE_SUB))
                        .line_height(px(tokens::LINE_HEIGHT_SUB))
                        .text_color(rgba(palette.ink_40))
                        .child("Answered"),
                )
            }),
    )
}

fn ask_choice(
    prompt_id: &str,
    choice: &str,
    label: &str,
    index: usize,
    on_answer: Option<AnswerHandler>,
    palette: Palette,
) -> impl IntoElement {
    let primary = index == 0;
    let prompt_id = prompt_id.to_owned();
    let choice = choice.to_owned();
    div()
        .id(("transcript-ask-choice", index))
        .test_support()
        .role(Role::Button)
        .aria_label(label.to_owned())
        .cursor_pointer()
        .rounded_full()
        .px(px(tokens::ASK_CHOICE_PAD_X))
        .py(px(tokens::ASK_CHOICE_PAD_Y))
        .text_size(px(tokens::FONT_SIZE_SUB))
        .line_height(px(tokens::LINE_HEIGHT_SUB))
        .font_weight(FontWeight::MEDIUM)
        .when(primary, |d| {
            d.bg(rgb(palette.primary))
                .text_color(rgb(palette.on_primary))
        })
        .when(!primary, |d| {
            d.bg(rgba(palette.control_fill))
                .text_color(rgb(palette.ink))
                .hover(|s| s.bg(rgba(palette.hover)))
        })
        .when_some(on_answer, |d, handler| {
            d.on_click(move |_, window, cx| handler(&prompt_id, &choice, window, cx))
        })
        .child(label.to_owned())
}

fn approval_label(choice: &str) -> &str {
    APPROVAL_LABELS
        .iter()
        .find(|(key, _)| *key == choice)
        .map_or(choice, |(_, label)| label)
}

fn render_reasoning_row(
    id: RowId,
    index: usize,
    state: &Entity<TextViewState>,
    expanded: bool,
    appearance: Appearance,
    cx: &mut Context<Transcript>,
) -> impl IntoElement {
    let palette = tokens::palette(appearance);
    let indicator = if expanded { "▾" } else { "▸" };
    div()
        .w_full()
        .flex()
        .flex_col()
        .items_start()
        .gap(px(tokens::FOLD_ROW_GAP))
        .child(
            div()
                .id("transcript-reasoning")
                .test_support()
                .role(Role::Button)
                .aria_label("Reasoning")
                .aria_expanded(expanded)
                .cursor_pointer()
                .rounded(px(tokens::FOLD_ROW_RADIUS))
                .px(px(tokens::FOLD_ROW_PAD_X))
                .py(px(tokens::FOLD_ROW_PAD_Y))
                .bg(rgba(palette.control_fill))
                .hover(|s| s.bg(rgba(palette.hover)))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(tokens::FOLD_ROW_GAP))
                .text_size(px(tokens::FONT_SIZE_SUB))
                .line_height(px(tokens::LINE_HEIGHT_SUB))
                .text_color(rgba(palette.ink_60))
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_reasoning(id, index, cx)))
                .child(indicator)
                .child("Reasoning"),
        )
        .when(expanded, |d| {
            d.child(
                div()
                    .id("transcript-reasoning-body")
                    .test_support()
                    .max_w(px(tokens::BUBBLE_MAX_WIDTH))
                    .ml(px(tokens::FOLD_DETAIL_INDENT))
                    .rounded(px(tokens::FOLD_ROW_RADIUS))
                    .px(px(tokens::FOLD_ROW_PAD_X))
                    .py(px(tokens::FOLD_ROW_PAD_Y))
                    .border(px(tokens::SUBTLE_BORDER))
                    .border_color(rgba(palette.ink_10))
                    .text_size(px(tokens::FONT_SIZE_SUB))
                    .line_height(px(tokens::LINE_HEIGHT_SUB))
                    .text_color(rgba(palette.ink_60))
                    .child(TextView::new(state).style(text_view_style(appearance))),
            )
        })
}

fn render_tools_row(
    id: RowId,
    index: usize,
    calls: &[ToolCall],
    expanded: bool,
    palette: Palette,
    cx: &mut Context<Transcript>,
) -> impl IntoElement {
    let title = tools_title(calls);
    let summary = tools_summary(calls);
    let indicator = if expanded { "▾" } else { "▸" };
    let expanded_calls = expanded.then(|| {
        calls
            .iter()
            .map(|call| render_tool_call(call, palette))
            .collect::<Vec<_>>()
    });

    div()
        .w_full()
        .flex()
        .flex_col()
        .items_start()
        .gap(px(tokens::FOLD_ROW_GAP))
        .child(
            div()
                .id("transcript-tools")
                .test_support()
                .role(Role::Button)
                .aria_label(title.clone())
                .aria_expanded(expanded)
                .cursor_pointer()
                .rounded(px(tokens::FOLD_ROW_RADIUS))
                .px(px(tokens::FOLD_ROW_PAD_X))
                .py(px(tokens::FOLD_ROW_PAD_Y))
                .bg(rgba(palette.control_fill))
                .hover(|s| s.bg(rgba(palette.hover)))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(tokens::FOLD_ROW_GAP))
                .text_size(px(tokens::FONT_SIZE_SUB))
                .line_height(px(tokens::LINE_HEIGHT_SUB))
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_tools(id, index, cx)))
                .child(div().text_color(rgba(palette.ink_40)).child(indicator))
                .child(
                    div()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(palette.ink))
                        .child(title),
                )
                .when(!summary.is_empty(), |d| {
                    d.child(div().text_color(rgba(palette.ink_40)).child(summary))
                }),
        )
        .when_some(expanded_calls, |d, items| {
            d.child(
                div()
                    .id("transcript-tools-list")
                    .test_support()
                    .ml(px(tokens::FOLD_DETAIL_INDENT))
                    .flex()
                    .flex_col()
                    .gap(px(tokens::FOLD_CALL_GAP))
                    .children(items),
            )
        })
}

fn render_tool_call(call: &ToolCall, palette: Palette) -> impl IntoElement {
    let (dot_color, detail) = match call.outcome {
        ToolOutcome::Running => (palette.brand, "running".to_owned()),
        ToolOutcome::Succeeded { seconds } => (palette.success, format_seconds(seconds)),
        ToolOutcome::Failed { seconds } => (
            palette.danger,
            format!("failed · {}", format_seconds(seconds)),
        ),
    };
    div()
        .id("transcript-tool-call")
        .test_support()
        .role(Role::ListItem)
        .aria_label(call.name.clone())
        .flex()
        .flex_row()
        .items_center()
        .gap(px(tokens::FOLD_ROW_GAP))
        .text_size(px(tokens::FONT_SIZE_SUB))
        .line_height(px(tokens::LINE_HEIGHT_SUB))
        .child(
            div()
                .w(px(tokens::STATUS_DOT_SIZE))
                .h(px(tokens::STATUS_DOT_SIZE))
                .rounded_full()
                .flex_shrink_0()
                .bg(rgb(dot_color)),
        )
        .child(
            div()
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(palette.ink))
                .child(call.name.clone()),
        )
        .when(!call.context.is_empty(), |d| {
            d.child(
                div()
                    .text_color(rgba(palette.ink_60))
                    .child(call.context.clone()),
            )
        })
        .child(div().text_color(rgba(palette.ink_40)).child(detail))
}

fn tools_title(calls: &[ToolCall]) -> String {
    match calls.last() {
        Some(call) => call.name.clone(),
        None => "Tools".to_owned(),
    }
}

fn tools_summary(calls: &[ToolCall]) -> String {
    if calls.is_empty() {
        return String::new();
    }
    if calls
        .iter()
        .any(|call| matches!(call.outcome, ToolOutcome::Running))
    {
        return "Running".to_owned();
    }
    let total: f64 = calls
        .iter()
        .map(|call| match call.outcome {
            ToolOutcome::Running => 0.0,
            ToolOutcome::Succeeded { seconds } | ToolOutcome::Failed { seconds } => seconds,
        })
        .sum();
    if total == 0.0 {
        return String::new();
    }
    format!("Worked for {}", format_seconds(total))
}

fn format_seconds(seconds: f64) -> String {
    let whole = seconds.round().max(0.0) as u64;
    if whole >= SECONDS_PER_MINUTE {
        let mins = whole / SECONDS_PER_MINUTE;
        let rem = whole % SECONDS_PER_MINUTE;
        return format!("{mins}m {rem}s");
    }
    if seconds < 1.0 && seconds > 0.0 {
        return format!("{:.0}ms", seconds * 1000.0);
    }
    format!("{whole}s")
}

fn working_label(activity: &Activity) -> Option<String> {
    match activity {
        Activity::Thinking { status } => Some(non_empty_or_thinking(status)),
        Activity::Working { tool } => Some(non_empty_or_thinking(tool)),
        Activity::Idle | Activity::Streaming | Activity::Blocked => None,
    }
}

fn non_empty_or_thinking(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        "Thinking".to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn working_dot_wave(avatar_t: f32, index: usize) -> f32 {
    let shifted = avatar_t - (index as f32) * tokens::WORKING_DOT_STAGGER_S;
    let phase = shifted.rem_euclid(tokens::WORKING_DOT_PERIOD_S) / tokens::WORKING_DOT_PERIOD_S;
    if phase < tokens::WORKING_DOT_PEAK_FRAC {
        smoothstep(phase / tokens::WORKING_DOT_PEAK_FRAC)
    } else if phase < tokens::WORKING_DOT_REST_FRAC {
        let span = tokens::WORKING_DOT_REST_FRAC - tokens::WORKING_DOT_PEAK_FRAC;
        1.0 - smoothstep((phase - tokens::WORKING_DOT_PEAK_FRAC) / span)
    } else {
        0.0
    }
}

fn smoothstep(t: f32) -> f32 {
    let u = t.clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
}

fn render_working_row(label: &str, avatar_t: f32, palette: Palette) -> impl IntoElement {
    let dots = (0..tokens::WORKING_DOT_COUNT).map(|index| {
        let wave = working_dot_wave(avatar_t, index);
        let opacity =
            tokens::WORKING_DOT_MIN_OPACITY + (1.0 - tokens::WORKING_DOT_MIN_OPACITY) * wave;
        let lift = tokens::WORKING_DOT_LIFT * wave;
        div()
            .relative()
            .top(px(-lift))
            .w(px(tokens::WORKING_DOT_SIZE))
            .h(px(tokens::WORKING_DOT_SIZE))
            .rounded_full()
            .bg(rgb(palette.primary))
            .opacity(opacity)
    });

    div().w_full().flex().flex_row().justify_start().child(
        div()
            .id("transcript-working")
            .test_support()
            .role(Role::Status)
            .aria_label(label.to_owned())
            .rounded_full()
            .bg(rgba(palette.working_pill_bg))
            .px(px(tokens::WORKING_PILL_PAD_X))
            .py(px(tokens::WORKING_PILL_PAD_Y))
            .child(
                div()
                    .h(px(tokens::WORKING_DOTS_ROW_HEIGHT))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(tokens::WORKING_DOT_GAP))
                    .children(dots),
            ),
    )
}

fn text_view_style(appearance: Appearance) -> TextViewStyle {
    let palette = tokens::palette(appearance);
    TextViewStyle::default()
        .with_foreground(rgb(palette.ink).into())
        .with_muted_foreground(rgba(palette.ink_60).into())
        .with_link(rgb(palette.brand).into())
        .with_selection(rgba(palette.selection_bg).into())
        .with_code_background(rgba(palette.control_fill).into())
        .with_inline_code(HighlightStyle::default())
        .with_table(StyleRefinement::default().bg(transparent_black()))
        .with_dark(appearance == Appearance::Dark)
        .with_border(rgba(palette.ink_15).into())
        .with_paragraph_gap(rems(tokens::MARKDOWN_PARAGRAPH_GAP_REMS))
        .with_heading(|level| {
            let smallest = tokens::MARKDOWN_HEADINGS.len();
            let (size, line_height) =
                tokens::MARKDOWN_HEADINGS[usize::from(level).clamp(1, smallest) - 1];
            StyleRefinement::default()
                .text_size(px(size))
                .line_height(px(line_height))
                .font_weight(FontWeight::SEMIBOLD)
        })
}
