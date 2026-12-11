use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::{
    base::{
        Scrollbar, TextView, TextViewStyle,
        motion::{MotionStatus, Presence, Transition, TransitionState},
    },
    prelude::FluentBuilder as _,
    *,
};
use hermes_avatar::{Color, Identity, still};
use hermes_core::{
    Activity, Question, Row, RowBody, RowId, ToolCall, ToolOutcome, close_open_markdown,
};

use crate::avatar::Avatar;
use crate::icon::{Icon, icon};
use crate::motion::{RoundButton, round_button};
use crate::tokens::{self, Appearance, BotAccent, Palette};

pub type AnswerHandler = Rc<dyn Fn(&str, &str, &mut Window, &mut App)>;

const SECONDS_PER_MINUTE: u64 = 60;
const APPROVAL_LABELS: [(&str, &str); 4] = [
    ("once", "Allow once"),
    ("session", "Allow this session"),
    ("always", "Always allow"),
    ("deny", "Deny"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sender {
    User,
    Assistant,
}

#[derive(Clone, Copy)]
struct BubbleTheme {
    max_w: f32,
    appearance: Appearance,
    bot_color: Color,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stack {
    Single,
    First,
    Middle,
    Last,
}

pub struct Transcript {
    rows: Vec<Row>,
    appearance: Appearance,
    bot_color: Color,
    pane_width: f32,
    list_state: ListState,
    expanded_tools: HashSet<RowId>,
    expanded_reasoning: HashSet<RowId>,
    seen_rows: HashSet<RowId>,
    entering_rows: HashMap<RowId, TransitionState<f32>>,
    pending_enter: HashSet<RowId>,
    chat: usize,
    on_answer: Option<AnswerHandler>,
    working_label: Option<String>,
    avatar_t: f32,
}

impl Transcript {
    pub fn new(
        rows: &[Row],
        appearance: Appearance,
        bot_color: Color,
        cx: &mut Context<Self>,
    ) -> Self {
        let list_state = ListState::new(
            rows.len(),
            ListAlignment::Top,
            px(tokens::TRANSCRIPT_OVERDRAW),
        );
        let weak = cx.weak_entity();
        list_state.set_scroll_handler(move |_, _, cx| {
            let _ = weak.update(cx, |_, cx| cx.notify());
        });
        let seen_rows = rows.iter().map(|row| row.id).collect();
        let this = Self {
            rows: rows.to_vec(),
            appearance,
            bot_color,
            pane_width: tokens::WINDOW_WIDTH - tokens::SIDEBAR_DEFAULT_WIDTH,
            list_state,
            expanded_tools: HashSet::new(),
            expanded_reasoning: HashSet::new(),
            seen_rows,
            entering_rows: HashMap::new(),
            pending_enter: HashSet::new(),
            chat: 0,
            on_answer: None,
            working_label: None,
            avatar_t: 0.0,
        };
        this.list_state.set_follow_mode(FollowMode::Tail);
        this
    }

    pub fn show(&mut self, rows: &[Row], cx: &mut Context<Self>) {
        self.rows = rows.to_vec();
        self.expanded_tools.clear();
        self.expanded_reasoning.clear();
        self.seen_rows = rows.iter().map(|row| row.id).collect();
        self.entering_rows.clear();
        self.pending_enter.clear();
        self.chat += 1;
        self.list_state.reset(self.item_count());
        self.list_state.set_follow_mode(FollowMode::Tail);
        cx.notify();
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
        for row in rows {
            if self.seen_rows.insert(row.id) {
                self.pending_enter.insert(row.id);
            }
        }
        self.rows = rows.to_vec();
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

    pub fn set_bot_color(&mut self, color: Color, cx: &mut Context<Self>) {
        if self.bot_color == color {
            return;
        }
        self.bot_color = color;
        cx.notify();
    }

    pub fn set_pane_width(&mut self, width: f32) {
        if (self.pane_width - width).abs() > 0.5 {
            self.pane_width = width;
            self.list_state.remeasure();
        }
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

    fn scroll_to_bottom(&mut self, cx: &mut Context<Self>) {
        self.list_state.scroll_to_end();
        self.list_state.set_follow_mode(FollowMode::Tail);
        cx.notify();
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

    fn bubble_max_width(&self) -> f32 {
        let content_w = (self.pane_width - tokens::TRANSCRIPT_MIN_PAD_X * 2.0)
            .clamp(0.0, tokens::TRANSCRIPT_MAX_CONTENT_WIDTH);
        (content_w * tokens::BUBBLE_MAX_FRACTION)
            .min(tokens::BUBBLE_MAX_WIDTH)
            .min((content_w - tokens::BUBBLE_TRAY_RESERVE).max(0.0))
    }

    fn render_row(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = tokens::palette(self.appearance);
        let accent = tokens::bot_accent(self.bot_color, self.appearance);
        let max_w = self.bubble_max_width();

        let (body, rise) = if index == self.rows.len() {
            let label = self.working_label.as_deref().unwrap_or("Thinking");
            (
                render_working_row(label, self.avatar_t, palette).into_any_element(),
                0.0,
            )
        } else {
            let row_id = self.rows[index].id;
            let rise = self.sample_row_enter(row_id, window, cx);
            (self.render_body(index, max_w, palette, accent, cx), rise)
        };

        let same_sender = index > 0
            && self.sender_at(index).is_some()
            && self.sender_at(index) == self.sender_at(index - 1);
        let gap = if same_sender {
            tokens::TRANSCRIPT_SAME_SENDER_GAP
        } else {
            tokens::TRANSCRIPT_SAME_SENDER_GAP + tokens::TRANSCRIPT_SENDER_CHANGE_EXTRA
        };

        div()
            .id(("transcript-item", index))
            .relative()
            .w_full()
            .when(index > 0, |d| d.pt(px(gap)))
            .when(rise > 0.0, |d| d.top(px(rise)))
            .child(body)
            .into_any_element()
    }

    fn sample_row_enter(&mut self, row_id: RowId, window: &mut Window, cx: &mut App) -> f32 {
        if self.pending_enter.remove(&row_id) {
            let state = TransitionState::default();
            let _ = state.sample(0.0, Transition::new(Duration::ZERO), window, cx);
            self.entering_rows.insert(row_id, state);
        }
        let Some(state) = self.entering_rows.get(&row_id) else {
            return 0.0;
        };
        let sample = state.sample(
            1.0,
            Transition::new(tokens::DURATION_ROW_ENTER).easing(tokens::EASE_ROW_ENTER),
            window,
            cx,
        );
        if sample.status == MotionStatus::Finished {
            self.entering_rows.remove(&row_id);
            return 0.0;
        }
        tokens::ROW_ENTER_RISE * (1.0 - sample.value.clamp(0.0, 1.0))
    }

    fn sender_at(&self, index: usize) -> Option<Sender> {
        match self.rows.get(index).map(|row| &row.body) {
            Some(RowBody::User { .. }) => Some(Sender::User),
            Some(RowBody::Assistant { .. }) => Some(Sender::Assistant),
            _ => None,
        }
    }

    fn bubble_sender_at(&self, index: usize) -> Option<Sender> {
        match self.rows.get(index).map(|row| &row.body) {
            Some(RowBody::User { text, .. }) if !is_single_emoji(text) => Some(Sender::User),
            Some(RowBody::Assistant { text, .. }) if !is_single_emoji(text) => {
                Some(Sender::Assistant)
            }
            _ => None,
        }
    }

    fn stack(&self, index: usize, sender: Sender) -> Stack {
        let above = index > 0 && self.bubble_sender_at(index - 1) == Some(sender);
        let below = self.bubble_sender_at(index + 1) == Some(sender);
        match (above, below) {
            (false, false) => Stack::Single,
            (false, true) => Stack::First,
            (true, true) => Stack::Middle,
            (true, false) => Stack::Last,
        }
    }

    fn render_body(
        &self,
        index: usize,
        max_w: f32,
        palette: Palette,
        accent: BotAccent,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let row = &self.rows[index];
        let theme = BubbleTheme {
            max_w,
            appearance: self.appearance,
            bot_color: self.bot_color,
        };
        match &row.body {
            RowBody::User { text, .. } => {
                if is_single_emoji(text) {
                    return render_emoji_row("transcript-user", text, true).into_any_element();
                }
                render_user_row(
                    text,
                    self.stack(index, Sender::User),
                    max_w,
                    palette,
                    accent,
                )
                .into_any_element()
            }
            RowBody::Reasoning { text } => {
                let expanded = self.expanded_reasoning.contains(&row.id);
                render_reasoning_row(row.id, index, text, expanded, theme, cx).into_any_element()
            }
            RowBody::Tools { calls } => {
                let expanded = self.expanded_tools.contains(&row.id);
                render_tools_row(row.id, index, calls, expanded, palette, cx).into_any_element()
            }
            RowBody::Assistant {
                text, streaming, ..
            } => {
                if !*streaming && is_single_emoji(text) {
                    return render_emoji_row("transcript-assistant", text, false)
                        .into_any_element();
                }
                let shown = if *streaming {
                    close_open_markdown(text)
                } else {
                    Cow::Borrowed(text.as_str())
                };
                render_assistant_row(text, &shown, self.stack(index, Sender::Assistant), theme)
                    .into_any_element()
            }
            RowBody::Failed { text } => render_failed_row(text, max_w, palette).into_any_element(),
            RowBody::Routine { name, text } => render_delivered_row(
                "transcript-routine",
                icon(
                    Icon::Clock,
                    tokens::ROUTINE_ICON_SIZE,
                    tokens::ROUTINE_ICON_SIZE,
                    rgba(palette.icon_secondary),
                )
                .into_any_element(),
                name,
                text,
                theme,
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
                theme,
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
                max_w,
                self.on_answer.clone(),
                palette,
            )
            .into_any_element(),
            RowBody::Subagent { .. } | RowBody::Checklist { .. } => div().into_any_element(),
        }
    }
}

impl Render for Transcript {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = tokens::palette(self.appearance);
        let pad_x = ((self.pane_width - tokens::TRANSCRIPT_MAX_CONTENT_WIDTH) / 2.0)
            .max(tokens::TRANSCRIPT_MIN_PAD_X);
        let entity = cx.entity();
        let list_element = list(self.list_state.clone(), move |index, window, cx| {
            entity.update(cx, |this, cx| this.render_row(index, window, cx))
        })
        .size_full()
        .px(px(pad_x))
        .pt(px(tokens::TRANSCRIPT_PAD_TOP))
        .pb(px(tokens::TRANSCRIPT_PAD_BOTTOM));

        let scrollbar = Scrollbar::vertical(&self.list_state).styles(|styles| {
            styles
                .track(|track| track.width(px(tokens::SCROLLBAR_TRACK_WIDTH)))
                .thumb(|thumb| {
                    thumb
                        .bg(rgba(palette.border_tertiary))
                        .width(px(tokens::SCROLLBAR_THUMB_WIDTH))
                        .inset(px(tokens::SCROLLBAR_THUMB_INSET))
                        .radius(px(tokens::SCROLLBAR_THUMB_RADIUS))
                })
        });

        let max_y: f32 = self.list_state.max_offset_for_scrollbar().y.into();
        let scroll_y: f32 = (-self.list_state.scroll_px_offset_for_scrollbar().y).into();
        let dist_from_bottom = (max_y - scroll_y).max(0.0);
        let show_scroll_btn =
            !self.list_state.is_following_tail() && dist_from_bottom > tokens::SCROLL_BTN_THRESHOLD;
        let scroll_presence = Presence::new("scroll-to-bottom-presence", show_scroll_btn)
            .transition(Transition::new(tokens::DURATION_SCROLL_BTN).easing(tokens::EASE_SLIDE))
            .sample(window, cx);

        let scroll_btn = scroll_presence.should_render().then(|| {
            let progress = scroll_presence.progress.clamp(0.0, 1.0);
            let rise = tokens::SCROLL_BTN_RISE * (1.0 - progress);
            let target = cx.entity();
            let button = round_button(
                RoundButton {
                    id: "scroll-to-bottom",
                    label: "Scroll to bottom".into(),
                    size: tokens::SCROLL_BTN_SIZE,
                    bg: rgb(palette.bg_elevated).into(),
                    hover_bg: rgb(palette.bg_elevated_hover).into(),
                    border: Some(rgba(palette.border_tertiary).into()),
                    shadows: tokens::inline_shadows(palette),
                    enabled: true,
                },
                icon(
                    Icon::ArrowDown,
                    tokens::SCROLL_BTN_ICON_SIZE,
                    tokens::SCROLL_BTN_ICON_SIZE,
                    rgba(palette.icon_primary),
                ),
                Some(Box::new(move |_, cx| {
                    target.update(cx, |this, cx| this.scroll_to_bottom(cx));
                })),
                window,
                cx,
            );
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(px(tokens::SCROLL_BTN_BOTTOM_INSET - rise))
                .opacity(progress)
                .flex()
                .justify_center()
                .child(button)
        });

        div()
            .id("transcript")
            .test_support()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(
                div()
                    .id(("transcript-chat", self.chat))
                    .size_full()
                    .child(list_element),
            )
            .child(scrollbar)
            .children(scroll_btn)
    }
}

fn bubble_row(align_end: bool, max_w: f32, bubble: impl IntoElement + Styled) -> impl IntoElement {
    div()
        .w_full()
        .flex()
        .flex_row()
        .when(align_end, |d| d.justify_end())
        .child(bubble.min_w_0().max_w(px(max_w)))
}

fn render_emoji_row(id: &'static str, text: &str, align_end: bool) -> impl IntoElement {
    div()
        .w_full()
        .flex()
        .flex_row()
        .when(align_end, |d| d.justify_end())
        .child(
            div()
                .id(id)
                .test_support()
                .role(Role::Group)
                .aria_label(text.trim().to_owned())
                .text_size(px(tokens::FONT_SIZE_EMOJI))
                .line_height(px(tokens::LINE_HEIGHT_EMOJI))
                .child(text.trim().to_owned()),
        )
}

fn stack_radii(stack: Stack) -> (f32, f32) {
    match stack {
        Stack::Single => (tokens::RADIUS_BUBBLE, tokens::RADIUS_BUBBLE),
        Stack::First => (tokens::RADIUS_BUBBLE, tokens::RADIUS_SM),
        Stack::Middle => (tokens::RADIUS_SM, tokens::RADIUS_SM),
        Stack::Last => (tokens::RADIUS_SM, tokens::RADIUS_BUBBLE),
    }
}

fn render_user_row(
    text: &str,
    stack: Stack,
    max_w: f32,
    palette: Palette,
    accent: BotAccent,
) -> impl IntoElement {
    let (top_right, bottom_right) = stack_radii(stack);
    bubble_row(
        true,
        max_w,
        div()
            .id("transcript-user")
            .test_support()
            .role(Role::Group)
            .aria_label(text.to_owned())
            .rounded_tl(px(tokens::RADIUS_BUBBLE))
            .rounded_bl(px(tokens::RADIUS_BUBBLE))
            .rounded_tr(px(top_right))
            .rounded_br(px(bottom_right))
            .bg(rgba(accent.bubble_user))
            .shadow(tokens::bubble_shadows(palette))
            .px(px(tokens::BUBBLE_PAD_X))
            .py(px(tokens::BUBBLE_PAD_Y))
            .text_size(px(tokens::FONT_SIZE_LG))
            .line_height(px(tokens::LINE_HEIGHT_LG))
            .text_color(rgb(palette.text_on_primary))
            .child(text.to_owned()),
    )
}

fn render_assistant_row(
    text: &str,
    shown: &str,
    stack: Stack,
    theme: BubbleTheme,
) -> impl IntoElement {
    let palette = tokens::palette(theme.appearance);
    let (top_left, bottom_left) = stack_radii(stack);
    bubble_row(
        false,
        theme.max_w,
        div()
            .id("transcript-assistant")
            .test_support()
            .role(Role::Group)
            .aria_label(text.to_owned())
            .rounded_tr(px(tokens::RADIUS_BUBBLE))
            .rounded_br(px(tokens::RADIUS_BUBBLE))
            .rounded_tl(px(top_left))
            .rounded_bl(px(bottom_left))
            .bg(rgba(palette.fill_bubble_agent))
            .shadow(tokens::bubble_shadows(palette))
            .px(px(tokens::BUBBLE_PAD_X))
            .py(px(tokens::BUBBLE_PAD_Y))
            .text_size(px(tokens::FONT_SIZE_LG))
            .line_height(px(tokens::LINE_HEIGHT_LG))
            .text_color(rgb(palette.text_primary))
            .child(markdown(shown, theme.appearance, theme.bot_color)),
    )
}

fn render_delivered_row(
    id: &'static str,
    mark: AnyElement,
    sender: &str,
    text: &str,
    theme: BubbleTheme,
) -> impl IntoElement {
    let palette = tokens::palette(theme.appearance);
    div()
        .w_full()
        .flex()
        .flex_col()
        .items_start()
        .gap(px(tokens::TRANSCRIPT_SAME_SENDER_GAP))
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
                .text_size(px(tokens::FONT_SIZE_XS))
                .line_height(px(tokens::LINE_HEIGHT_XS))
                .text_color(rgba(palette.text_secondary))
                .child(mark)
                .child(sender.to_owned()),
        )
        .child(bubble_row(
            false,
            theme.max_w,
            div()
                .id(id)
                .test_support()
                .role(Role::Group)
                .aria_label(text.to_owned())
                .rounded(px(tokens::RADIUS_BUBBLE))
                .bg(rgba(palette.fill_bubble_agent))
                .shadow(tokens::bubble_shadows(palette))
                .px(px(tokens::BUBBLE_PAD_X))
                .py(px(tokens::BUBBLE_PAD_Y))
                .text_size(px(tokens::FONT_SIZE_LG))
                .line_height(px(tokens::LINE_HEIGHT_LG))
                .text_color(rgb(palette.text_primary))
                .child(markdown(text, theme.appearance, theme.bot_color)),
        ))
}

fn render_failed_row(text: &str, max_w: f32, palette: Palette) -> impl IntoElement {
    bubble_row(
        false,
        max_w,
        div()
            .id("transcript-failed")
            .test_support()
            .role(Role::Group)
            .aria_label(text.to_owned())
            .rounded(px(tokens::RADIUS_BUBBLE))
            .border(px(tokens::BORDER_CONTROL))
            .border_color(rgb(palette.danger_primary))
            .px(px(tokens::BUBBLE_PAD_X))
            .py(px(tokens::BUBBLE_PAD_Y))
            .text_size(px(tokens::FONT_SIZE_LG))
            .line_height(px(tokens::LINE_HEIGHT_LG))
            .text_color(rgb(palette.danger_text))
            .child(text.to_owned()),
    )
}

fn render_ask_row(
    prompt_id: &str,
    question: &Question,
    settled: bool,
    max_w: f32,
    on_answer: Option<AnswerHandler>,
    palette: Palette,
) -> impl IntoElement {
    let empty = Vec::new();
    let (title, detail, choices) = match question {
        Question::Approval {
            command,
            description,
            choices,
        } => (description.clone(), Some(command.clone()), choices),
        Question::Clarify {
            question, choices, ..
        } => (question.clone(), None, choices),
        Question::ClarifyBatch { questions, .. } => {
            let first = questions
                .first()
                .map(|q| q.question.clone())
                .unwrap_or_default();
            (first, None, &empty)
        }
        Question::Masked { label, detail, .. } => (label.clone(), Some(detail.clone()), &empty),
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
            .min_w_0()
            .max_w(px(max_w))
            .rounded(px(tokens::RADIUS_BUBBLE))
            .bg(rgb(palette.bg_elevated))
            .border(px(tokens::BORDER_HAIRLINE))
            .border_color(rgba(palette.border_secondary))
            .shadow(tokens::control_shadows(palette))
            .px(px(tokens::ASK_PAD))
            .py(px(tokens::ASK_PAD))
            .flex()
            .flex_col()
            .gap(px(tokens::ASK_GAP))
            .text_size(px(tokens::FONT_SIZE_BASE))
            .line_height(px(tokens::LINE_HEIGHT_BASE))
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(palette.text_primary))
                    .child(title),
            )
            .when_some(detail, |d, command| {
                d.child(
                    div()
                        .id("transcript-ask-command")
                        .test_support()
                        .rounded(px(tokens::RADIUS_MD))
                        .px(px(tokens::FOLD_ROW_PAD_X))
                        .py(px(tokens::FOLD_ROW_PAD_Y))
                        .bg(rgba(palette.bg_secondary))
                        .font_family("Menlo")
                        .text_size(px(tokens::FONT_SIZE_SM))
                        .line_height(px(tokens::LINE_HEIGHT_SM))
                        .text_color(rgb(palette.text_primary))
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
                        .text_size(px(tokens::FONT_SIZE_SM))
                        .line_height(px(tokens::LINE_HEIGHT_SM))
                        .text_color(rgba(palette.text_tertiary))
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
        .text_size(px(tokens::FONT_SIZE_SM))
        .line_height(px(tokens::LINE_HEIGHT_SM))
        .font_weight(FontWeight::MEDIUM)
        .when(primary, |d| {
            d.bg(rgb(palette.bg_primary))
                .text_color(rgb(palette.text_inverted))
        })
        .when(!primary, |d| {
            d.bg(rgba(palette.bg_secondary))
                .text_color(rgb(palette.text_primary))
                .hover(|s| s.bg(rgba(palette.bg_secondary_hover)))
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
    text: &str,
    expanded: bool,
    theme: BubbleTheme,
    cx: &mut Context<Transcript>,
) -> impl IntoElement {
    let palette = tokens::palette(theme.appearance);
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
                .rounded(px(tokens::RADIUS_MD))
                .px(px(tokens::FOLD_ROW_PAD_X))
                .py(px(tokens::FOLD_ROW_PAD_Y))
                .bg(rgba(palette.bg_secondary))
                .hover(|s| s.bg(rgba(palette.bg_secondary_hover)))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(tokens::FOLD_ROW_GAP))
                .text_size(px(tokens::FONT_SIZE_SM))
                .line_height(px(tokens::LINE_HEIGHT_SM))
                .text_color(rgba(palette.text_secondary))
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_reasoning(id, index, cx)))
                .child(indicator)
                .child("Reasoning"),
        )
        .when(expanded, |d| {
            d.child(
                div()
                    .id("transcript-reasoning-body")
                    .test_support()
                    .max_w(px(theme.max_w))
                    .ml(px(tokens::FOLD_DETAIL_INDENT))
                    .rounded(px(tokens::RADIUS_MD))
                    .px(px(tokens::FOLD_ROW_PAD_X))
                    .py(px(tokens::FOLD_ROW_PAD_Y))
                    .border(px(tokens::BORDER_HAIRLINE))
                    .border_color(rgba(palette.border_tertiary))
                    .text_size(px(tokens::FONT_SIZE_SM))
                    .line_height(px(tokens::LINE_HEIGHT_SM))
                    .text_color(rgba(palette.text_secondary))
                    .child(markdown(text, theme.appearance, theme.bot_color)),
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
                .rounded(px(tokens::RADIUS_MD))
                .px(px(tokens::FOLD_ROW_PAD_X))
                .py(px(tokens::FOLD_ROW_PAD_Y))
                .bg(rgba(palette.bg_secondary))
                .hover(|s| s.bg(rgba(palette.bg_secondary_hover)))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(tokens::FOLD_ROW_GAP))
                .text_size(px(tokens::FONT_SIZE_SM))
                .line_height(px(tokens::LINE_HEIGHT_SM))
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_tools(id, index, cx)))
                .child(
                    div()
                        .text_color(rgba(palette.text_tertiary))
                        .child(indicator),
                )
                .child(
                    div()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(palette.text_primary))
                        .child(title),
                )
                .when(!summary.is_empty(), |d| {
                    d.child(div().text_color(rgba(palette.text_tertiary)).child(summary))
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
        ToolOutcome::Running => (palette.accent_primary, "running".to_owned()),
        ToolOutcome::Succeeded { seconds } => (palette.success_primary, format_seconds(seconds)),
        ToolOutcome::Failed { seconds } => (
            palette.danger_primary,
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
        .text_size(px(tokens::FONT_SIZE_SM))
        .line_height(px(tokens::LINE_HEIGHT_SM))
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
                .text_color(rgb(palette.text_primary))
                .child(call.name.clone()),
        )
        .when(!call.context.is_empty(), |d| {
            d.child(
                div()
                    .text_color(rgba(palette.text_secondary))
                    .child(call.context.clone()),
            )
        })
        .child(div().text_color(rgba(palette.text_tertiary)).child(detail))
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
            .bg(rgba(palette.text_tertiary))
            .opacity(opacity)
    });

    div().w_full().flex().flex_row().justify_start().child(
        div()
            .id("transcript-working")
            .test_support()
            .role(Role::Status)
            .aria_label(label.to_owned())
            .rounded_full()
            .bg(rgba(palette.fill_bubble_agent))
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

fn markdown(text: &str, appearance: Appearance, bot_color: Color) -> TextView {
    TextView::markdown("markdown", text.to_owned()).style(text_view_style(appearance, bot_color))
}

fn text_view_style(appearance: Appearance, bot_color: Color) -> TextViewStyle {
    let palette = tokens::palette(appearance);
    let accent = tokens::bot_accent(bot_color, appearance);
    let mut table = StyleRefinement::default().bg(transparent_black());
    table.overflow.x = Some(Overflow::Scroll);
    TextViewStyle::default()
        .with_foreground(rgb(palette.text_primary).into())
        .with_muted_foreground(rgba(palette.text_secondary).into())
        .with_link(rgb(accent.link_text).into())
        .with_selection(rgba(palette.accent_selection).into())
        .with_code_background(rgba(palette.bg_secondary).into())
        .with_inline_code(HighlightStyle::default())
        .with_table(table)
        .with_dark(appearance == Appearance::Dark)
        .with_border(rgba(palette.border_secondary).into())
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

pub(crate) fn is_single_emoji(text: &str) -> bool {
    let chars: Vec<char> = text.trim().chars().collect();
    if chars.is_empty() {
        return false;
    }
    consume_emoji(&chars, 0) == Some(chars.len())
}

fn consume_emoji(chars: &[char], start: usize) -> Option<usize> {
    let mut index = consume_emoji_atom(chars, start)?;
    while index < chars.len() && chars[index] == '\u{200D}' {
        index = consume_emoji_atom(chars, index + 1)?;
    }
    Some(index)
}

fn consume_emoji_atom(chars: &[char], start: usize) -> Option<usize> {
    let &first = chars.get(start)?;
    if matches!(first, '\u{1F1E6}'..='\u{1F1FF}') {
        let &second = chars.get(start + 1)?;
        return matches!(second, '\u{1F1E6}'..='\u{1F1FF}').then_some(start + 2);
    }
    if matches!(first, '0'..='9' | '#' | '*') {
        let mut index = start + 1;
        if chars.get(index) == Some(&'\u{FE0F}') {
            index += 1;
        }
        return (chars.get(index) == Some(&'\u{20E3}')).then_some(index + 1);
    }
    if !is_emoji_base(first) {
        return None;
    }
    let mut index = start + 1;
    while let Some(&ch) = chars.get(index) {
        if matches!(
            ch,
            '\u{FE0F}' | '\u{1F3FB}'..='\u{1F3FF}' | '\u{E0020}'..='\u{E007F}'
        ) {
            index += 1;
        } else {
            break;
        }
    }
    Some(index)
}

fn is_emoji_base(ch: char) -> bool {
    matches!(
        ch,
        '\u{1F300}'..='\u{1FAFF}'
            | '\u{2600}'..='\u{27BF}'
            | '\u{231A}'..='\u{231B}'
            | '\u{23E9}'..='\u{23F3}'
            | '\u{23F8}'..='\u{23FA}'
            | '\u{25AA}'..='\u{25AB}'
            | '\u{25B6}'
            | '\u{25C0}'
            | '\u{25FB}'..='\u{25FE}'
            | '\u{2934}'..='\u{2935}'
            | '\u{2B05}'..='\u{2B07}'
            | '\u{2B1B}'..='\u{2B1C}'
            | '\u{2B50}'
            | '\u{2B55}'
            | '\u{3030}'
            | '\u{303D}'
            | '\u{3297}'
            | '\u{3299}'
            | '\u{00A9}'
            | '\u{00AE}'
            | '\u{203C}'
            | '\u{2049}'
            | '\u{2122}'
            | '\u{2139}'
            | '\u{2194}'..='\u{2199}'
            | '\u{21A9}'..='\u{21AA}'
            | '\u{2328}'
            | '\u{23CF}'
            | '\u{24C2}'
    )
}

#[cfg(test)]
mod tests {
    use super::is_single_emoji;

    #[test]
    fn recognizes_single_emoji_only() {
        assert!(is_single_emoji("🎉"));
        assert!(is_single_emoji(" 👍🏽 "));
        assert!(is_single_emoji("👨‍👩‍👧‍👦"));
        assert!(is_single_emoji("🇺🇸"));
        assert!(is_single_emoji("1️⃣"));
        assert!(!is_single_emoji(""));
        assert!(!is_single_emoji("a"));
        assert!(!is_single_emoji("1"));
        assert!(!is_single_emoji("hi 🎉"));
        assert!(!is_single_emoji("🎉🎉"));
    }
}
