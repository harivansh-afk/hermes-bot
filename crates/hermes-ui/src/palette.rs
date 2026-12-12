use std::future::Future;
use std::ops::Range;
use std::pin::Pin;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::{
    base::{
        RoleOverride,
        input::{InputAccessibility, InputBase, InputEvent, InputState},
        motion::{MotionStatus, Transition, TransitionState},
    },
    prelude::FluentBuilder as _,
    *,
};
use hermes_avatar::{Identity, still};
use hermes_core::{BotSummary, ChatSummary};

use crate::avatar::Avatar;
use crate::avatar_editor::bot_identity;
use crate::form::field_editor_style;
use crate::icon::{Icon, icon, stroked_icon};
use crate::settings::{ThemeMode, keycap};
use crate::sidebar::ClickHandler;
use crate::tokens::px;
use crate::tokens::{self, Appearance, Palette};

const PLACEHOLDER: &str = "Search Bots, chats, messages, settings...";
const SCORE_CONSECUTIVE: i32 = 16;
const SCORE_BOUNDARY: i32 = 12;
const SCORE_PREFIX: i32 = 24;
const SCORE_BASE: i32 = 4;
const DIGIT_SLOTS: usize = 9;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteAction {
    NewBot,
    NewChat,
    ToggleSidebar,
    ToggleDetails,
    Settings,
    Shortcuts,
    SwitchTheme,
    SignOut,
}

impl PaletteAction {
    pub const ALL: [Self; 8] = [
        Self::NewBot,
        Self::NewChat,
        Self::ToggleSidebar,
        Self::ToggleDetails,
        Self::Settings,
        Self::Shortcuts,
        Self::SwitchTheme,
        Self::SignOut,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::NewBot => "New Bot",
            Self::NewChat => "New chat",
            Self::ToggleSidebar => "Toggle sidebar",
            Self::ToggleDetails => "Toggle details",
            Self::Settings => "Settings",
            Self::Shortcuts => "Keyboard shortcuts",
            Self::SwitchTheme => "Switch theme",
            Self::SignOut => "Sign out",
        }
    }

    pub const fn slug(self) -> &'static str {
        match self {
            Self::NewBot => "new-bot",
            Self::NewChat => "new-chat",
            Self::ToggleSidebar => "toggle-sidebar",
            Self::ToggleDetails => "toggle-details",
            Self::Settings => "settings",
            Self::Shortcuts => "shortcuts",
            Self::SwitchTheme => "switch-theme",
            Self::SignOut => "sign-out",
        }
    }

    const fn icon(self) -> Icon {
        match self {
            Self::NewBot => Icon::Plus,
            Self::NewChat => Icon::Chat,
            Self::ToggleSidebar => Icon::Sidebar,
            Self::ToggleDetails => Icon::PanelRight,
            Self::Settings => Icon::Gear,
            Self::Shortcuts => Icon::Keyboard,
            Self::SwitchTheme => Icon::SunMoon,
            Self::SignOut => Icon::SignOut,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PaletteChoice {
    Bot(String),
    Chat {
        profile: String,
        session: String,
    },
    Message {
        profile: String,
        session: String,
        query: String,
        snippet: String,
    },
    Action(PaletteAction),
}

pub struct HistoryHit {
    pub session: String,
    pub title: String,
    pub snippet: String,
    pub date: String,
}

type HistoryReply = Pin<Box<dyn Future<Output = Option<Vec<HistoryHit>>>>>;
pub type HistorySearch = Rc<dyn Fn(String, String) -> HistoryReply>;

#[derive(Default)]
enum History {
    #[default]
    Idle,
    Loading(Task<()>),
    Ready(Vec<HistoryHit>),
    Failed,
}

pub(crate) type PaletteHandler = Rc<dyn Fn(PaletteChoice, &mut Window, &mut App)>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FuzzyMatch {
    pub score: i32,
    pub ranges: Vec<Range<usize>>,
}

pub fn fuzzy_match(query: &str, candidate: &str) -> Option<FuzzyMatch> {
    let needle: Vec<char> = query
        .trim()
        .chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect();
    if needle.is_empty() {
        return Some(FuzzyMatch {
            score: 0,
            ranges: Vec::new(),
        });
    }
    let hay: Vec<(usize, usize, char, bool)> = candidate
        .char_indices()
        .scan(true, |boundary, (start, ch)| {
            let is_boundary = *boundary;
            *boundary = !ch.is_alphanumeric();
            Some((start, start + ch.len_utf8(), ch, is_boundary))
        })
        .collect();
    let mut ranges: Vec<Range<usize>> = Vec::new();
    let mut score = 0_i32;
    let mut last_idx: Option<usize> = None;
    let mut cursor = 0_usize;
    for want in needle {
        let found = hay[cursor..]
            .iter()
            .enumerate()
            .find(|(_, (_, _, ch, _))| ch.to_lowercase().next() == Some(want));
        let (offset, &(start, end, _, is_boundary)) = found?;
        let idx = cursor + offset;
        score += SCORE_BASE;
        if idx == 0 {
            score += SCORE_PREFIX;
        }
        if is_boundary {
            score += SCORE_BOUNDARY;
        }
        if last_idx.is_some_and(|prev| prev + 1 == idx) {
            score += SCORE_CONSECUTIVE;
        }
        push_range(&mut ranges, start..end);
        last_idx = Some(idx);
        cursor = idx + 1;
    }
    score -= candidate.len().min(64) as i32;
    Some(FuzzyMatch { score, ranges })
}

fn push_range(ranges: &mut Vec<Range<usize>>, next: Range<usize>) {
    if let Some(last) = ranges.last_mut()
        && last.end == next.start
    {
        last.end = next.end;
        return;
    }
    ranges.push(next);
}

#[derive(Clone)]
struct ResolvedEntry {
    id: SharedString,
    label: String,
    subtitle: Option<String>,
    ranges: Vec<Range<usize>>,
    choice: PaletteChoice,
    leading: Leading,
}

#[derive(Clone)]
enum Leading {
    Bot(Identity),
    Icon(Icon),
}

struct GroupedEntries {
    bots: Vec<ResolvedEntry>,
    chats: Vec<ResolvedEntry>,
    actions: Vec<ResolvedEntry>,
    messages: Vec<ResolvedEntry>,
    status: Option<&'static str>,
}

impl GroupedEntries {
    fn total(&self) -> usize {
        self.bots.len() + self.chats.len() + self.actions.len() + self.messages.len()
    }

    fn choice_at(&self, index: usize) -> Option<PaletteChoice> {
        self.bots
            .iter()
            .chain(&self.chats)
            .chain(&self.actions)
            .chain(&self.messages)
            .nth(index)
            .map(|e| e.choice.clone())
    }
}

pub(crate) struct CommandPalette {
    profile: Option<String>,
    search: Option<HistorySearch>,
    history: History,
    input: Entity<InputState>,
    bots: Vec<BotSummary>,
    chats: Vec<ChatSummary>,
    theme_mode: ThemeMode,
    appearance: Appearance,
    selected: usize,
    open: bool,
    motion: TransitionState<f32>,
    on_choose: PaletteHandler,
    on_close: ClickHandler,
    on_exited: ClickHandler,
    _subscription: Subscription,
}

pub(crate) struct PaletteSpec {
    pub profile: Option<String>,
    pub search: Option<HistorySearch>,
    pub bots: Vec<BotSummary>,
    pub chats: Vec<ChatSummary>,
    pub theme_mode: ThemeMode,
    pub appearance: Appearance,
    pub on_choose: PaletteHandler,
    pub on_close: ClickHandler,
    pub on_exited: ClickHandler,
}

impl CommandPalette {
    pub(crate) fn new(spec: PaletteSpec, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let appearance = spec.appearance;
        let input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder(PLACEHOLDER);
            state.set_editor_style(field_editor_style(appearance));
            state.set_accessibility(
                InputAccessibility::new(Some(Role::SearchInput))
                    .with_label(Some("Command palette".into()))
                    .with_placeholder(Some(PLACEHOLDER.into()))
                    .with_value_exposed(true),
            );
            state
        });
        let focus = input.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        let subscription = cx.subscribe_in(&input, window, Self::on_input_event);
        let motion = TransitionState::default();
        let _ = motion.sample(0.0, Transition::new(Duration::ZERO), window, cx);
        Self {
            profile: spec.profile,
            search: spec.search,
            history: History::Idle,
            input,
            bots: spec.bots,
            chats: spec.chats,
            theme_mode: spec.theme_mode,
            appearance,
            selected: 0,
            open: true,
            motion,
            on_choose: spec.on_choose,
            on_close: spec.on_close,
            on_exited: spec.on_exited,
            _subscription: subscription,
        }
    }

    pub(crate) fn begin_close(&mut self, cx: &mut Context<Self>) {
        if !self.open {
            return;
        }
        self.open = false;
        self.history = History::Idle;
        cx.notify();
    }

    pub(crate) fn set_appearance(&mut self, appearance: Appearance, cx: &mut Context<Self>) {
        self.appearance = appearance;
        self.input.update(cx, |state, cx| {
            state.set_editor_style(field_editor_style(appearance));
            cx.notify();
        });
        cx.notify();
    }

    pub(crate) fn set_data(
        &mut self,
        bots: Vec<BotSummary>,
        chats: Vec<ChatSummary>,
        theme_mode: ThemeMode,
        profile: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.bots = bots;
        self.chats = chats;
        self.theme_mode = theme_mode;
        if self.profile != profile {
            self.profile = profile;
            self.search_history(cx);
        }
        cx.notify();
    }

    fn on_input_event(
        &mut self,
        _: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => {
                self.search_history(cx);
                cx.notify();
            }
            InputEvent::PressEnter { .. } => self.confirm(window, cx),
            _ => {}
        }
    }

    fn search_history(&mut self, cx: &mut Context<Self>) {
        self.selected = 0;
        self.history = History::Idle;
        let query = self.input.read(cx).value().trim().to_owned();
        let (Some(search), Some(profile)) = (self.search.clone(), self.profile.clone()) else {
            return;
        };
        if query.is_empty() || !self.open {
            return;
        }
        self.history = History::Loading(cx.spawn(async move |weak, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(250))
                .await;
            let reply = search(profile.clone(), query.clone()).await;
            let _ = weak.update(cx, |this, cx| {
                if this.open
                    && this.profile.as_ref() == Some(&profile)
                    && this.input.read(cx).value().trim() == query
                {
                    this.history = reply.map_or(History::Failed, History::Ready);
                    cx.notify();
                }
            });
        }));
    }

    fn resolve(&self, cx: &App) -> GroupedEntries {
        let query = self.input.read(cx).value().to_string();
        let bots = match_bots(&self.bots, &query);
        let profile = self.profile.as_deref().unwrap_or_default();
        let chats = match_chats(&self.chats, &query, profile);
        let actions = match_actions(&query, self.theme_mode);
        let (messages, status) = match &self.history {
            History::Idle => (Vec::new(), None),
            History::Loading(_task) => (Vec::new(), Some("Searching messages…")),
            History::Failed => (Vec::new(), Some("Couldn’t search messages")),
            History::Ready(hits) => (history_entries(hits, profile, query.trim()), None),
        };
        GroupedEntries {
            messages,
            status,
            bots,
            chats,
            actions,
        }
    }

    fn move_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        let total = self.resolve(cx).total();
        if total == 0 {
            self.selected = 0;
            return;
        }
        let current = self.selected.min(total - 1) as isize;
        self.selected = (current + delta).rem_euclid(total as isize) as usize;
        cx.notify();
    }

    pub(crate) fn choose(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index < self.resolve(cx).total() {
            self.selected = index;
            self.confirm(window, cx);
        }
    }

    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.open {
            return;
        }
        let entries = self.resolve(cx);
        let total = entries.total();
        if total == 0 {
            return;
        }
        let idx = self.selected.min(total - 1);
        if let Some(choice) = entries.choice_at(idx) {
            let on_choose = self.on_choose.clone();
            window.defer(cx, move |window, cx| on_choose(choice, window, cx));
        }
    }
}

impl Render for CommandPalette {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let policy = if self.open {
            Transition::new(tokens::DURATION_DIALOG_IN).easing(tokens::EASE_DECEL)
        } else {
            Transition::new(tokens::DURATION_DIALOG_OUT).easing(tokens::EASE_EXIT)
        };
        let target = if self.open { 1.0 } else { 0.0 };
        let sample = self.motion.sample(target, policy, window, cx);
        let progress = sample.value.clamp(0.0, 1.0);
        if !self.open && sample.status == MotionStatus::Finished {
            let on_exited = self.on_exited.clone();
            window.defer(cx, move |window, cx| on_exited(window, cx));
            return div().into_any_element();
        }

        let scale = if cx.reduce_motion() {
            1.0
        } else {
            tokens::DIALOG_CLOSED_SCALE + (1.0 - tokens::DIALOG_CLOSED_SCALE) * progress
        };
        let palette = tokens::palette(self.appearance);
        let viewport = tokens::unzoom_size(window.viewport_size());
        let win_w: f32 = viewport.width.into();
        let win_h: f32 = viewport.height.into();
        let card_w = tokens::PALETTE_WIDTH.min(win_w - 2.0 * tokens::PALETTE_MARGIN_X) * scale;
        let max_h = win_h - 2.0 * tokens::PALETTE_INSET_Y;
        let entries = self.resolve(cx);
        let total = entries.total();
        let active_idx = if total == 0 {
            0
        } else {
            self.selected.min(total - 1)
        };

        let search_row = render_search_bar(&self.input, palette, window, cx);
        let list_body = render_groups(
            entries,
            active_idx,
            self.appearance,
            palette,
            cx.entity(),
            self.on_choose.clone(),
        );
        let dismiss = self.on_close.clone();

        div()
            .id("palette")
            .test_support()
            .role(Role::Dialog)
            .aria_label("Command palette")
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .flex_col()
            .items_center()
            .pt(px(tokens::PALETTE_INSET_Y))
            .bg(rgba(palette.bg_scrim))
            .opacity(progress)
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                match event.keystroke.key.as_str() {
                    "down" => {
                        cx.stop_propagation();
                        this.move_selection(1, cx);
                    }
                    "up" => {
                        cx.stop_propagation();
                        this.move_selection(-1, cx);
                    }
                    "escape" => {
                        cx.stop_propagation();
                        let on_close = this.on_close.clone();
                        window.defer(cx, move |window, cx| on_close(window, cx));
                    }
                    _ => {}
                }
            }))
            .on_mouse_down(MouseButton::Left, move |_, window, cx| dismiss(window, cx))
            .child(
                div()
                    .id("palette-card")
                    .test_support()
                    .w(px(card_w))
                    .max_h(px(max_h))
                    .rounded(px(tokens::RADIUS_PALETTE))
                    .bg(rgb(palette.bg_elevated))
                    .shadow(tokens::modal_shadows(palette))
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(search_row)
                    .child(list_body),
            )
            .into_any_element()
    }
}

fn render_search_bar(
    input: &Entity<InputState>,
    palette: Palette,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    let focused = input.read(cx).focus_handle(cx).is_focused(window);
    let input_entity = input.clone();
    div()
        .id("palette-header")
        .test_support()
        .w_full()
        .h(px(tokens::PALETTE_HEADER_PAD_TOP
            + tokens::PALETTE_INPUT_HEIGHT
            + tokens::PALETTE_HEADER_PAD_BOTTOM))
        .pt(px(tokens::PALETTE_HEADER_PAD_TOP))
        .pb(px(tokens::PALETTE_HEADER_PAD_BOTTOM))
        .pl(px(tokens::PALETTE_HEADER_PAD_LEFT))
        .pr(px(tokens::PALETTE_HEADER_PAD_RIGHT))
        .flex_shrink_0()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(tokens::PALETTE_SEARCH_GAP))
        .child(stroked_icon(
            Icon::Search,
            tokens::PALETTE_SEARCH_ICON_SIZE,
            tokens::PALETTE_SEARCH_ICON_SIZE,
            tokens::ICON_STROKE_BOLD,
            rgba(palette.icon_tertiary),
        ))
        .child(
            InputBase::new("palette-input")
                .semantic_owner(input.entity_id())
                .role(RoleOverride::Presentational)
                .focused(focused)
                .flex_1()
                .min_w_0()
                .h(px(tokens::PALETTE_INPUT_HEIGHT))
                .text_size(px(tokens::PALETTE_INPUT_FONT_SIZE))
                .line_height(px(tokens::PALETTE_INPUT_HEIGHT))
                .text_color(rgb(palette.text_primary))
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    let handle = input_entity.read(cx).focus_handle(cx);
                    window.focus(&handle, cx);
                })
                .child(input.clone()),
        )
}

struct GroupRender<'a> {
    id: &'static str,
    title: &'static str,
    items: Vec<ResolvedEntry>,
    start_idx: usize,
    active_idx: usize,
    appearance: Appearance,
    palette: Palette,
    entity: &'a Entity<CommandPalette>,
    on_choose: &'a PaletteHandler,
}

fn render_groups(
    entries: GroupedEntries,
    active_idx: usize,
    appearance: Appearance,
    palette: Palette,
    entity: Entity<CommandPalette>,
    on_choose: PaletteHandler,
) -> impl IntoElement {
    let mut children = Vec::new();
    let mut offset = 0_usize;
    let groups = [
        ("palette-group-bots", "Bots", entries.bots),
        ("palette-group-chats", "Chats", entries.chats),
        ("palette-group-actions", "Actions", entries.actions),
        ("palette-group-messages", "Messages", entries.messages),
    ];
    for (group_id, title, items) in groups {
        if items.is_empty() {
            continue;
        }
        let count = items.len();
        children.push(
            render_group(GroupRender {
                id: group_id,
                title,
                items,
                start_idx: offset,
                active_idx,
                appearance,
                palette,
                entity: &entity,
                on_choose: &on_choose,
            })
            .into_any_element(),
        );
        offset += count;
    }

    if children.is_empty() || entries.status.is_some() {
        let label = entries.status.unwrap_or("No matches");
        children.push(
            div()
                .id("palette-empty")
                .test_support()
                .role(Role::Status)
                .aria_label(label)
                .w_full()
                .py(px(24.0))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(tokens::FONT_SIZE_SM))
                .line_height(px(tokens::LINE_HEIGHT_SM))
                .text_color(rgba(palette.text_tertiary))
                .child(label)
                .into_any_element(),
        );
    }

    div()
        .id("palette-list")
        .test_support()
        .role(Role::ListBox)
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .px(px(tokens::PALETTE_LIST_INSET))
        .pb(px(tokens::PALETTE_LIST_INSET))
        .flex()
        .flex_col()
        .gap(px(tokens::PALETTE_GROUP_GAP))
        .children(children)
}

fn render_group(spec: GroupRender<'_>) -> impl IntoElement {
    div()
        .id(spec.id)
        .test_support()
        .flex()
        .flex_col()
        .gap(px(tokens::PALETTE_ROW_SPACING))
        .child(
            div()
                .id(SharedString::from(format!("{}-label", spec.id)))
                .test_support()
                .h(px(tokens::PALETTE_LABEL_HEIGHT))
                .px(px(tokens::PALETTE_LABEL_PAD_X))
                .flex()
                .items_center()
                .text_size(px(tokens::FONT_SIZE_SM))
                .line_height(px(tokens::LINE_HEIGHT_SM))
                .text_color(rgba(spec.palette.text_secondary))
                .child(spec.title),
        )
        .children(spec.items.into_iter().enumerate().map(|(i, entry)| {
            let flat_idx = spec.start_idx + i;
            render_row(
                entry,
                flat_idx,
                flat_idx == spec.active_idx,
                spec.appearance,
                spec.palette,
                spec.entity.clone(),
                spec.on_choose.clone(),
            )
        }))
}

fn render_row(
    entry: ResolvedEntry,
    flat_idx: usize,
    selected: bool,
    appearance: Appearance,
    palette: Palette,
    entity: Entity<CommandPalette>,
    on_choose: PaletteHandler,
) -> impl IntoElement {
    let leading = match entry.leading {
        Leading::Bot(identity) => Avatar::themed(
            still(identity),
            px(tokens::PALETTE_LEADING_SLOT),
            appearance,
        )
        .into_any_element(),
        Leading::Icon(kind) => div()
            .w(px(tokens::PALETTE_LEADING_SLOT))
            .h(px(tokens::PALETTE_LEADING_SLOT))
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .child(icon(
                kind,
                tokens::PALETTE_ICON_SIZE,
                tokens::PALETTE_ICON_SIZE,
                rgba(palette.icon_secondary),
            ))
            .into_any_element(),
    };
    let leading = div()
        .id(SharedString::from(format!("{}-leading", entry.id)))
        .test_support()
        .flex_shrink_0()
        .child(leading);
    let title_id = SharedString::from(format!("{}-title", entry.id));
    let subtitle_id = SharedString::from(format!("{}-subtitle", entry.id));
    let hint = (flat_idx < DIGIT_SLOTS).then(|| {
        div()
            .id(SharedString::from(format!("{}-hint", entry.id)))
            .test_support()
            .flex_shrink_0()
            .flex()
            .gap(px(tokens::KEYCAP_GAP))
            .child(keycap(format!("{}-hint-cmd", entry.id), "⌘", palette))
            .child(keycap(
                format!("{}-hint-digit", entry.id),
                (flat_idx + 1).to_string(),
                palette,
            ))
    });
    let highlighted = emphasised_label(&entry.label, &entry.ranges, palette);
    let choice = entry.choice;
    let aria = entry.label.clone();

    div()
        .id(entry.id)
        .test_support()
        .role(Role::ListItem)
        .aria_label(aria)
        .aria_selected(selected)
        .w_full()
        .h(px(tokens::PALETTE_ROW_HEIGHT))
        .px(px(tokens::PALETTE_ROW_PAD_X))
        .rounded(px(tokens::RADIUS_PALETTE_ROW))
        .cursor_pointer()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(tokens::PALETTE_ROW_GAP))
        .when(selected, |d| d.bg(rgba(palette.bg_active)))
        .on_hover(move |&hovered, _, cx| {
            if hovered {
                entity.update(cx, |this, cx| {
                    if this.selected != flat_idx {
                        this.selected = flat_idx;
                        cx.notify();
                    }
                });
            }
        })
        .on_click(move |_, window, cx| on_choose(choice.clone(), window, cx))
        .child(leading)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .id(title_id)
                        .test_support()
                        .min_w_0()
                        .truncate()
                        .text_size(px(tokens::FONT_SIZE_LG))
                        .line_height(px(tokens::PALETTE_TITLE_LINE_HEIGHT))
                        .text_color(rgb(palette.text_primary))
                        .child(highlighted),
                )
                .when_some(entry.subtitle, |d, sub| {
                    d.child(
                        div()
                            .id(subtitle_id)
                            .test_support()
                            .min_w_0()
                            .truncate()
                            .text_size(px(tokens::PALETTE_SUBTITLE_FONT_SIZE))
                            .line_height(px(tokens::PALETTE_SUBTITLE_LINE_HEIGHT))
                            .text_color(rgba(palette.text_tertiary))
                            .child(sub),
                    )
                }),
        )
        .children(hint)
}

fn emphasised_label(text: &str, ranges: &[Range<usize>], palette: Palette) -> StyledText {
    if ranges.is_empty() {
        return StyledText::new(text.to_owned());
    }
    let style = HighlightStyle {
        color: Some(rgb(palette.accent_primary).into()),
        font_weight: Some(FontWeight::SEMIBOLD),
        ..Default::default()
    };
    let runs = ranges.iter().cloned().map(|range| (range, style));
    StyledText::new(text.to_owned()).with_highlights(runs)
}

fn match_bots(bots: &[BotSummary], query: &str) -> Vec<ResolvedEntry> {
    let mut scored: Vec<(i32, usize, ResolvedEntry)> = bots
        .iter()
        .enumerate()
        .filter_map(|(ord, bot)| {
            let matched = fuzzy_match(query, &bot.name)?;
            Some((
                matched.score,
                ord,
                ResolvedEntry {
                    id: SharedString::from(format!("palette-item-bot-{}", bot.profile)),
                    label: bot.name.clone(),
                    subtitle: None,
                    ranges: matched.ranges,
                    choice: PaletteChoice::Bot(bot.profile.clone()),
                    leading: Leading::Bot(bot_identity(bot)),
                },
            ))
        })
        .collect();
    if !query.trim().is_empty() {
        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    }
    scored.into_iter().map(|(_, _, entry)| entry).collect()
}

fn history_entries(hits: &[HistoryHit], profile: &str, query: &str) -> Vec<ResolvedEntry> {
    hits.iter()
        .enumerate()
        .map(|(index, hit)| {
            let snippet = hit.snippet.replace(">>>", "").replace("<<<", "");
            let term = hit
                .snippet
                .split_once(">>>")
                .and_then(|(_, rest)| rest.split_once("<<<"))
                .map(|(marked, _)| marked)
                .filter(|s| !s.is_empty())
                .unwrap_or(query);
            ResolvedEntry {
                id: format!("palette-message-{index}").into(),
                label: format!("{profile} · {}  {}", hit.title, hit.date),
                subtitle: Some(snippet.clone()),
                ranges: Vec::new(),
                choice: PaletteChoice::Message {
                    profile: profile.to_owned(),
                    session: hit.session.clone(),
                    query: term.to_owned(),
                    snippet,
                },
                leading: Leading::Icon(Icon::Chat),
            }
        })
        .collect()
}

fn match_chats(chats: &[ChatSummary], query: &str, profile: &str) -> Vec<ResolvedEntry> {
    let mut scored: Vec<(i32, usize, ResolvedEntry)> = chats
        .iter()
        .enumerate()
        .filter_map(|(ord, chat)| {
            let matched = fuzzy_match(query, &chat.title)?;
            let subtitle = (!chat.preview.is_empty()).then(|| chat.preview.clone());
            Some((
                matched.score,
                ord,
                ResolvedEntry {
                    id: SharedString::from(format!("palette-item-chat-{}", chat.id)),
                    label: chat.title.clone(),
                    subtitle,
                    ranges: matched.ranges,
                    choice: PaletteChoice::Chat {
                        profile: profile.to_owned(),
                        session: chat.id.clone(),
                    },
                    leading: Leading::Icon(Icon::Chat),
                },
            ))
        })
        .collect();
    if !query.trim().is_empty() {
        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    }
    scored.into_iter().map(|(_, _, entry)| entry).collect()
}

fn match_actions(query: &str, theme_mode: ThemeMode) -> Vec<ResolvedEntry> {
    let mut scored: Vec<(i32, usize, ResolvedEntry)> = PaletteAction::ALL
        .into_iter()
        .enumerate()
        .filter_map(|(ord, action)| {
            let matched = fuzzy_match(query, action.label())?;
            let subtitle = (action == PaletteAction::SwitchTheme)
                .then(|| format!("Current: {}", theme_mode.label()));
            Some((
                matched.score,
                ord,
                ResolvedEntry {
                    id: SharedString::from(format!("palette-item-action-{}", action.slug())),
                    label: action.label().to_owned(),
                    subtitle,
                    ranges: matched.ranges,
                    choice: PaletteChoice::Action(action),
                    leading: Leading::Icon(action.icon()),
                },
            ))
        })
        .collect();
    if !query.trim().is_empty() {
        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    }
    scored.into_iter().map(|(_, _, entry)| entry).collect()
}

#[cfg(test)]
mod tests {
    use super::{HistoryHit, PaletteChoice, fuzzy_match, history_entries};

    #[test]
    fn server_matches_keep_the_profile_and_session_even_when_titles_repeat() {
        let hits = ["one", "two"].map(|session| HistoryHit {
            session: session.into(),
            title: "Chat".into(),
            snippet: "hello >>>fixture<<< fox".into(),
            date: "2026-12-11".into(),
        });
        let entries = history_entries(&hits, "selected", "fixture*");
        assert_eq!(entries[1].subtitle.as_deref(), Some("hello fixture fox"));
        assert_eq!(
            entries[1].choice,
            PaletteChoice::Message {
                profile: "selected".into(),
                session: "two".into(),
                query: "fixture".into(),
                snippet: "hello fixture fox".into(),
            }
        );
    }

    #[test]
    fn fuzzy_match_finds_subsequences_merges_ranges_and_ranks_prefixes_higher() {
        let exact = fuzzy_match("ken", "Kenny").expect("prefix matches");
        assert_eq!(exact.ranges, vec![0..3]);
        let scattered = fuzzy_match("ken", "aK_e_n_z").expect("scattered matches");
        assert_eq!(scattered.ranges, vec![1..2, 3..4, 5..6]);
        assert!(exact.score > scattered.score);
        let non_prefix = fuzzy_match("ken", "a Ken").expect("non-prefix matches");
        assert!(exact.score > non_prefix.score);
        assert!(fuzzy_match("xyz", "Kenny").is_none());
        let empty = fuzzy_match("   ", "Kenny").expect("empty matches");
        assert!(empty.ranges.is_empty());
    }
}
