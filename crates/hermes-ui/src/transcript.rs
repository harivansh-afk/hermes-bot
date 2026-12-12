use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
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
    Corners, GAP_BREAK, GAP_GROUPED, RoutineAction, RoutineChange, RowKind as BlockRowKind,
    Sender as BlockSender, SystemEntry, collapse_system_rows, emoji_only, group_bubbles,
    separator_before, split,
};
use hermes_core::{
    Activity, ActivityLine, History, Reaction, ReactionTarget, Row, RowBody, RowId, Step,
    THINKING_PHRASE, close_open_markdown, plain_text, working_phrase,
};

use crate::avatar::Avatar;
use crate::blocks::find::{Marks, Selection};
use crate::blocks::{
    self, BlockRenderContext, CodeKey, MermaidCache, MermaidEntry, OpenFileHandler, OpenUrlHandler,
};
use crate::icon::{Icon, icon};
use crate::motion::{RoundButton, round_button};
use crate::steps;
use crate::surface::PopoverSurface as _;
use crate::tokens::px;
use crate::tokens::{self, Appearance, BotAccent, Palette};

pub type AnswerHandler = Rc<dyn Fn(&str, &str, &mut Window, &mut App) -> bool>;
pub type ReactHandler = Rc<dyn Fn(ReactionTarget, Option<String>, &mut Window, &mut App)>;
pub type ReplyHandler = Rc<dyn Fn(RowId, String, &mut Window, &mut App)>;
pub(crate) type BranchHandler = Rc<dyn Fn(RowId, u64, &mut Window, &mut App)>;

const QUICK_REACTIONS: [&str; 6] = ["👍", "👎", "❤️", "😂", "🎉", "👀"];
const COPY_FLASH_DURATION: Duration = Duration::from_millis(2000);

#[derive(Clone, PartialEq, Eq)]
enum ItemKey {
    History,
    Date(String),
    Unread,
    Message(RowId),
    Relay(RowId),
    Routine(RowId),
    Activity,
}

enum DisplayItem {
    History,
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

#[derive(Clone, Copy, PartialEq)]
enum MessageMenu {
    Actions,
    Reactions,
}

struct ContextMenu {
    row_id: RowId,
    position: Point<Pixels>,
    kind: MessageMenu,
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

pub(crate) struct ScrollAnchor {
    key: ItemKey,
    before: usize,
    offset: ListOffset,
}

pub struct Transcript {
    pub(crate) history: History,
    pub(crate) load_older: Option<Rc<dyn Fn()>>,
    rows: Rc<Vec<Row>>,
    items: Vec<DisplayItem>,
    item_keys: Vec<ItemKey>,
    found: Option<Selection>,
    appearance: Appearance,
    bot_color: Color,
    bot_identity: Identity,
    pane_width: f32,
    ui_font: Font,
    bottom_inset: f32,
    now_unix: i64,
    utc_offset: i64,
    pub(crate) zone: Option<hermes_blocks::TimeZone>,
    list_state: ListState,
    seen_rows: HashSet<RowId>,
    entering_rows: HashMap<RowId, TransitionState<f32>>,
    pending_enter: HashSet<RowId>,
    chat: usize,
    on_answer: Option<AnswerHandler>,
    pub(crate) on_batch: Option<crate::cards::AnswerBatchHandler>,
    on_react: Option<ReactHandler>,
    on_reply: Option<ReplyHandler>,
    branch_points: BTreeMap<RowId, u64>,
    on_branch: Option<BranchHandler>,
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
    context_menu: Option<ContextMenu>,
    mermaid_cache: MermaidCache,
    mermaid_modal: Option<(u64, String)>,
}

impl Transcript {
    pub(crate) fn dismiss_overlay(&mut self, cx: &mut Context<Self>) -> bool {
        let dismissed = self.mermaid_modal.take().is_some() || self.context_menu.take().is_some();
        if dismissed {
            cx.notify();
        }
        dismissed
    }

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
            history: History::Complete,
            load_older: None,
            rows: Rc::new(filtered),
            items: Vec::new(),
            item_keys: Vec::new(),
            found: None,
            appearance,
            bot_color,
            bot_identity,
            pane_width: tokens::WINDOW_WIDTH - tokens::SIDEBAR_DEFAULT_WIDTH,
            ui_font: font(".SystemUIFont"),
            bottom_inset: tokens::COMPOSER_COLLAPSED_HEIGHT + tokens::COMPOSER_BOTTOM_INSET,
            now_unix: 0,
            utc_offset: 0,
            zone: None,
            list_state,
            seen_rows,
            entering_rows: HashMap::new(),
            pending_enter: HashSet::new(),
            chat: 0,
            on_answer: None,
            on_batch: None,
            on_react: None,
            on_reply: None,
            branch_points: BTreeMap::new(),
            on_branch: None,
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
            context_menu: None,
            mermaid_cache: MermaidCache::default(),
            mermaid_modal: None,
        };
        (this.items, this.item_keys) = this.build_items();
        this.list_state.reset(this.items.len());
        this.list_state.set_follow_mode(FollowMode::Tail);
        this
    }

    pub(crate) fn rows(&self) -> &Rc<Vec<Row>> {
        &self.rows
    }

    pub(crate) fn show(&mut self, rows: Vec<Row>, cx: &mut Context<Self>) {
        self.branch_points.clear();
        self.on_branch = None;
        self.rows = Rc::new(rows);
        self.seen_rows = self.rows.iter().map(|row| row.id).collect();
        self.entering_rows.clear();
        self.pending_enter.clear();
        self.steps_open = false;
        self.expanded_steps.clear();
        self.expanded_system.clear();
        self.expanded_code.clear();
        self.copied_code = None;
        self.hovered_row = None;
        self.context_menu = None;
        self.mermaid_modal = None;
        self.chat += 1;
        (self.items, self.item_keys) = self.build_items();
        self.list_state.reset(self.items.len());
        self.list_state.set_follow_mode(FollowMode::Tail);
        cx.notify();
    }

    pub(crate) fn set_rows(&mut self, filtered: Vec<Row>, cx: &mut Context<Self>) {
        let old_len = self.rows.len();
        let prepended = self
            .rows
            .first()
            .and_then(|first| filtered.iter().position(|row| row.id == first.id))
            .unwrap_or_default();
        let anchor = if prepended > 0 { self.anchor() } else { None };
        let sent = filtered.len() > old_len + prepended
            && matches!(
                filtered.last().map(|row| &row.body),
                Some(RowBody::User { .. })
            );
        let history = prepended > 0 || (old_len == 0 && filtered.len() > 1);
        self.track_entering_rows(&filtered, history);
        let same_first = self
            .rows
            .first()
            .zip(filtered.first())
            .is_some_and(|(old, new)| old.id == new.id);
        self.rows = Rc::new(filtered);
        if let Some(menu) = &self.context_menu
            && self.message_text(menu.row_id).is_none()
        {
            self.context_menu = None;
        }
        self.sync_items();
        if let Some(anchor) = anchor {
            self.restore_anchor(anchor);
        } else if !same_first || sent {
            self.list_state.set_follow_mode(FollowMode::Tail);
        }
        cx.notify();
    }

    fn track_entering_rows(&mut self, filtered: &[Row], history: bool) {
        let replaces_working = self.activity_visible();
        for row in filtered {
            if !self.seen_rows.insert(row.id) || history {
                continue;
            }
            let in_place = match &row.body {
                RowBody::User { submission_id, .. } => {
                    !submission_id.is_empty() && self.rows.iter().rev().any(|old|
                        matches!(&old.body, RowBody::User { submission_id: id, .. } if id == submission_id))
                }
                RowBody::Assistant { .. } => replaces_working,
                _ => false,
            };
            if !in_place {
                self.pending_enter.insert(row.id);
            }
        }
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

    pub fn set_time_zone(&mut self, zone: hermes_blocks::TimeZone, cx: &mut Context<Self>) {
        self.zone = Some(zone);
        self.sync_items();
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

    pub fn set_bottom_inset(&mut self, inset: f32, cx: &mut Context<Self>) {
        if (self.bottom_inset - inset).abs() > 0.5 {
            self.bottom_inset = inset;
            cx.notify();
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

    pub(crate) fn set_branch_points(
        &mut self,
        points: Option<&BTreeMap<RowId, u64>>,
        cx: &mut Context<Self>,
        bind: impl FnOnce() -> Option<BranchHandler>,
    ) {
        if let Some(menu) = &self.context_menu
            && self.branch_points.get(&menu.row_id) != points.and_then(|ids| ids.get(&menu.row_id))
        {
            self.context_menu = None;
            cx.notify();
        }
        match points {
            Some(ids) if ids != &self.branch_points => {
                self.branch_points.clone_from(ids);
                self.on_branch = bind();
            }
            None => {
                self.branch_points.clear();
                self.on_branch = None;
            }
            _ => {}
        }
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

    pub(crate) fn reveal_match(&mut self, selection: Option<Selection>, cx: &mut Context<Self>) {
        if self.found.as_ref().map(|hit| &hit.query) != selection.as_ref().map(|hit| &hit.query) {
            self.list_state.remeasure();
        }
        self.found = selection;
        if let Some(hit) = &self.found
            && let Some(item_ix) = self
                .item_keys
                .iter()
                .position(|key| *key == ItemKey::Message(hit.row))
        {
            self.list_state.scroll_to(ListOffset {
                item_ix,
                offset_in_item: -px(tokens::HEADER_BLOCK_PAD + tokens::HEADER_PILL_HEIGHT),
            });
        }
        cx.notify();
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.rows.is_empty() && !self.activity_visible() && self.history == History::Complete
    }

    pub(crate) fn anchor(&self) -> Option<ScrollAnchor> {
        if self.list_state.is_following_tail() {
            return None;
        }
        let offset = self.list_state.logical_scroll_top();
        let (index, key) = self
            .item_keys
            .iter()
            .enumerate()
            .skip(offset.item_ix)
            .find(|(_, key)| {
                !matches!(key, ItemKey::History | ItemKey::Date(_) | ItemKey::Unread)
            })?;
        Some(ScrollAnchor {
            key: key.clone(),
            before: index - offset.item_ix,
            offset,
        })
    }

    pub(crate) fn restore_anchor(&self, mut anchor: ScrollAnchor) {
        if let Some(index) = self.item_keys.iter().position(|key| *key == anchor.key) {
            anchor.offset.item_ix = index.saturating_sub(anchor.before);
        }
        self.list_state.scroll_to(anchor.offset);
    }

    pub(crate) fn set_history(
        &mut self,
        state: History,
        load: Option<Rc<dyn Fn()>>,
        cx: &mut Context<Self>,
    ) {
        self.load_older = load;
        if self.history == state {
            return;
        }
        let anchor = self.anchor();
        self.history = state;
        self.sync_items();
        if let Some(anchor) = anchor {
            self.restore_anchor(anchor);
        }
        cx.notify();
    }

    fn reset_activity_rig(&mut self) {
        let mut rig = AvatarRig::new(self.bot_identity);
        rig.set_state(avatar_state_for_activity(&self.activity));
        self.activity_rig = Rc::new(RefCell::new(rig));
        self.activity_avatar = None;
    }

    fn build_items(&self) -> (Vec<DisplayItem>, Vec<ItemKey>) {
        let mut items = build_display_items(
            &self.rows,
            self.now_unix,
            self.utc_offset,
            self.zone.as_ref(),
            self.unread_first,
            self.activity_visible(),
        );
        if self.history != History::Complete {
            items.insert(0, DisplayItem::History);
        }
        let keys = items
            .iter()
            .map(|item| item_key(&self.rows, item))
            .collect();
        (items, keys)
    }

    fn sync_items(&mut self) {
        let (new_items, new_keys) = self.build_items();
        let old_count = self.item_keys.len();
        let new_count = new_keys.len();
        let common = self
            .item_keys
            .iter()
            .zip(&new_keys)
            .take_while(|(a, b)| a == b)
            .count();
        self.items = new_items;
        self.item_keys = new_keys;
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

    pub fn scroll_to_bottom(&mut self, cx: &mut Context<Self>) {
        self.list_state.scroll_to_end();
        self.list_state.set_follow_mode(FollowMode::Tail);
        cx.notify();
    }

    pub fn scroll_to_top(&mut self, cx: &mut Context<Self>) {
        self.list_state.scroll_to(ListOffset::default());
        cx.notify();
    }

    pub fn scroll_pages(&mut self, pages: f32, cx: &mut Context<Self>) {
        let page =
            self.list_state.viewport_bounds().size.height - px(tokens::TRANSCRIPT_PAGE_OVERLAP);
        self.list_state.scroll_by(page * pages);
        cx.notify();
    }

    fn effective_activity_label(&self) -> Option<String> {
        if let Some(line) = &self.activity_line {
            return Some(non_empty_or_thinking(&line.label));
        }
        working_label(&self.activity)
    }

    fn activity_visible(&self) -> bool {
        !matches!(
            self.rows.last().map(|row| &row.body),
            Some(
                RowBody::Assistant {
                    streaming: true,
                    ..
                } | RowBody::Ask { settled: false, .. }
            )
        ) && self.effective_activity_label().is_some()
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
        let content_w = tokens::chat_column_width(self.pane_width);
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
        self.context_menu = None;
        if let Some(handler) = self.on_react.clone() {
            handler(ReactionTarget::Row(row_id), emoji, window, cx);
        }
        cx.notify();
    }

    fn message_text(&self, row_id: RowId) -> Option<&str> {
        match &self.rows.iter().rev().find(|row| row.id == row_id)?.body {
            RowBody::Assistant { text, .. } => Some(text.trim_matches(['\r', '\n'])),
            RowBody::User { text, .. } => Some(text),
            _ => None,
        }
    }

    fn emit_reply(&mut self, row_id: RowId, window: &mut Window, cx: &mut Context<Self>) {
        self.context_menu = None;
        if let Some(handler) = &self.on_reply
            && let Some(markdown) = self.message_text(row_id)
        {
            handler(row_id, plain_text(markdown), window, cx);
        }
        cx.notify();
    }

    fn render_row(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.ui_font = window.text_style().font();
        let palette = tokens::palette(self.appearance);
        let accent = tokens::bot_accent(self.bot_color, self.appearance);
        let max_w = self.bubble_max_width();

        let (body, gap, rise) = match self.items.get(index) {
            Some(DisplayItem::History) => (self.history_button(palette), 0.0, 0.0),
            Some(DisplayItem::DateSeparator(label)) => {
                (render_date_separator(label, palette), 0.0, 0.0)
            }
            Some(DisplayItem::UnreadDivider) => (render_unread_divider(palette), 0.0, 0.0),
            Some(DisplayItem::Activity) => {
                let gap = match self.rows.last().map(|row| &row.body) {
                    None => 0.0,
                    Some(RowBody::Assistant { .. }) => f32::from(GAP_GROUPED),
                    Some(_) => f32::from(GAP_BREAK),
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
            find: Marks::new(self.found.as_ref(), row_id),
            appearance: self.appearance,
            bot_color: self.bot_color,
            card_max_w: tokens::TABLE_CARD_MAX_WIDTH.min(
                tokens::chat_column_width(self.pane_width)
                    - tokens::HOVER_TRAY_GAP
                    - 3.0 * tokens::HOVER_TRAY_BTN_SIZE
                    - 2.0 * tokens::HOVER_TRAY_BTN_GAP,
            ),
            text_system: cx.text_system().clone(),
            font: self.ui_font.clone(),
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

    fn turn_elapsed(&self) -> Option<String> {
        let started = self.rows.iter().rev().find_map(|row| match row.body {
            RowBody::User { .. } => row.at_unix,
            _ => None,
        })?;
        Some(format_elapsed((self.now_unix - started).max(0)))
    }

    fn history_button(&self, palette: Palette) -> AnyElement {
        let label = match self.history {
            History::Loading => "Loading messages…",
            History::Failed => "Couldn’t load messages · Retry",
            History::Older => "Load older messages",
            History::Complete => unreachable!(),
        };
        let loading = self.history == History::Loading;
        div()
            .flex()
            .justify_center()
            .child(
                div()
                    .id("load-older")
                    .test_support()
                    .role(if loading { Role::Status } else { Role::Button })
                    .aria_label(label)
                    .text_size(px(tokens::FONT_SIZE_SM))
                    .text_color(rgb(palette.text_primary))
                    .p(px(8.0))
                    .rounded(px(tokens::RADIUS_SM))
                    .child(label)
                    .when_some(
                        self.load_older.clone().filter(|_| !loading),
                        |button, load| {
                            button
                                .cursor_pointer()
                                .hover(|s| s.bg(rgba(palette.bg_hover)))
                                .on_click(move |_, _, _| load())
                        },
                    ),
            )
            .into_any_element()
    }

    fn render_activity_item(
        &mut self,
        palette: Palette,
        reduce_motion: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let label = self
            .effective_activity_label()
            .unwrap_or_else(|| THINKING_PHRASE.to_owned());
        let avatar_view = self.ensure_activity_avatar(cx);
        let band = (!reduce_motion)
            .then(|| working_band_center(self.avatar_t))
            .flatten();
        let status = div()
            .id("transcript-working-label")
            .test_support()
            .min_w_0()
            .truncate()
            .text_color(rgba(palette.text_secondary))
            .child(
                StyledText::new(label.clone()).with_highlights(band_highlights(
                    &label,
                    band,
                    rgba(palette.text_secondary),
                    rgb(palette.bg_pane),
                )),
            );
        let elapsed = self.turn_elapsed().map(|elapsed| {
            let text = format!("\u{a0}·\u{a0}{elapsed}");
            div()
                .id("transcript-working-elapsed")
                .test_support()
                .role(Role::Label)
                .aria_label(text.clone())
                .flex_shrink_0()
                .text_color(rgba(palette.text_tertiary))
                .child(text)
        });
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
                    .max_w_full()
                    .h(px(tokens::ACTIVITY_ROW_HEIGHT))
                    .pl(px(tokens::ACTIVITY_ROW_PAD_X))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(tokens::ACTIVITY_ROW_GAP))
                    .text_size(px(tokens::FONT_SIZE_LG))
                    .line_height(px(tokens::LINE_HEIGHT_LG))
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
                    .child(
                        div()
                            .min_w_0()
                            .flex()
                            .flex_row()
                            .child(status)
                            .children(elapsed),
                    ),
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
                            relay_avatar(from, self.appearance),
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
                mark: relay_avatar(&first_peer, self.appearance),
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
            RowBody::Failed { text } => render_failed_row(
                text,
                max_w,
                palette,
                Marks::new(self.found.as_ref(), row.id),
            )
            .into_any_element(),
            RowBody::Routine { .. } | RowBody::Relay { .. } => div().into_any_element(),
            RowBody::Ask {
                prompt_id,
                attempt,
                question,
                settled,
                answer,
                ..
            } => div()
                .id(SharedString::from(format!("answer-{:?}-{attempt}", row.id)))
                .child(crate::cards::render_ask_row(crate::cards::AskRowProps {
                    row_id: row.id,
                    prompt_id,
                    question,
                    settled: *settled,
                    answer: answer.as_deref(),
                    max_w: tokens::chat_column_width(self.pane_width),
                    appearance: self.appearance,
                    on_answer: self.on_answer.clone(),
                    on_batch: self.on_batch.clone(),
                }))
                .into_any_element(),
            RowBody::Subagent { id, title, status } => crate::cards::render_subagent_row(
                (row.id, Marks::new(self.found.as_ref(), row.id)),
                id,
                title,
                *status,
                max_w,
                self.appearance,
                self.avatar_t,
            ),
            RowBody::Checklist { revision, items } => crate::cards::render_checklist_row(
                *revision,
                items,
                max_w,
                self.appearance,
                self.avatar_t,
            ),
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
                    reactions: &row.reactions,
                    bubble: render_emoji_bubble(
                        "transcript-user",
                        text,
                        Marks::new(self.found.as_ref(), row.id),
                    ),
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
            render_user_bubble(
                text,
                args.corners,
                args.max_w,
                args.palette,
                args.accent,
                Marks::new(self.found.as_ref(), row.id),
            )
        };
        self.wrap_message_chrome(
            MessageChrome {
                row_id: row.id,
                index: args.index,
                align_end: true,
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
                    reactions: &row.reactions,
                    bubble: render_emoji_bubble(
                        "transcript-assistant",
                        text,
                        Marks::new(self.found.as_ref(), row.id),
                    ),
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
        let has_card = parsed_blocks.iter().any(|block| {
            matches!(
                block.kind,
                BlockKind::Table { .. } | BlockKind::Callout { .. }
            )
        });
        let bubble = if has_card {
            render_assistant_with_cards(text, &parsed_blocks, rendered_blocks, args)
        } else {
            render_assistant_bubble(
                "transcript-assistant",
                text,
                rendered_blocks,
                args.corners,
                args.max_w,
                if media_only {
                    BubbleFit::Media
                } else if parsed_blocks
                    .iter()
                    .any(|block| matches!(block.kind, BlockKind::Code { .. }))
                {
                    BubbleFit::Fill
                } else {
                    BubbleFit::Hug
                },
                args.palette,
            )
        };
        self.wrap_message_chrome(
            MessageChrome {
                row_id: row.id,
                index: args.index,
                align_end: false,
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
        let tray = (self.hovered_row == Some(row_id))
            .then(|| self.render_hover_tray(row_id, align_end, palette, cx));
        let reaction_chips = (!chrome.reactions.is_empty())
            .then(|| self.render_reactions(row_id, chrome.reactions, align_end, palette, cx));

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
                        kind: MessageMenu::Actions,
                    });
                    cx.notify();
                }),
            )
            .children(chrome.above)
            .child(main_line)
            .children(reaction_chips)
            .into_any_element()
    }

    fn render_hover_tray(
        &self,
        row_id: RowId,
        align_end: bool,
        palette: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let glyph = |kind: Icon| {
            icon(
                kind,
                tokens::HOVER_TRAY_ICON_SIZE,
                tokens::HOVER_TRAY_ICON_SIZE,
                rgba(palette.icon_secondary),
            )
            .into_any_element()
        };
        let reply = tray_button(
            "tray-reply",
            "Reply",
            glyph(Icon::Reply),
            palette,
            cx.listener(move |this, _, window, cx| {
                this.emit_reply(row_id, window, cx);
            }),
        );
        let more = tray_button(
            "tray-more",
            "More",
            more_glyph(palette),
            palette,
            cx.listener(move |this, event: &ClickEvent, _, cx| {
                this.context_menu = Some(ContextMenu {
                    row_id,
                    position: event.position(),
                    kind: MessageMenu::Actions,
                });
                cx.notify();
            }),
        );
        let buttons = if align_end {
            vec![more, reply]
        } else {
            let react = tray_button(
                "tray-react",
                "Add reaction",
                glyph(Icon::Smile),
                palette,
                cx.listener(move |this, event: &ClickEvent, _, cx| {
                    this.context_menu = Some(ContextMenu {
                        row_id,
                        position: event.position(),
                        kind: MessageMenu::Reactions,
                    });
                    cx.notify();
                }),
            );
            vec![react, reply, more]
        };
        div()
            .id("message-hover-tray")
            .test_support()
            .role(Role::Toolbar)
            .flex_shrink_0()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(tokens::HOVER_TRAY_BTN_GAP))
            .children(buttons)
            .into_any_element()
    }

    fn render_react_picker(
        &self,
        row_id: RowId,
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
            .popover_surface(palette)
            .px(px(6.0))
            .py(px(4.0))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(2.0))
            .children(buttons)
            .popover_enter("reactions-enter")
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
                    .bg(rgb(if mine {
                        palette.bg_elevated_hover
                    } else {
                        palette.bg_elevated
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
        let viewport = self.list_state.viewport_bounds();
        let margin = px(8.);
        let width = px(tokens::CTX_MENU_WIDTH).min(viewport.size.width - margin * 2.);
        let left = (menu.position.x - viewport.left())
            .clamp(margin, (viewport.size.width - width - margin).max(margin));
        let row_id = menu.row_id;
        let (height, content) = match menu.kind {
            MessageMenu::Reactions => (px(38.), self.render_react_picker(row_id, palette, cx)),
            MessageMenu::Actions => self.message_actions(row_id, palette, cx),
        };
        let bottom = viewport.size.height - px(self.bottom_inset) - margin;
        let pointer = menu.position.y - viewport.top();
        let top = if pointer + height <= bottom {
            pointer
        } else {
            pointer - height
        };
        div()
            .id("message-context-backdrop")
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.context_menu = None;
                    cx.notify();
                }),
            )
            .child(
                div()
                    .absolute()
                    .left(left)
                    .top(top.clamp(margin, (bottom - height).max(margin)))
                    .w(width)
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(content),
            )
            .into_any_element()
    }

    fn message_actions(
        &self,
        row_id: RowId,
        palette: Palette,
        cx: &mut Context<Self>,
    ) -> (Pixels, AnyElement) {
        let branch = self
            .branch_points
            .get(&row_id)
            .copied()
            .zip(self.on_branch.clone());
        let count = if branch.is_some() { 3.0 } else { 2.0 };
        let height = tokens::MENU_PAD * 2.0
            + count * tokens::MENU_ROW_HEIGHT
            + (count - 1.0) * tokens::HOVER_TRAY_BTN_GAP;
        (
            px(height + 2.),
            div()
                .id("message-context-menu")
                .test_support()
                .role(Role::Menu)
                .aria_label("Message actions")
                .occlude()
                .w_full()
                .rounded(px(tokens::RADIUS_OVERLAY))
                .popover_surface(palette)
                .p(px(tokens::MENU_PAD))
                .flex()
                .flex_col()
                .gap(px(tokens::HOVER_TRAY_BTN_GAP))
                .child(context_menu_row(
                    "ctx-reply",
                    "Reply",
                    Icon::Reply,
                    palette,
                    cx.listener(move |this, _, window, cx| {
                        this.emit_reply(row_id, window, cx);
                    }),
                ))
                .child(context_menu_row(
                    "ctx-copy",
                    "Copy",
                    Icon::Copy,
                    palette,
                    cx.listener(move |this, _, _, cx| {
                        if let Some(text) = this.message_text(row_id) {
                            cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
                        }
                        this.context_menu = None;
                        cx.notify();
                    }),
                ))
                .when_some(branch, |menu, (server_id, handler)| {
                    menu.child(context_menu_row(
                        "ctx-branch",
                        "Branch from here",
                        Icon::Chat,
                        palette,
                        cx.listener(move |this, _, window, cx| {
                            this.context_menu = None;
                            handler(row_id, server_id, window, cx);
                            cx.notify();
                        }),
                    ))
                })
                .popover_enter("message-menu-enter")
                .into_any_element(),
        )
    }
}

impl Render for Transcript {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = tokens::palette(self.appearance);
        let pad_x = (self.pane_width - tokens::chat_column_width(self.pane_width)) / 2.0;
        let entity = cx.entity();
        let list_element = list(self.list_state.clone(), move |index, window, cx| {
            entity.update(cx, |this, cx| this.render_row(index, window, cx))
        })
        .size_full()
        .px(px(pad_x))
        .pt(px(tokens::TRANSCRIPT_PAD_TOP))
        .pb(px(self.bottom_inset + tokens::TRANSCRIPT_END_GAP));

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
                .bottom(px(self.bottom_inset + tokens::SCROLL_BTN_GAP - rise))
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
            .children(ctx_menu)
            .children(mermaid_modal)
    }
}

fn render_emoji_bubble(id: &'static str, text: &str, marks: Marks) -> AnyElement {
    div()
        .id(id)
        .test_support()
        .role(Role::Group)
        .aria_label(text.trim().to_owned())
        .text_size(px(tokens::FONT_SIZE_EMOJI))
        .line_height(px(tokens::LINE_HEIGHT_EMOJI))
        .child(marks.text(text.trim()))
        .into_any_element()
}

fn render_user_bubble(
    text: &str,
    corners: Corners,
    max_w: f32,
    palette: Palette,
    accent: BotAccent,
    marks: Marks,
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
        .child(marks.text(text))
        .into_any_element()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BubbleFit {
    Hug,
    Media,
    Fill,
}

fn render_assistant_bubble(
    id: impl Into<ElementId>,
    text: &str,
    rendered_blocks: Vec<AnyElement>,
    corners: Corners,
    max_w: f32,
    fit: BubbleFit,
    palette: Palette,
) -> AnyElement {
    div()
        .id(id)
        .test_support()
        .role(Role::Group)
        .aria_label(text.to_owned())
        .min_w_0()
        .max_w(px(max_w))
        .when(fit == BubbleFit::Fill, |d| d.w(px(max_w)))
        .when(fit != BubbleFit::Media, |d| {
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

fn render_assistant_with_cards(
    text: &str,
    parsed_blocks: &[Block],
    rendered_blocks: Vec<AnyElement>,
    args: RowRenderArgs,
) -> AnyElement {
    let mut parts: Vec<AnyElement> = Vec::new();
    let mut prose: Vec<AnyElement> = Vec::new();
    let mut prose_fit = BubbleFit::Hug;
    let bubble_of = |children: Vec<AnyElement>, fit: BubbleFit, part: usize| {
        render_assistant_bubble(
            ("transcript-assistant-part", part),
            "",
            children,
            args.corners,
            args.max_w,
            fit,
            args.palette,
        )
    };
    for (block, element) in parsed_blocks.iter().zip(rendered_blocks) {
        if matches!(
            block.kind,
            BlockKind::Table { .. } | BlockKind::Callout { .. }
        ) {
            if !prose.is_empty() {
                parts.push(bubble_of(
                    std::mem::take(&mut prose),
                    prose_fit,
                    parts.len(),
                ));
            }
            prose_fit = BubbleFit::Hug;
            parts.push(element);
        } else {
            if matches!(block.kind, BlockKind::Code { .. }) {
                prose_fit = BubbleFit::Fill;
            }
            prose.push(element);
        }
    }
    if !prose.is_empty() {
        parts.push(bubble_of(prose, prose_fit, parts.len()));
    }
    div()
        .id("transcript-assistant")
        .test_support()
        .role(Role::Group)
        .aria_label(text.to_owned())
        .min_w_0()
        .flex()
        .flex_col()
        .items_start()
        .gap(px(tokens::MESSAGE_SEGMENT_GAP))
        .children(parts)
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

fn render_failed_row(text: &str, max_w: f32, palette: Palette, marks: Marks) -> impl IntoElement {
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
            .child(marks.text(text)),
    )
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
    zone: Option<&hermes_blocks::TimeZone>,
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
            let label = match zone {
                Some(zone) => hermes_blocks::separator_in(prev_unix, ts, now_unix, zone),
                None => separator_before(prev_unix, ts, now_unix, utc_offset),
            };
            if let Some(label) = label {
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
        DisplayItem::History => ItemKey::History,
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
        Activity::Working { tool } => Some(working_phrase(tool)),
        Activity::Idle | Activity::Streaming | Activity::Blocked => None,
    }
}

fn non_empty_or_thinking(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        THINKING_PHRASE.to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn working_band_center(t: f32) -> Option<f32> {
    let phase = t.rem_euclid(tokens::WORKING_BAND_PERIOD_S) / tokens::WORKING_BAND_TRAVEL_S;
    if phase >= 1.0 {
        return None;
    }
    let eased = phase * phase * (3.0 - 2.0 * phase);
    let span = 1.0 + 2.0 * tokens::WORKING_BAND_HALF_WIDTH;
    Some(eased * span - tokens::WORKING_BAND_HALF_WIDTH)
}

fn band_highlights(
    label: &str,
    center: Option<f32>,
    base: Rgba,
    ground: Rgba,
) -> Vec<(std::ops::Range<usize>, HighlightStyle)> {
    let Some(center) = center else {
        return Vec::new();
    };
    let count = label.chars().count().max(1) as f32;
    label
        .char_indices()
        .enumerate()
        .filter_map(|(i, (start, ch))| {
            let pos = (i as f32 + 0.5) / count;
            let distance = (pos - center).abs() / tokens::WORKING_BAND_HALF_WIDTH;
            (distance < 1.0).then(|| {
                let weight = 0.5 * (1.0 + (std::f32::consts::PI * distance).cos());
                let ink = Rgba {
                    a: base.a + (1.0 - base.a) * weight,
                    ..base
                };
                let style = HighlightStyle {
                    color: Some(
                        Rgba {
                            a: 1.0,
                            ..ground.blend(ink)
                        }
                        .into(),
                    ),
                    ..HighlightStyle::default()
                };
                (start..start + ch.len_utf8(), style)
            })
        })
        .collect()
}

fn format_elapsed(seconds: i64) -> String {
    match seconds {
        0..60 => format!("{seconds}s"),
        60..3600 => format!("{}m", seconds / 60),
        _ => format!("{}h", seconds / 3600),
    }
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
    glyph: AnyElement,
    palette: Palette,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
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
        .child(glyph)
        .into_any_element()
}

fn more_glyph(palette: Palette) -> AnyElement {
    let dot = || {
        div()
            .size(px(tokens::HOVER_TRAY_DOT_SIZE))
            .rounded_full()
            .bg(rgba(palette.icon_secondary))
    };
    div()
        .flex()
        .flex_row()
        .gap(px(tokens::HOVER_TRAY_DOT_GAP))
        .child(dot())
        .child(dot())
        .child(dot())
        .into_any_element()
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
        .h(px(tokens::MENU_ROW_HEIGHT))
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

fn relay_avatar(name: &str, appearance: Appearance) -> AnyElement {
    div()
        .id("transcript-relay-avatar")
        .test_support()
        .size(px(tokens::MESSAGE_AVATAR_SIZE))
        .flex_shrink_0()
        .child(Avatar::themed(
            still(Identity::from_name(name)),
            px(tokens::MESSAGE_AVATAR_SIZE),
            appearance,
        ))
        .into_any_element()
}
