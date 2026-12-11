use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::{
    base::{
        Scrollbar,
        motion::{MotionStatus, Presence, Transition, TransitionState},
    },
    prelude::FluentBuilder as _,
    *,
};
use hermes_avatar::{AvatarRig, Color, Identity, State as AvatarState, still};
use hermes_blocks::{
    AgentComm, AgentCommGroup, Block, BlockKind, BubbleChrome, CollapsedRow, CommDirection,
    Corners, RoutineAction, RoutineChange, RowKind as BlockRowKind, Sender as BlockSender,
    SystemEntry, collapse_system_rows, emoji_only, group_bubbles, separator_before, split,
};
use hermes_core::{
    Activity, ActivityLine, Question, Reaction, ReactionTarget, Row, RowBody, RowId, Step,
    close_open_markdown, plain_text,
};

use crate::avatar::Avatar;
use crate::blocks::{
    self, BlockRenderContext, CodeKey, MermaidCache, MermaidEntry, OpenFileHandler, OpenUrlHandler,
};
use crate::icon::{Icon, icon};
use crate::motion::{RoundButton, round_button};
use crate::steps;
use crate::tokens::{self, Appearance, BotAccent, Palette};

pub type AnswerHandler = Rc<dyn Fn(&str, &str, &mut Window, &mut App)>;
pub type ReactHandler = Rc<dyn Fn(ReactionTarget, Option<String>, &mut Window, &mut App)>;
pub type ReplyHandler = Rc<dyn Fn(RowId, String, &mut Window, &mut App)>;

const QUICK_REACTIONS: [&str; 6] = ["👍", "👎", "❤️", "😂", "🎉", "👀"];
const COPY_FLASH_DURATION: Duration = Duration::from_millis(2000);
const APPROVAL_LABELS: [(&str, &str); 4] = [
    ("once", "Allow once"),
    ("session", "Allow this session"),
    ("always", "Always allow"),
    ("deny", "Deny"),
];

#[derive(Clone, PartialEq, Eq)]
enum ItemKey {
    Date(String),
    Unread,
    Message(RowId),
    Relay(RowId),
    Routine(RowId),
    Activity,
}

enum DisplayItem {
    DateSeparator(String),
    UnreadDivider,
    Message {
        row_idx: usize,
        chrome: BubbleChrome,
    },
    RelayGroup {
        group: AgentCommGroup,
        row_indices: Vec<usize>,
        chrome: BubbleChrome,
    },
    RoutineGroup {
        changes: Vec<RoutineChange>,
        row_indices: Vec<usize>,
        chrome: BubbleChrome,
    },
    Activity,
}

struct MessageChrome<'a> {
    row_id: RowId,
    index: usize,
    align_end: bool,
    markdown: &'a str,
    reactions: &'a [Reaction],
    bubble: AnyElement,
    above: Option<AnyElement>,
    palette: Palette,
}

struct SystemPill<'a> {
    id: &'static str,
    prefix: &'a str,
    sender_label: &'a str,
    mark: AnyElement,
    expanded: bool,
    palette: Palette,
}

struct ContextMenu {
    row_id: RowId,
    position: Point<Pixels>,
    markdown: String,
}

#[derive(Clone, Copy)]
struct RowRenderArgs {
    index: usize,
    corners: Corners,
    max_w: f32,
    palette: Palette,
    accent: BotAccent,
}

#[derive(Clone, Copy)]
struct BubbleTheme {
    max_w: f32,
    appearance: Appearance,
}

pub struct Transcript {
    rows: Vec<Row>,
    items: Vec<DisplayItem>,
    appearance: Appearance,
    bot_color: Color,
    bot_identity: Identity,
    pane_width: f32,
    now_unix: i64,
    utc_offset: i64,
    list_state: ListState,
    seen_rows: HashSet<RowId>,
    entering_rows: HashMap<RowId, TransitionState<f32>>,
    pending_enter: HashSet<RowId>,
    chat: usize,
    on_answer: Option<AnswerHandler>,
    on_react: Option<ReactHandler>,
    on_reply: Option<ReplyHandler>,
    on_open_url: Option<OpenUrlHandler>,
    on_open_file: Option<OpenFileHandler>,
    activity: Activity,
    activity_line: Option<ActivityLine>,
    steps: Vec<Step>,
    steps_open: bool,
    expanded_steps: HashSet<usize>,
    activity_rig: Rc<RefCell<AvatarRig>>,
    activity_avatar: Option<AnyView>,
    avatar_t: f32,
    unread_first: Option<RowId>,
    expanded_system: HashSet<RowId>,
    expanded_code: HashSet<CodeKey>,
    copied_code: Option<CodeKey>,
    hovered_row: Option<RowId>,
    react_picker_row: Option<RowId>,
    context_menu: Option<ContextMenu>,
    mermaid_cache: MermaidCache,
    mermaid_modal: Option<(u64, String)>,
    pane_origin: Rc<RefCell<Point<Pixels>>>,
}

impl Transcript {
    pub fn new(
        rows: &[Row],
        appearance: Appearance,
        bot_color: Color,
        cx: &mut Context<Self>,
    ) -> Self {
        let filtered = filter_step_rows(rows);
        let list_state = ListState::new(0, ListAlignment::Top, px(tokens::TRANSCRIPT_OVERDRAW));
        let weak = cx.weak_entity();
        list_state.set_scroll_handler(move |_, _, cx| {
            let _ = weak.update(cx, |_, cx| cx.notify());
        });
        let seen_rows = filtered.iter().map(|row| row.id).collect();
        let bot_identity = Identity {
            color: bot_color,
            ..Identity::from_name("bot")
        };
        let mut rig = AvatarRig::new(bot_identity);
        rig.set_state(AvatarState::Thinking);
        let mut this = Self {
            rows: filtered,
            items: Vec::new(),
            appearance,
            bot_color,
            bot_identity,
            pane_width: tokens::WINDOW_WIDTH - tokens::SIDEBAR_DEFAULT_WIDTH,
            now_unix: 0,
            utc_offset: 0,
            list_state,
            seen_rows,
            entering_rows: HashMap::new(),
            pending_enter: HashSet::new(),
            chat: 0,
            on_answer: None,
            on_react: None,
            on_reply: None,
            on_open_url: None,
            on_open_file: None,
            activity: Activity::Idle,
            activity_line: None,
            steps: Vec::new(),
            steps_open: false,
            expanded_steps: HashSet::new(),
            activity_rig: Rc::new(RefCell::new(rig)),
            activity_avatar: None,
            avatar_t: 0.0,
            unread_first: None,
            expanded_system: HashSet::new(),
            expanded_code: HashSet::new(),
            copied_code: None,
            hovered_row: None,
            react_picker_row: None,
            context_menu: None,
            mermaid_cache: MermaidCache::default(),
            mermaid_modal: None,
            pane_origin: Rc::new(RefCell::new(Point::default())),
        };
        this.items = build_display_items(
            &this.rows,
            this.now_unix,
            this.utc_offset,
            this.unread_first,
            this.activity_visible(),
        );
        this.list_state.reset(this.items.len());
        this.list_state.set_follow_mode(FollowMode::Tail);
        this
    }

    pub fn show(&mut self, rows: &[Row], cx: &mut Context<Self>) {
        self.rows = filter_step_rows(rows);
        self.seen_rows = self.rows.iter().map(|row| row.id).collect();
        self.entering_rows.clear();
        self.pending_enter.clear();
        self.steps_open = false;
        self.expanded_steps.clear();
        self.expanded_system.clear();
        self.expanded_code.clear();
        self.copied_code = None;
        self.hovered_row = None;
        self.react_picker_row = None;
        self.context_menu = None;
        self.mermaid_modal = None;
        self.chat += 1;
        self.items = build_display_items(
            &self.rows,
            self.now_unix,
            self.utc_offset,
            self.unread_first,
            self.activity_visible(),
        );
        self.list_state.reset(self.items.len());
        self.list_state.set_follow_mode(FollowMode::Tail);
        cx.notify();
    }

    pub fn set_rows(&mut self, rows: &[Row], cx: &mut Context<Self>) {
        let filtered = filter_step_rows(rows);
        let old_len = self.rows.len();
        let sent = filtered.len() > old_len
            && matches!(
                filtered.last().map(|row| &row.body),
                Some(RowBody::User { .. })
            );
        for row in &filtered {
            if self.seen_rows.insert(row.id) {
                self.pending_enter.insert(row.id);
            }
        }
        let common_rows = self
            .rows
            .iter()
            .zip(&filtered)
            .take_while(|(old, new)| old.id == new.id)
            .count();
        self.rows = filtered;
        self.sync_items();
        if common_rows == 0 || sent {
            self.list_state.set_follow_mode(FollowMode::Tail);
        }
        cx.notify();
    }

    pub fn set_activity(&mut self, activity: &Activity, cx: &mut Context<Self>) {
        if &self.activity == activity {
            return;
        }
        self.activity = activity.clone();
        self.activity_rig
            .borrow_mut()
            .set_state(avatar_state_for_activity(&self.activity));
        self.sync_items();
        cx.notify();
    }

    pub fn set_activity_line(&mut self, line: Option<ActivityLine>, cx: &mut Context<Self>) {
        if self.activity_line == line {
            return;
        }
        self.activity_line = line;
        self.sync_items();
        cx.notify();
    }

    pub fn set_steps(&mut self, steps: Vec<Step>, cx: &mut Context<Self>) {
        if self.steps == steps {
            return;
        }
        self.steps = steps;
        if self.steps_open {
            self.remeasure_activity_item();
        }
        cx.notify();
    }

    pub fn set_clock(
        &mut self,
        now_unix: i64,
        utc_offset: i64,
        avatar_t: f32,
        cx: &mut Context<Self>,
    ) {
        let date_changed = self.now_unix / 60 != now_unix / 60 || self.utc_offset != utc_offset;
        self.now_unix = now_unix;
        self.utc_offset = utc_offset;
        self.avatar_t = avatar_t;
        if date_changed {
            self.sync_items();
            cx.notify();
        } else if self.activity_visible() {
            cx.notify();
        }
    }

    pub fn set_avatar_t(&mut self, avatar_t: f32, cx: &mut Context<Self>) {
        self.avatar_t = avatar_t;
        if self.activity_visible() {
            cx.notify();
        }
    }

    pub fn set_unread_first(&mut self, id: Option<RowId>, cx: &mut Context<Self>) {
        if self.unread_first == id {
            return;
        }
        self.unread_first = id;
        self.sync_items();
        cx.notify();
    }

    pub fn set_appearance(&mut self, appearance: Appearance, cx: &mut Context<Self>) {
        if self.appearance == appearance {
            return;
        }
        self.appearance = appearance;
        self.activity_avatar = None;
        cx.notify();
    }

    pub fn set_bot_color(&mut self, color: Color, cx: &mut Context<Self>) {
        if self.bot_color == color {
            return;
        }
        self.bot_color = color;
        self.bot_identity.color = color;
        self.reset_activity_rig();
        cx.notify();
    }

    pub fn set_bot_identity(&mut self, identity: Identity, cx: &mut Context<Self>) {
        if self.bot_identity == identity {
            return;
        }
        self.bot_identity = identity;
        self.bot_color = identity.color;
        self.reset_activity_rig();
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

    pub fn set_on_react(&mut self, handler: ReactHandler) {
        self.on_react = Some(handler);
    }

    pub fn set_on_reply(&mut self, handler: ReplyHandler) {
        self.on_reply = Some(handler);
    }

    pub fn set_on_open_url(&mut self, handler: OpenUrlHandler) {
        self.on_open_url = Some(handler);
    }

    pub fn set_on_open_file(&mut self, handler: OpenFileHandler) {
        self.on_open_file = Some(handler);
    }

    pub fn list_state(&self) -> &ListState {
        &self.list_state
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.rows.is_empty() && !self.activity_visible()
    }

    fn reset_activity_rig(&mut self) {
        let mut rig = AvatarRig::new(self.bot_identity);
        rig.set_state(avatar_state_for_activity(&self.activity));
        self.activity_rig = Rc::new(RefCell::new(rig));
        self.activity_avatar = None;
    }

    fn sync_items(&mut self) {
        let old_keys: Vec<ItemKey> = self
            .items
            .iter()
            .map(|item| item_key(&self.rows, item))
            .collect();
        let new_items = build_display_items(
            &self.rows,
            self.now_unix,
            self.utc_offset,
            self.unread_first,
            self.activity_visible(),
        );
        let new_keys: Vec<ItemKey> = new_items
            .iter()
            .map(|item| item_key(&self.rows, item))
            .collect();
        let old_count = old_keys.len();
        let new_count = new_keys.len();
        let common = old_keys
            .iter()
            .zip(&new_keys)
            .take_while(|(a, b)| a == b)
            .count();
        self.items = new_items;
        if common == old_count && old_count == new_count {
            if old_count > 0 {
                self.list_state.remeasure_items(old_count - 1..old_count);
            }
        } else {
            self.list_state
                .splice(common..old_count, new_count - common);
        }
    }

    fn remeasure_activity_item(&mut self) {
        if let Some(pos) = self
            .items
            .iter()
            .position(|item| matches!(item, DisplayItem::Activity))
        {
            self.list_state.remeasure_items(pos..pos + 1);
        }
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

    fn effective_activity_label(&self) -> Option<String> {
        if let Some(line) = &self.activity_line {
            return Some(non_empty_or_thinking(&line.label));
        }
        working_label(&self.activity)
    }

    fn activity_visible(&self) -> bool {
        self.effective_activity_label().is_some() && !self.last_row_streaming()
    }

    fn toggle_steps(&mut self, cx: &mut Context<Self>) {
        self.steps_open = !self.steps_open;
        self.remeasure_activity_item();
        cx.notify();
    }

    fn toggle_step_detail(&mut self, step_idx: usize, cx: &mut Context<Self>) {
        if !self.expanded_steps.remove(&step_idx) {
            self.expanded_steps.insert(step_idx);
        }
        self.remeasure_activity_item();
        cx.notify();
    }

    fn toggle_system_group(&mut self, id: RowId, item_idx: usize, cx: &mut Context<Self>) {
        if !self.expanded_system.remove(&id) {
            self.expanded_system.insert(id);
        }
        self.list_state.remeasure_items(item_idx..item_idx + 1);
        cx.notify();
    }

    fn toggle_code_block(&mut self, key: CodeKey, cx: &mut Context<Self>) {
        if !self.expanded_code.remove(&key) {
            self.expanded_code.insert(key);
        }
        self.list_state.remeasure();
        cx.notify();
    }

    fn copy_code_block(&mut self, key: CodeKey, text: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.copied_code = Some(key);
        cx.notify();
        cx.spawn(async move |weak, cx| {
            cx.background_executor().timer(COPY_FLASH_DURATION).await;
            let _ = weak.update(cx, |this, cx| {
                if this.copied_code == Some(key) {
                    this.copied_code = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn schedule_mermaid(&mut self, hash: u64, source: String, cx: &mut Context<Self>) {
        let appearance = self.appearance;
        self.mermaid_cache
            .insert(hash, appearance, MermaidEntry::Pending);
        let renderer = cx.svg_renderer();
        let bg = cx
            .background_executor()
            .spawn(async move { blocks::rasterize_mermaid(&source, appearance, &renderer) });
        cx.spawn(async move |weak, cx| {
            let result = bg.await;
            let _ = weak.update(cx, |this, cx| {
                let entry = match result {
                    Some((image, parsed)) => MermaidEntry::Ready { image, parsed },
                    None => MermaidEntry::Failed,
                };
                this.mermaid_cache.insert(hash, appearance, entry);
                this.list_state.remeasure();
                cx.notify();
            });
        })
        .detach();
    }

    fn ensure_activity_avatar(&mut self, cx: &mut Context<Self>) -> AnyView {
        if let Some(view) = &self.activity_avatar {
            return view.clone();
        }
        let view = Avatar::animated(
            self.activity_rig.clone(),
            px(tokens::ACTIVITY_AVATAR_SIZE),
            self.appearance,
            cx,
        );
        self.activity_avatar = Some(view.clone());
        view
    }

    fn bubble_max_width(&self) -> f32 {
        let content_w = (self.pane_width - tokens::TRANSCRIPT_MIN_PAD_X * 2.0)
            .clamp(0.0, tokens::TRANSCRIPT_MAX_CONTENT_WIDTH);
        (content_w * tokens::BUBBLE_MAX_FRACTION)
            .min(tokens::BUBBLE_MAX_WIDTH)
            .min((content_w - tokens::BUBBLE_TRAY_RESERVE).max(0.0))
    }

    fn emit_react(
        &mut self,
        row_id: RowId,
        emoji: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.react_picker_row = None;
        self.context_menu = None;
        if let Some(handler) = self.on_react.clone() {
            handler(ReactionTarget::Row(row_id), emoji, window, cx);
        }
        cx.notify();
    }

    fn emit_reply(
        &mut self,
        row_id: RowId,
        markdown: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.context_menu = None;
        let quote = plain_text(markdown);
        if let Some(handler) = self.on_reply.clone() {
            handler(row_id, quote, window, cx);
        }
        cx.notify();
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

        let (body, gap, rise) = match self.items.get(index) {
            Some(DisplayItem::DateSeparator(label)) => {
                (render_date_separator(label, palette), 0.0, 0.0)
            }
            Some(DisplayItem::UnreadDivider) => (render_unread_divider(palette), 0.0, 0.0),
            Some(DisplayItem::Activity) => {
                let gap = if index > 0 {
                    tokens::TRANSCRIPT_SAME_SENDER_GAP + tokens::TRANSCRIPT_SENDER_CHANGE_EXTRA
                } else {
                    0.0
                };
                (
                    self.render_activity_item(palette, cx.reduce_motion(), cx),
                    gap,
                    0.0,
                )
            }
            Some(DisplayItem::RelayGroup {
                group,
                row_indices,
                chrome,
            }) => {
                let group = group.clone();
                let indices = row_indices.clone();
                let gap = if index > 0 {
                    f32::from(chrome.gap_above)
                } else {
                    0.0
                };
                (
                    self.render_relay_group(index, &group, &indices, max_w, palette, cx),
                    gap,
                    0.0,
                )
            }
            Some(DisplayItem::RoutineGroup {
                changes,
                row_indices,
                chrome,
            }) => {
                let changes = changes.clone();
                let indices = row_indices.clone();
                let gap = if index > 0 {
                    f32::from(chrome.gap_above)
                } else {
                    0.0
                };
                (
                    self.render_routine_group(index, &changes, &indices, max_w, palette, cx),
                    gap,
                    0.0,
                )
            }
            Some(DisplayItem::Message { row_idx, chrome }) => {
                let row_idx = *row_idx;
                let chrome = *chrome;
                let row_id = self.rows[row_idx].id;
                let rise = self.sample_row_enter(row_id, window, cx);
                let gap = if index > 0 {
                    f32::from(chrome.gap_above)
                } else {
                    0.0
                };
                (
                    self.render_body(row_idx, chrome.corners, max_w, palette, accent, cx),
                    gap,
                    rise,
                )
            }
            None => (div().into_any_element(), 0.0, 0.0),
        };

        div()
            .id(("transcript-item", index))
            .relative()
            .w_full()
            .when(gap > 0.0, |d| d.pt(px(gap)))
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

    fn make_block_context(
        &self,
        row_id: RowId,
        max_w: f32,
        cx: &mut Context<Self>,
    ) -> BlockRenderContext<'_> {
        let toggle_entity = cx.entity();
        let copy_entity = cx.entity();
        let mermaid_entity = cx.entity();
        BlockRenderContext {
            row_id,
            appearance: self.appearance,
            bot_color: self.bot_color,
            max_w,
            expanded_code: &self.expanded_code,
            copied_code: self.copied_code,
            on_toggle_code: Rc::new(move |key, _, cx| {
                toggle_entity.update(cx, |this, cx| this.toggle_code_block(key, cx));
            }),
            on_copy_code: Rc::new(move |key, text, _, cx| {
                copy_entity.update(cx, |this, cx| this.copy_code_block(key, text, cx));
            }),
            on_open_mermaid: Rc::new(move |hash, source, _, cx| {
                mermaid_entity.update(cx, |this, cx| {
                    this.mermaid_modal = Some((hash, source));
                    cx.notify();
                });
            }),
            on_open_url: self.on_open_url.clone(),
            on_open_file: self.on_open_file.clone(),
        }
    }

    fn render_message_blocks(
        &mut self,
        row_id: RowId,
        blocks_list: &[Block],
        max_w: f32,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let jobs = blocks::missing_mermaid_jobs(blocks_list, self.appearance, &self.mermaid_cache);
        for (hash, source) in jobs {
            self.schedule_mermaid(hash, source, cx);
        }
        let ctx = self.make_block_context(row_id, max_w, cx);
        blocks::render_blocks(blocks_list, &self.mermaid_cache, &ctx)
    }

    fn render_activity_item(
        &mut self,
        palette: Palette,
        reduce_motion: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let label = self
            .effective_activity_label()
            .unwrap_or_else(|| "Thinking".to_owned());
        let avatar_view = self.ensure_activity_avatar(cx);
        let shimmer = render_shimmer_label(&label, self.avatar_t, reduce_motion, palette);
        let step_list_el = (self.steps_open && !self.steps.is_empty()).then(|| {
            let entity = cx.entity();
            let on_toggle = Rc::new(move |step_idx: usize, _: &mut Window, cx: &mut App| {
                entity.update(cx, |this, cx| this.toggle_step_detail(step_idx, cx));
            });
            steps::interactive_step_list(&self.steps, &self.expanded_steps, on_toggle, palette)
        });

        div()
            .w_full()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(tokens::STEP_LIST_GAP))
            .child(
                div()
                    .id("transcript-working")
                    .test_support()
                    .role(Role::Button)
                    .aria_label(label)
                    .aria_expanded(self.steps_open)
                    .cursor_pointer()
                    .h(px(tokens::ACTIVITY_ROW_HEIGHT))
                    .rounded_full()
                    .px(px(tokens::ACTIVITY_ROW_PAD_X))
                    .py(px(tokens::ACTIVITY_ROW_PAD_Y))
                    .hover(|s| s.bg(rgba(palette.bg_hover)))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(tokens::ACTIVITY_ROW_GAP))
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_steps(cx)))
                    .child(
                        div()
                            .id("transcript-working-avatar")
                            .test_support()
                            .w(px(tokens::ACTIVITY_AVATAR_SIZE))
                            .h(px(tokens::ACTIVITY_AVATAR_SIZE))
                            .flex_shrink_0()
                            .child(avatar_view),
                    )
                    .child(shimmer),
            )
            .children(step_list_el)
            .into_any_element()
    }

    fn render_relay_group(
        &mut self,
        item_idx: usize,
        group: &AgentCommGroup,
        row_indices: &[usize],
        max_w: f32,
        palette: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let first_id = self.rows[row_indices[0]].id;
        let expanded = self.expanded_system.contains(&first_id);
        let prefix = if group.inbound_only {
            "Message from"
        } else {
            "Messaged"
        };
        let label = format_peer_summary(&group.peers);
        let first_peer = group.peers.first().cloned().unwrap_or_default();
        let expanded_body = expanded.then(|| {
            let theme = BubbleTheme {
                max_w,
                appearance: self.appearance,
            };
            let items: Vec<AnyElement> = row_indices
                .iter()
                .filter_map(|&idx| {
                    let row = self.rows.get(idx)?.clone();
                    let RowBody::Relay { from, text } = &row.body else {
                        return None;
                    };
                    let blocks_list = split(text, false);
                    let rendered = self.render_message_blocks(row.id, &blocks_list, max_w, cx);
                    Some(
                        render_delivered_card(
                            "transcript-relay-detail",
                            Avatar::themed(
                                still(Identity::from_name(from)),
                                px(tokens::SYSTEM_PILL_AVATAR_SIZE),
                                self.appearance,
                            )
                            .into_any_element(),
                            from,
                            rendered,
                            theme,
                        )
                        .into_any_element(),
                    )
                })
                .collect();
            div()
                .id("transcript-relay-expanded")
                .test_support()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(tokens::BLOCK_GAP))
                .children(items)
        });

        render_system_pill(
            SystemPill {
                id: "transcript-relay",
                prefix,
                sender_label: &label,
                mark: Avatar::themed(
                    still(Identity::from_name(&first_peer)),
                    px(tokens::SYSTEM_PILL_AVATAR_SIZE),
                    self.appearance,
                )
                .into_any_element(),
                expanded,
                palette,
            },
            cx.listener(move |this, _, _, cx| this.toggle_system_group(first_id, item_idx, cx)),
            expanded_body,
        )
    }

    fn render_routine_group(
        &mut self,
        item_idx: usize,
        changes: &[RoutineChange],
        row_indices: &[usize],
        max_w: f32,
        palette: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let first_id = self.rows[row_indices[0]].id;
        let expanded = self.expanded_system.contains(&first_id);
        let names: Vec<String> = changes.iter().map(|c| c.name.clone()).collect();
        let label = format_routine_summary(&names);
        let expanded_body = expanded.then(|| {
            let theme = BubbleTheme {
                max_w,
                appearance: self.appearance,
            };
            let items: Vec<AnyElement> = row_indices
                .iter()
                .filter_map(|&idx| {
                    let row = self.rows.get(idx)?.clone();
                    let RowBody::Routine { name, text } = &row.body else {
                        return None;
                    };
                    let blocks_list = split(text, false);
                    let rendered = self.render_message_blocks(row.id, &blocks_list, max_w, cx);
                    Some(
                        render_delivered_card(
                            "transcript-routine-detail",
                            icon(
                                Icon::Clock,
                                tokens::ROUTINE_ICON_SIZE,
                                tokens::ROUTINE_ICON_SIZE,
                                rgba(palette.icon_secondary),
                            )
                            .into_any_element(),
                            name,
                            rendered,
                            theme,
                        )
                        .into_any_element(),
                    )
                })
                .collect();
            div()
                .id("transcript-routine-expanded")
                .test_support()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(tokens::BLOCK_GAP))
                .children(items)
        });

        render_system_pill(
            SystemPill {
                id: "transcript-routine",
                prefix: "Routine",
                sender_label: &label,
                mark: icon(
                    Icon::Clock,
                    tokens::ROUTINE_ICON_SIZE,
                    tokens::ROUTINE_ICON_SIZE,
                    rgba(palette.icon_secondary),
                )
                .into_any_element(),
                expanded,
                palette,
            },
            cx.listener(move |this, _, _, cx| this.toggle_system_group(first_id, item_idx, cx)),
            expanded_body,
        )
    }

    fn render_body(
        &mut self,
        index: usize,
        corners: Corners,
        max_w: f32,
        palette: Palette,
        accent: BotAccent,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let row = self.rows[index].clone();
        let args = RowRenderArgs {
            index,
            corners,
            max_w,
            palette,
            accent,
        };
        match &row.body {
            RowBody::User {
                text, attachments, ..
            } => self.render_user_body(&row, text, attachments, args, cx),
            RowBody::Reasoning { .. } | RowBody::Tools { .. } => div().into_any_element(),
            RowBody::Assistant {
                text, streaming, ..
            } => self.render_assistant_body(&row, text, *streaming, args, cx),
            RowBody::Failed { text } => render_failed_row(text, max_w, palette).into_any_element(),
            RowBody::Routine { .. } | RowBody::Relay { .. } => div().into_any_element(),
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

    fn render_user_body(
        &mut self,
        row: &Row,
        text: &str,
        attachments: &[hermes_core::Attachment],
        args: RowRenderArgs,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if attachments.is_empty() && emoji_only(text) {
            return self.wrap_message_chrome(
                MessageChrome {
                    row_id: row.id,
                    index: args.index,
                    align_end: true,
                    markdown: text,
                    reactions: &row.reactions,
                    bubble: render_emoji_bubble("transcript-user", text),
                    above: None,
                    palette: args.palette,
                },
                cx,
            );
        }
        let att_el = (!attachments.is_empty()).then(|| {
            blocks::render_user_attachments(attachments, args.palette, self.on_open_file.clone())
        });
        let user_blocks = split(text, false);
        let bubble = if user_blocks.len() == 1
            && matches!(user_blocks[0].kind, BlockKind::LinkCard { .. })
        {
            let inner = self.render_message_blocks(row.id, &user_blocks, args.max_w, cx);
            div()
                .id("transcript-user")
                .test_support()
                .role(Role::Group)
                .aria_label(text.to_owned())
                .min_w_0()
                .max_w(px(args.max_w))
                .children(inner)
                .into_any_element()
        } else {
            render_user_bubble(text, args.corners, args.max_w, args.palette, args.accent)
        };
        self.wrap_message_chrome(
            MessageChrome {
                row_id: row.id,
                index: args.index,
                align_end: true,
                markdown: text,
                reactions: &row.reactions,
                bubble,
                above: att_el,
                palette: args.palette,
            },
            cx,
        )
    }

    fn render_assistant_body(
        &mut self,
        row: &Row,
        text: &str,
        streaming: bool,
        args: RowRenderArgs,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if !streaming && emoji_only(text) {
            return self.wrap_message_chrome(
                MessageChrome {
                    row_id: row.id,
                    index: args.index,
                    align_end: false,
                    markdown: text,
                    reactions: &row.reactions,
                    bubble: render_emoji_bubble("transcript-assistant", text),
                    above: None,
                    palette: args.palette,
                },
                cx,
            );
        }
        let shown = if streaming {
            close_open_markdown(text)
        } else {
            Cow::Borrowed(text)
        };
        let parsed_blocks = split(&shown, streaming);
        let media_only = is_media_only(&parsed_blocks);
        let inner_max_w = if media_only {
            args.max_w
        } else {
            (args.max_w - tokens::BUBBLE_PAD_X * 2.0).max(0.0)
        };
        let rendered_blocks = self.render_message_blocks(row.id, &parsed_blocks, inner_max_w, cx);
        let bubble = render_assistant_bubble(
            text,
            rendered_blocks,
            args.corners,
            args.max_w,
            media_only,
            args.palette,
        );
        self.wrap_message_chrome(
            MessageChrome {
                row_id: row.id,
                index: args.index,
                align_end: false,
                markdown: text,
                reactions: &row.reactions,
                bubble,
                above: None,
                palette: args.palette,
            },
            cx,
        )
    }

    fn wrap_message_chrome(&self, chrome: MessageChrome<'_>, cx: &mut Context<Self>) -> AnyElement {
        let row_id = chrome.row_id;
        let align_end = chrome.align_end;
        let palette = chrome.palette;
        let show_tray = self.hovered_row == Some(row_id) || self.react_picker_row == Some(row_id);
        let picker_open = self.react_picker_row == Some(row_id);
        let tray = show_tray.then(|| self.render_hover_tray(row_id, chrome.markdown, palette, cx));
        let picker = picker_open.then(|| self.render_react_picker(row_id, align_end, palette, cx));
        let reaction_chips = (!chrome.reactions.is_empty())
            .then(|| self.render_reactions(row_id, chrome.reactions, align_end, palette, cx));
        let md_for_ctx = chrome.markdown.to_owned();

        let main_line = if align_end {
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .justify_end()
                .gap(px(tokens::HOVER_TRAY_GAP))
                .children(tray)
                .child(chrome.bubble)
        } else {
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .justify_start()
                .gap(px(tokens::HOVER_TRAY_GAP))
                .child(chrome.bubble)
                .children(tray)
        };

        div()
            .id(("transcript-msg-wrap", chrome.index))
            .w_full()
            .flex()
            .flex_col()
            .when(align_end, |d| d.items_end())
            .when(!align_end, |d| d.items_start())
            .gap(px(tokens::REACTION_GAP))
            .on_hover(cx.listener(move |this, &hovered, _, cx| {
                if hovered {
                    this.hovered_row = Some(row_id);
                    cx.notify();
                } else if this.hovered_row == Some(row_id) {
                    this.hovered_row = None;
                    cx.notify();
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    this.context_menu = Some(ContextMenu {
                        row_id,
                        position: event.position,
                        markdown: md_for_ctx.clone(),
                    });
                    cx.notify();
                }),
            )
            .children(chrome.above)
            .child(main_line)
            .children(picker)
            .children(reaction_chips)
            .into_any_element()
    }

    fn render_hover_tray(
        &self,
        row_id: RowId,
        markdown: &str,
        palette: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let plain = plain_text(markdown);
        let reply_md = markdown.to_owned();
        div()
            .id("message-hover-tray")
            .test_support()
            .role(Role::Toolbar)
            .flex_shrink_0()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(2.0))
            .child(tray_button(
                "tray-copy",
                "Copy",
                Icon::Copy,
                palette,
                cx.listener(move |_, _, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(plain.clone()));
                }),
            ))
            .child(tray_button(
                "tray-reply",
                "Reply",
                Icon::Reply,
                palette,
                cx.listener(move |this, _, window, cx| {
                    this.emit_reply(row_id, &reply_md, window, cx);
                }),
            ))
            .child(tray_button(
                "tray-react",
                "React",
                Icon::Smile,
                palette,
                cx.listener(move |this, _, _, cx| {
                    this.react_picker_row = if this.react_picker_row == Some(row_id) {
                        None
                    } else {
                        Some(row_id)
                    };
                    cx.notify();
                }),
            ))
            .into_any_element()
    }

    fn render_react_picker(
        &self,
        row_id: RowId,
        align_end: bool,
        palette: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let buttons = QUICK_REACTIONS.iter().enumerate().map(|(idx, &emoji)| {
            div()
                .id(("react-emoji", idx))
                .test_support()
                .role(Role::Button)
                .aria_label(emoji)
                .cursor_pointer()
                .w(px(28.0))
                .h(px(28.0))
                .rounded(px(tokens::RADIUS_SM))
                .hover(|s| s.bg(rgba(palette.bg_hover)))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(15.0))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.emit_react(row_id, Some(emoji.to_owned()), window, cx);
                }))
                .child(emoji)
        });

        div()
            .id("react-picker")
            .test_support()
            .role(Role::Toolbar)
            .aria_label("Quick reactions")
            .rounded_full()
            .bg(rgb(palette.bg_elevated))
            .border(px(tokens::BORDER_HAIRLINE))
            .border_color(rgba(palette.border_secondary))
            .shadow(tokens::popover_shadows(palette))
            .px(px(6.0))
            .py(px(4.0))
            .flex()
            .flex_row()
            .items_center()
            .when(align_end, |d| d.justify_end())
            .gap(px(2.0))
            .children(buttons)
            .into_any_element()
    }

    fn render_reactions(
        &self,
        row_id: RowId,
        reactions: &[Reaction],
        align_end: bool,
        palette: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let grouped = group_reactions(reactions);
        let chips = grouped
            .into_iter()
            .enumerate()
            .map(|(idx, (emoji, count, mine))| {
                let label = if count > 1 {
                    format!("{emoji} {count}")
                } else {
                    emoji.clone()
                };
                let next_emoji = if mine { None } else { Some(emoji) };
                div()
                    .id(("reaction-chip", idx))
                    .test_support()
                    .role(Role::Button)
                    .aria_label(label.clone())
                    .cursor_pointer()
                    .h(px(tokens::REACTION_CHIP_HEIGHT))
                    .rounded_full()
                    .px(px(tokens::REACTION_CHIP_PAD_X))
                    .bg(rgb(palette.bg_elevated))
                    .border(px(tokens::BORDER_HAIRLINE))
                    .border_color(rgba(if mine {
                        palette.border_primary
                    } else {
                        palette.border_secondary
                    }))
                    .hover(|s| s.bg(rgb(palette.bg_elevated_hover)))
                    .flex()
                    .flex_row()
                    .items_center()
                    .text_size(px(tokens::FONT_SIZE_XS))
                    .line_height(px(tokens::LINE_HEIGHT_XS))
                    .text_color(rgb(palette.text_primary))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.emit_react(row_id, next_emoji.clone(), window, cx);
                    }))
                    .child(label)
            });

        div()
            .id("row-reactions")
            .test_support()
            .flex()
            .flex_row()
            .flex_wrap()
            .when(align_end, |d| d.justify_end())
            .gap(px(tokens::REACTION_GAP))
            .children(chips)
            .into_any_element()
    }

    fn render_context_menu(
        &self,
        menu: &ContextMenu,
        palette: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let origin = *self.pane_origin.borrow();
        let rel_x = (f32::from(menu.position.x - origin.x)).clamp(
            8.0,
            (self.pane_width - tokens::CTX_MENU_WIDTH - 8.0).max(8.0),
        );
        let rel_y = f32::from(menu.position.y - origin.y).max(8.0);
        let row_id = menu.row_id;
        let plain = plain_text(&menu.markdown);
        let raw_md = menu.markdown.clone();
        let reply_md = menu.markdown.clone();

        let emojis = QUICK_REACTIONS
            .iter()
            .take(5)
            .enumerate()
            .map(|(idx, &emoji)| {
                div()
                    .id(("ctx-emoji", idx))
                    .test_support()
                    .role(Role::Button)
                    .aria_label(emoji)
                    .cursor_pointer()
                    .w(px(32.0))
                    .h(px(32.0))
                    .rounded(px(tokens::RADIUS_SM))
                    .hover(|s| s.bg(rgba(palette.bg_hover)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(16.0))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.emit_react(row_id, Some(emoji.to_owned()), window, cx);
                    }))
                    .child(emoji)
            });

        div()
            .id("message-context-backdrop")
            .absolute()
            .inset_0()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.context_menu = None;
                    cx.notify();
                }),
            )
            .child(
                div()
                    .id("message-context-menu")
                    .test_support()
                    .role(Role::Menu)
                    .aria_label("Message actions")
                    .absolute()
                    .left(px(rel_x))
                    .top(px(rel_y))
                    .w(px(tokens::CTX_MENU_WIDTH))
                    .rounded(px(tokens::RADIUS_OVERLAY))
                    .bg(rgb(palette.bg_elevated))
                    .border(px(tokens::BORDER_HAIRLINE))
                    .border_color(rgba(palette.border_secondary))
                    .shadow(tokens::popover_shadows(palette))
                    .p(px(tokens::CTX_MENU_PAD))
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .px(px(4.0))
                            .py(px(2.0))
                            .children(emojis),
                    )
                    .child(
                        div()
                            .my(px(4.0))
                            .h(px(tokens::BORDER_HAIRLINE))
                            .w_full()
                            .bg(rgba(palette.border_tertiary)),
                    )
                    .child(context_menu_row(
                        "ctx-reply",
                        "Reply",
                        Icon::Reply,
                        palette,
                        cx.listener(move |this, _, window, cx| {
                            this.emit_reply(row_id, &reply_md, window, cx);
                        }),
                    ))
                    .child(context_menu_row(
                        "ctx-copy",
                        "Copy",
                        Icon::Copy,
                        palette,
                        cx.listener(move |this, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(plain.clone()));
                            this.context_menu = None;
                            cx.notify();
                        }),
                    ))
                    .child(context_menu_row(
                        "ctx-copy-markdown",
                        "Copy as Markdown",
                        Icon::Copy,
                        palette,
                        cx.listener(move |this, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(raw_md.clone()));
                            this.context_menu = None;
                            cx.notify();
                        }),
                    )),
            )
            .into_any_element()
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

        let ctx_menu = self
            .context_menu
            .as_ref()
            .map(|menu| self.render_context_menu(menu, palette, cx));

        let mermaid_modal = self.mermaid_modal.as_ref().map(|(hash, _)| {
            let close_entity = cx.entity();
            let renderer = cx.svg_renderer();
            blocks::render_mermaid_modal(
                *hash,
                self.appearance,
                &self.mermaid_cache,
                &renderer,
                Rc::new(move |_, cx| {
                    close_entity.update(cx, |this, cx| {
                        this.mermaid_modal = None;
                        cx.notify();
                    });
                }),
            )
        });

        let origin_tracker = self.pane_origin.clone();
        let origin_probe = canvas(
            move |bounds, _, _| {
                *origin_tracker.borrow_mut() = bounds.origin;
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .w(px(1.0))
        .h(px(1.0));

        div()
            .id("transcript")
            .test_support()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(origin_probe)
            .child(
                div()
                    .id(("transcript-chat", self.chat))
                    .size_full()
                    .child(list_element),
            )
            .child(scrollbar)
            .children(scroll_btn)
            .children(ctx_menu)
            .children(mermaid_modal)
    }
}

fn render_emoji_bubble(id: &'static str, text: &str) -> AnyElement {
    div()
        .id(id)
        .test_support()
        .role(Role::Group)
        .aria_label(text.trim().to_owned())
        .text_size(px(tokens::FONT_SIZE_EMOJI))
        .line_height(px(tokens::LINE_HEIGHT_EMOJI))
        .child(text.trim().to_owned())
        .into_any_element()
}

fn render_user_bubble(
    text: &str,
    corners: Corners,
    max_w: f32,
    palette: Palette,
    accent: BotAccent,
) -> AnyElement {
    div()
        .id("transcript-user")
        .test_support()
        .role(Role::Group)
        .aria_label(text.to_owned())
        .min_w_0()
        .max_w(px(max_w))
        .rounded_tl(px(f32::from(corners.top_left)))
        .rounded_tr(px(f32::from(corners.top_right)))
        .rounded_bl(px(f32::from(corners.bottom_left)))
        .rounded_br(px(f32::from(corners.bottom_right)))
        .bg(rgba(accent.bubble_user))
        .shadow(tokens::bubble_shadows(palette))
        .px(px(tokens::BUBBLE_PAD_X))
        .py(px(tokens::BUBBLE_PAD_Y))
        .text_size(px(tokens::FONT_SIZE_LG))
        .line_height(px(tokens::LINE_HEIGHT_LG))
        .text_color(rgb(palette.text_on_primary))
        .child(text.to_owned())
        .into_any_element()
}

fn render_assistant_bubble(
    text: &str,
    rendered_blocks: Vec<AnyElement>,
    corners: Corners,
    max_w: f32,
    media_only: bool,
    palette: Palette,
) -> AnyElement {
    div()
        .id("transcript-assistant")
        .test_support()
        .role(Role::Group)
        .aria_label(text.to_owned())
        .min_w_0()
        .max_w(px(max_w))
        .when(!media_only, |d| {
            d.rounded_tl(px(f32::from(corners.top_left)))
                .rounded_tr(px(f32::from(corners.top_right)))
                .rounded_bl(px(f32::from(corners.bottom_left)))
                .rounded_br(px(f32::from(corners.bottom_right)))
                .bg(rgba(palette.fill_bubble_agent))
                .shadow(tokens::bubble_shadows(palette))
                .px(px(tokens::BUBBLE_PAD_X))
                .py(px(tokens::BUBBLE_PAD_Y))
        })
        .flex()
        .flex_col()
        .gap(px(tokens::BLOCK_GAP))
        .text_size(px(tokens::FONT_SIZE_LG))
        .line_height(px(tokens::LINE_HEIGHT_LG))
        .text_color(rgb(palette.text_primary))
        .children(rendered_blocks)
        .into_any_element()
}

fn render_delivered_card(
    id: &'static str,
    mark: AnyElement,
    sender: &str,
    rendered_blocks: Vec<AnyElement>,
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
        .child(
            div()
                .id(id)
                .test_support()
                .min_w_0()
                .max_w(px(theme.max_w))
                .rounded(px(tokens::RADIUS_BUBBLE))
                .bg(rgba(palette.fill_bubble_agent))
                .shadow(tokens::bubble_shadows(palette))
                .px(px(tokens::BUBBLE_PAD_X))
                .py(px(tokens::BUBBLE_PAD_Y))
                .flex()
                .flex_col()
                .gap(px(tokens::BLOCK_GAP))
                .text_size(px(tokens::FONT_SIZE_LG))
                .line_height(px(tokens::LINE_HEIGHT_LG))
                .text_color(rgb(palette.text_primary))
                .children(rendered_blocks),
        )
}

fn render_failed_row(text: &str, max_w: f32, palette: Palette) -> impl IntoElement {
    div().w_full().flex().flex_row().child(
        div()
            .id("transcript-failed")
            .test_support()
            .role(Role::Group)
            .aria_label(text.to_owned())
            .min_w_0()
            .max_w(px(max_w))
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

fn filter_step_rows(rows: &[Row]) -> Vec<Row> {
    rows.iter()
        .filter(|row| !matches!(row.body, RowBody::Reasoning { .. } | RowBody::Tools { .. }))
        .cloned()
        .collect()
}

fn build_display_items(
    rows: &[Row],
    now_unix: i64,
    utc_offset: i64,
    unread_first: Option<RowId>,
    activity_visible: bool,
) -> Vec<DisplayItem> {
    let raw_rows = collapse_raw_rows(rows);
    let group_inputs: Vec<(BlockSender, BlockRowKind)> = raw_rows
        .iter()
        .map(|item| classify_for_grouping(rows, item))
        .collect();
    let chromes = group_bubbles(&group_inputs);
    let mut items = Vec::with_capacity(raw_rows.len() + 4);
    let mut prev_unix: Option<i64> = None;

    for (raw, chrome) in raw_rows.into_iter().zip(chromes) {
        let first_idx = raw.first_row_index();
        if let Some(ts) = rows[first_idx].at_unix {
            if let Some(label) = separator_before(prev_unix, ts, now_unix, utc_offset) {
                items.push(DisplayItem::DateSeparator(label));
            }
            prev_unix = Some(ts);
        }
        if unread_first.is_some_and(|target| raw.contains_row(rows, target)) {
            items.push(DisplayItem::UnreadDivider);
        }
        items.push(raw.into_display_item(chrome));
    }
    if activity_visible {
        items.push(DisplayItem::Activity);
    }
    items
}

fn collapse_raw_rows(rows: &[Row]) -> Vec<RawDisplayRow> {
    let entries: Vec<SystemEntry<usize>> = rows
        .iter()
        .enumerate()
        .map(|(idx, row)| match &row.body {
            RowBody::Relay { from, .. } => SystemEntry::AgentComm(AgentComm {
                peer: from.clone(),
                direction: CommDirection::Inbound,
            }),
            RowBody::Routine { name, .. } => SystemEntry::RoutineChange(RoutineChange {
                routine_id: name.clone(),
                name: name.clone(),
                action: RoutineAction::Updated,
            }),
            _ => SystemEntry::Other(idx),
        })
        .collect();

    let mut raw_rows = Vec::new();
    let mut cursor = 0usize;
    for entry in collapse_system_rows(entries) {
        match entry {
            CollapsedRow::Other(idx) => {
                cursor = idx + 1;
                raw_rows.push(RawDisplayRow::Message(idx));
            }
            CollapsedRow::AgentCommGroup(group) => {
                let start = cursor;
                let end = (start + group.count).min(rows.len());
                cursor = end;
                raw_rows.push(RawDisplayRow::RelayGroup {
                    group,
                    row_indices: (start..end).collect(),
                });
            }
            CollapsedRow::RoutineChangeGroup(changes) => {
                let start = cursor;
                while cursor < rows.len() && matches!(rows[cursor].body, RowBody::Routine { .. }) {
                    cursor += 1;
                }
                raw_rows.push(RawDisplayRow::RoutineGroup {
                    changes,
                    row_indices: (start..cursor).collect(),
                });
            }
        }
    }
    raw_rows
}

enum RawDisplayRow {
    Message(usize),
    RelayGroup {
        group: AgentCommGroup,
        row_indices: Vec<usize>,
    },
    RoutineGroup {
        changes: Vec<RoutineChange>,
        row_indices: Vec<usize>,
    },
}

impl RawDisplayRow {
    fn first_row_index(&self) -> usize {
        match self {
            Self::Message(idx) => *idx,
            Self::RelayGroup { row_indices, .. } | Self::RoutineGroup { row_indices, .. } => {
                row_indices.first().copied().unwrap_or(0)
            }
        }
    }

    fn contains_row(&self, rows: &[Row], id: RowId) -> bool {
        match self {
            Self::Message(idx) => rows.get(*idx).is_some_and(|r| r.id == id),
            Self::RelayGroup { row_indices, .. } | Self::RoutineGroup { row_indices, .. } => {
                row_indices
                    .iter()
                    .any(|&idx| rows.get(idx).is_some_and(|r| r.id == id))
            }
        }
    }

    fn into_display_item(self, chrome: BubbleChrome) -> DisplayItem {
        match self {
            Self::Message(row_idx) => DisplayItem::Message { row_idx, chrome },
            Self::RelayGroup { group, row_indices } => DisplayItem::RelayGroup {
                group,
                row_indices,
                chrome,
            },
            Self::RoutineGroup {
                changes,
                row_indices,
            } => DisplayItem::RoutineGroup {
                changes,
                row_indices,
                chrome,
            },
        }
    }
}

fn classify_for_grouping(rows: &[Row], item: &RawDisplayRow) -> (BlockSender, BlockRowKind) {
    let RawDisplayRow::Message(idx) = item else {
        return (BlockSender::System, BlockRowKind::System);
    };
    match &rows[*idx].body {
        RowBody::User {
            text, attachments, ..
        } => {
            if attachments.is_empty() && emoji_only(text) {
                (BlockSender::User, BlockRowKind::Emoji)
            } else {
                (BlockSender::User, BlockRowKind::Bubble)
            }
        }
        RowBody::Assistant {
            text, streaming, ..
        } => {
            if !*streaming && emoji_only(text) {
                (BlockSender::Assistant, BlockRowKind::Emoji)
            } else {
                (BlockSender::Assistant, BlockRowKind::Bubble)
            }
        }
        RowBody::Ask { .. } | RowBody::Subagent { .. } | RowBody::Checklist { .. } => {
            (BlockSender::Assistant, BlockRowKind::Card)
        }
        _ => (BlockSender::System, BlockRowKind::System),
    }
}

fn item_key(rows: &[Row], item: &DisplayItem) -> ItemKey {
    match item {
        DisplayItem::DateSeparator(label) => ItemKey::Date(label.clone()),
        DisplayItem::UnreadDivider => ItemKey::Unread,
        DisplayItem::Message { row_idx, .. } => ItemKey::Message(rows[*row_idx].id),
        DisplayItem::RelayGroup { row_indices, .. } => ItemKey::Relay(rows[row_indices[0]].id),
        DisplayItem::RoutineGroup { row_indices, .. } => ItemKey::Routine(rows[row_indices[0]].id),
        DisplayItem::Activity => ItemKey::Activity,
    }
}

fn is_media_only(blocks_list: &[Block]) -> bool {
    !blocks_list.is_empty()
        && blocks_list.iter().all(|block| {
            matches!(
                block.kind,
                BlockKind::Image(_)
                    | BlockKind::ImageRow(_)
                    | BlockKind::LinkCard { .. }
                    | BlockKind::Media { .. }
            )
        })
}

fn avatar_state_for_activity(activity: &Activity) -> AvatarState {
    match activity {
        Activity::Idle => AvatarState::Idle,
        Activity::Thinking { .. } => AvatarState::Thinking,
        Activity::Working { .. } => AvatarState::Working,
        Activity::Streaming => AvatarState::Streaming,
        Activity::Blocked => AvatarState::Blocked,
    }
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

fn render_shimmer_label(
    label: &str,
    avatar_t: f32,
    reduce_motion: bool,
    palette: Palette,
) -> AnyElement {
    if reduce_motion {
        return div()
            .id("transcript-working-label")
            .test_support()
            .text_size(px(tokens::FONT_SIZE_SM))
            .line_height(px(tokens::LINE_HEIGHT_SM))
            .font_weight(FontWeight::MEDIUM)
            .text_color(rgba(palette.text_secondary))
            .child(label.to_owned())
            .into_any_element();
    }
    let chars = label.chars().enumerate().map(|(i, ch)| {
        let phase =
            (avatar_t * tokens::SHIMMER_SPEED - (i as f32) * tokens::SHIMMER_STEP).rem_euclid(1.0);
        let pulse = 0.5 + 0.5 * (phase * std::f32::consts::TAU).cos();
        let opacity = 0.45 + 0.55 * pulse;
        div()
            .text_color(rgb(palette.text_primary))
            .opacity(opacity)
            .child(ch.to_string())
    });

    div()
        .id("transcript-working-label")
        .test_support()
        .flex()
        .flex_row()
        .items_center()
        .text_size(px(tokens::FONT_SIZE_SM))
        .line_height(px(tokens::LINE_HEIGHT_SM))
        .font_weight(FontWeight::MEDIUM)
        .children(chars)
        .into_any_element()
}

fn render_date_separator(label: &str, palette: Palette) -> AnyElement {
    div()
        .id("transcript-date-separator")
        .test_support()
        .role(Role::Label)
        .aria_label(label.to_owned())
        .w_full()
        .pt(px(tokens::DATE_SEP_MARGIN_TOP))
        .pb(px(tokens::DATE_SEP_MARGIN_BOTTOM))
        .flex()
        .justify_center()
        .text_size(px(tokens::FONT_SIZE_XS))
        .line_height(px(tokens::LINE_HEIGHT_XS))
        .text_color(rgba(palette.text_secondary))
        .child(label.to_owned())
        .into_any_element()
}

fn render_unread_divider(palette: Palette) -> AnyElement {
    div()
        .id("transcript-unread-divider")
        .test_support()
        .role(Role::Label)
        .aria_label("New messages")
        .w_full()
        .pt(px(tokens::UNREAD_DIVIDER_MARGIN_TOP))
        .pb(px(tokens::UNREAD_DIVIDER_MARGIN_BOTTOM))
        .child(
            div()
                .h(px(tokens::UNREAD_DIVIDER_HEIGHT))
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .child(div().flex_1().h(px(1.0)).bg(rgba(palette.border_secondary)))
                .child(
                    div()
                        .text_size(px(tokens::FONT_SIZE_XS))
                        .line_height(px(tokens::LINE_HEIGHT_XS))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(palette.accent_primary))
                        .child("New"),
                )
                .child(div().flex_1().h(px(1.0)).bg(rgba(palette.border_secondary))),
        )
        .into_any_element()
}

fn render_system_pill(
    pill: SystemPill<'_>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    expanded_body: Option<impl IntoElement>,
) -> AnyElement {
    let palette = pill.palette;
    div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(tokens::BLOCK_GAP))
        .child(
            div()
                .id(pill.id)
                .test_support()
                .role(Role::Button)
                .aria_label(format!("{} {}", pill.prefix, pill.sender_label))
                .aria_expanded(pill.expanded)
                .cursor_pointer()
                .h(px(tokens::SYSTEM_PILL_HEIGHT))
                .rounded_full()
                .px(px(tokens::SYSTEM_PILL_PAD_X))
                .bg(rgba(palette.bg_secondary))
                .border(px(tokens::BORDER_HAIRLINE))
                .border_color(rgba(palette.border_tertiary))
                .hover(|s| s.bg(rgba(palette.bg_secondary_hover)))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .text_size(px(tokens::FONT_SIZE_XS))
                .line_height(px(tokens::LINE_HEIGHT_XS))
                .text_color(rgba(palette.text_secondary))
                .on_click(on_click)
                .child(pill.prefix.to_owned())
                .child(pill.mark)
                .child(
                    div()
                        .id("transcript-sender")
                        .test_support()
                        .role(Role::Label)
                        .aria_label(pill.sender_label.to_owned())
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(palette.text_primary))
                        .child(pill.sender_label.to_owned()),
                ),
        )
        .children(expanded_body)
        .into_any_element()
}

fn format_peer_summary(peers: &[String]) -> String {
    match peers {
        [] => "Bot".to_owned(),
        [only] => only.clone(),
        [a, b] => format!("{a} and {b}"),
        many => format!("{} Bots", many.len()),
    }
}

fn format_routine_summary(names: &[String]) -> String {
    match names {
        [] => "Routine".to_owned(),
        [only] => only.clone(),
        [a, b] => format!("{a} and {b}"),
        many => format!("{} routines", many.len()),
    }
}

fn tray_button(
    id: &'static str,
    label: &'static str,
    icon_kind: Icon,
    palette: Palette,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .test_support()
        .role(Role::Button)
        .aria_label(label)
        .cursor_pointer()
        .w(px(tokens::HOVER_TRAY_BTN_SIZE))
        .h(px(tokens::HOVER_TRAY_BTN_SIZE))
        .rounded(px(tokens::RADIUS_SM))
        .hover(|s| s.bg(rgba(palette.bg_hover)))
        .flex()
        .items_center()
        .justify_center()
        .on_click(on_click)
        .child(icon(
            icon_kind,
            tokens::HOVER_TRAY_ICON_SIZE,
            tokens::HOVER_TRAY_ICON_SIZE,
            rgba(palette.icon_secondary),
        ))
}

fn context_menu_row(
    id: &'static str,
    label: &'static str,
    icon_kind: Icon,
    palette: Palette,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .test_support()
        .role(Role::MenuItem)
        .aria_label(label)
        .cursor_pointer()
        .h(px(tokens::CTX_MENU_ROW_HEIGHT))
        .w_full()
        .rounded(px(tokens::RADIUS_ROW))
        .px(px(10.0))
        .hover(|s| s.bg(rgba(palette.bg_hover)))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .text_size(px(tokens::FONT_SIZE_BASE))
        .line_height(px(tokens::LINE_HEIGHT_BASE))
        .text_color(rgb(palette.text_primary))
        .on_click(on_click)
        .child(icon(icon_kind, 14.0, 14.0, rgba(palette.icon_secondary)))
        .child(label)
}

fn group_reactions(reactions: &[Reaction]) -> Vec<(String, usize, bool)> {
    let mut grouped: Vec<(String, usize, bool)> = Vec::new();
    for reaction in reactions {
        let is_mine = reaction.author == "user";
        if let Some(entry) = grouped.iter_mut().find(|(e, _, _)| e == &reaction.emoji) {
            entry.1 += 1;
            entry.2 |= is_mine;
        } else {
            grouped.push((reaction.emoji.clone(), 1, is_mine));
        }
    }
    grouped
}
