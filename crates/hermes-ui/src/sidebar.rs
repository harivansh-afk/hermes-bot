use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::{
    base::{
        RoleOverride,
        input::{InputBase, InputState},
    },
    prelude::FluentBuilder as _,
    *,
};
use hermes_avatar::{AvatarRig, Look, State, still};
use hermes_core::{Activity, Attention, BotSummary, ChatSummary};

use crate::avatar::Avatar;
use crate::avatar_editor::{bot_identity, bot_look};
use crate::icon::{Icon, icon};
use crate::motion::{RoundButton, round_button};
use crate::tokens::px;
use crate::tokens::{self, Appearance, Palette};

pub type SelectBotHandler = Rc<dyn Fn(&str, &mut Window, &mut App)>;
pub type ClickHandler = Rc<dyn Fn(&mut Window, &mut App)>;
pub type SelectChatHandler = Rc<dyn Fn(&str, &str, &mut Window, &mut App)>;
pub type CreateChatHandler = Rc<dyn Fn(&str, &mut Window, &mut App)>;
pub type RenameChatHandler = Rc<dyn Fn(&str, &str, &str, &mut Window, &mut App)>;
pub type PinChatHandler = Rc<dyn Fn(&str, &str, bool, &mut Window, &mut App)>;
pub type MarkChatUnreadHandler = Rc<dyn Fn(&str, &str, bool, &mut Window, &mut App)>;
pub type DeleteChatHandler = Rc<dyn Fn(&str, &str, &mut Window, &mut App)>;
pub type PinBotHandler = Rc<dyn Fn(&str, Option<u64>, &mut Window, &mut App)>;
pub type UnpinBotHandler = Rc<dyn Fn(&str, &mut Window, &mut App)>;
pub type MoveBotSectionHandler =
    Rc<dyn Fn(&str, Option<&str>, Option<&str>, &mut Window, &mut App)>;
pub type BotProfileHandler = Rc<dyn Fn(&str, &mut Window, &mut App)>;
pub type MarkBotUnreadHandler = Rc<dyn Fn(&str, bool, &mut Window, &mut App)>;
pub type RenameBotHandler = Rc<dyn Fn(&str, &str, &mut Window, &mut App)>;
pub type SaveLookHandler = Rc<dyn Fn(&str, BotLook, &mut Window, &mut App)>;
pub type MessageSearchHandler = Rc<dyn Fn(&str, &mut Window, &mut App)>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BotLook {
    pub shape: String,
    pub desktop_shape: String,
    pub color: String,
}

impl From<Look> for BotLook {
    fn from(look: Look) -> Self {
        Self {
            shape: look.shape.as_str().to_owned(),
            desktop_shape: look.nearest_desktop_shape().to_owned(),
            color: look.color.as_str().to_owned(),
        }
    }
}

pub(crate) type DragStartHandler = Rc<dyn Fn(Point<Pixels>, &mut Window, &mut App)>;
pub(crate) type BotContextHandler = Rc<dyn Fn(BotSummary, Point<Pixels>, &mut Window, &mut App)>;
pub(crate) type ChatContextHandler =
    Rc<dyn Fn(String, ChatSummary, Point<Pixels>, &mut Window, &mut App)>;
pub(crate) type SectionContextHandler = Rc<dyn Fn(String, Point<Pixels>, &mut Window, &mut App)>;
pub(crate) type SectionToggleHandler = Rc<dyn Fn(&str, &mut Window, &mut App)>;
pub(crate) type DropBotHandler = Rc<dyn Fn(DraggedBot, DropTarget, &mut Window, &mut App)>;
pub(crate) type DropHoverHandler = Rc<dyn Fn(Option<DropTarget>, &mut Window, &mut App)>;

#[derive(Default, Clone)]
pub struct SidebarActions {
    pub on_select_chat: Option<SelectChatHandler>,
    pub on_create_chat: Option<CreateChatHandler>,
    pub on_rename_chat: Option<RenameChatHandler>,
    pub on_pin_chat: Option<PinChatHandler>,
    pub on_mark_chat_unread: Option<MarkChatUnreadHandler>,
    pub on_delete_chat: Option<DeleteChatHandler>,
    pub on_pin_bot: Option<PinBotHandler>,
    pub on_unpin_bot: Option<UnpinBotHandler>,
    pub on_move_bot_section: Option<MoveBotSectionHandler>,
    pub on_hide_bot: Option<BotProfileHandler>,
    pub on_show_bot: Option<BotProfileHandler>,
    pub on_rename_bot: Option<RenameBotHandler>,
    pub on_mark_bot_unread: Option<MarkBotUnreadHandler>,
    pub on_delete_bot: Option<BotProfileHandler>,
    pub on_save_look: Option<SaveLookHandler>,
    pub on_message_search: Option<MessageSearchHandler>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageSearchHit {
    pub profile: String,
    pub session_id: String,
    pub title: String,
    pub snippet: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DraggedBot {
    pub profile: String,
    pub name: String,
    pub look: Look,
    pub was_pinned: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DropTarget {
    PinAt(usize),
    PinEmpty,
    Section(String),
    Uncategorized,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum InlineRenameTarget {
    Chat { profile: String, session_id: String },
    Bot { profile: String },
    Section { name: String },
}

pub(crate) struct InlineRename<'a> {
    pub target: &'a InlineRenameTarget,
    pub input: &'a Entity<InputState>,
}

struct CachedAvatar {
    rig: Rc<RefCell<AvatarRig>>,
    view: AnyView,
    size_px: f32,
    appearance: Appearance,
    last_state: State,
}

#[derive(Default)]
pub(crate) struct SidebarAvatars {
    entries: HashMap<String, CachedAvatar>,
    appearance: Rc<Cell<Appearance>>,
}

impl SidebarAvatars {
    pub(crate) fn set_appearance(&self, appearance: Appearance) {
        self.appearance.set(appearance);
    }

    pub(crate) fn appearance_cell(&self) -> Rc<Cell<Appearance>> {
        self.appearance.clone()
    }
    pub(crate) fn view_for(
        &mut self,
        bot: &BotSummary,
        size_px: f32,
        appearance: Appearance,
        cx: &mut App,
    ) -> AnyView {
        let identity = bot_identity(bot);
        let state = activity_to_avatar_state(&bot.activity);
        if let Some(entry) = self.entries.get_mut(&bot.profile) {
            let state_changed = entry.last_state != state;
            {
                let mut rig = entry.rig.borrow_mut();
                rig.set_identity(identity);
                if state_changed {
                    rig.set_state(state);
                }
            }
            if state_changed || entry.size_px != size_px || entry.appearance != appearance {
                entry.last_state = state;
                entry.size_px = size_px;
                entry.appearance = appearance;
                entry.view = Avatar::animated(entry.rig.clone(), px(size_px), appearance, cx);
            }
            return entry.view.clone();
        }
        let mut rig = AvatarRig::new(identity);
        rig.set_state(state);
        let rig = Rc::new(RefCell::new(rig));
        let view = Avatar::animated(rig.clone(), px(size_px), appearance, cx);
        self.entries.insert(
            bot.profile.clone(),
            CachedAvatar {
                rig,
                view: view.clone(),
                size_px,
                appearance,
                last_state: state,
            },
        );
        view
    }

    pub(crate) fn retain_visible(&mut self, visible: &HashSet<String>) {
        self.entries.retain(|profile, _| visible.contains(profile));
    }

    pub(crate) fn count(&self) -> usize {
        self.entries.len()
    }

    pub(crate) fn any_idle_animating(&self) -> bool {
        self.entries.values().any(|entry| {
            let rig = entry.rig.borrow();
            rig.state() == State::Idle && rig.is_animating()
        })
    }
}

struct BotDragGhost {
    name: String,
    look: Look,
    profile: String,
    appearance: Rc<Cell<Appearance>>,
}

impl Render for BotDragGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let appearance = self.appearance.get();
        let palette = tokens::palette(appearance);
        let pose = still(self.look.into_identity(&self.profile));
        div()
            .id("drag-ghost")
            .test_support()
            .px(px(10.0))
            .py(px(6.0))
            .rounded(px(tokens::RADIUS_ROW))
            .bg(rgb(palette.bg_elevated))
            .border(px(tokens::BORDER_HAIRLINE))
            .border_color(rgba(palette.border_secondary))
            .shadow(tokens::popover_shadows(palette))
            .opacity(0.92)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .child(Avatar::themed(pose, px(24.0), appearance))
            .child(
                div()
                    .text_size(px(tokens::FONT_SIZE_SM))
                    .line_height(px(tokens::LINE_HEIGHT_SM))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(palette.text_primary))
                    .child(self.name.clone()),
            )
    }
}

const SECONDS_PER_DAY: i64 = 86_400;
const SECONDS_PER_HOUR: i64 = 3_600;
const SECONDS_PER_MINUTE: i64 = 60;
const HOURS_HALF_DAY: i64 = 12;
const DAYS_IN_WEEK: i64 = 7;
const WEEKDAYS: [&str; 7] = [
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
];
const NO_MATCHES: &str = "No Bots found";
const BOT_CHAT_TITLE: &str = "Bot Chat";
const NEW_CHAT_FALLBACK: &str = "New chat";
const RAIL_TOOLTIP_DELAY: Duration = Duration::from_millis(120);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FooterRow {
    Plugins,
    Account,
}

pub(crate) struct Sidebar<'a> {
    pub bots: &'a [BotSummary],
    pub selected: Option<&'a str>,
    pub chats: &'a [ChatSummary],
    pub selected_chat: Option<&'a str>,
    pub message_hits: &'a [MessageSearchHit],
    pub active_footer: Option<FooterRow>,
    pub search: &'a Entity<InputState>,
    pub account: &'a str,
    pub appearance: Appearance,
    pub width: f32,
    pub rail: bool,
    pub now_unix: i64,
    pub utc_offset: i64,
    pub collapsed_sections: &'a HashSet<String>,
    pub hidden_expanded: bool,
    pub inline_rename: Option<InlineRename<'a>>,
    pub drop_hover: Option<&'a DropTarget>,
    pub avatars: &'a mut SidebarAvatars,
    pub on_select: SelectBotHandler,
    pub on_rail_select: SelectBotHandler,
    pub on_select_chat: SelectChatHandler,
    pub on_create_chat: CreateChatHandler,
    pub on_new_bot: ClickHandler,
    pub on_toggle_compact: ClickHandler,
    pub on_plugins: ClickHandler,
    pub on_account: ClickHandler,
    pub on_resize_start: DragStartHandler,
    pub on_bot_context: BotContextHandler,
    pub on_chat_context: ChatContextHandler,
    pub on_section_context: SectionContextHandler,
    pub on_toggle_section: SectionToggleHandler,
    pub on_toggle_hidden: ClickHandler,
    pub on_unhide_bot: BotProfileHandler,
    pub on_drop_bot: DropBotHandler,
    pub on_drop_hover: DropHoverHandler,
}

struct RailTooltip {
    name: String,
    palette: Palette,
}

impl Render for RailTooltip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("rail-tooltip")
            .test_support()
            .role(Role::Tooltip)
            .aria_label(self.name.clone())
            .ml(px(tokens::TOOLTIP_OFFSET_X))
            .px(px(tokens::TOOLTIP_PAD_X))
            .py(px(tokens::TOOLTIP_PAD_Y))
            .rounded(px(tokens::RADIUS_SM))
            .bg(rgb(self.palette.bg_elevated))
            .border(px(tokens::BORDER_HAIRLINE))
            .border_color(rgba(self.palette.border_secondary))
            .shadow(tokens::inline_shadows(self.palette))
            .text_size(px(tokens::FONT_SIZE_XS))
            .line_height(px(tokens::LINE_HEIGHT_XS))
            .text_color(rgb(self.palette.text_primary))
            .whitespace_nowrap()
            .child(self.name.clone())
    }
}

pub(crate) fn activity_to_avatar_state(activity: &Activity) -> State {
    match activity {
        Activity::Idle => State::Idle,
        Activity::Thinking { .. } => State::Thinking,
        Activity::Working { .. } | Activity::Streaming => State::Working,
        Activity::Blocked => State::Blocked,
    }
}

pub(crate) fn visible_chats_for_selected(chats: &[ChatSummary], query: &str) -> Vec<ChatSummary> {
    let mut list: Vec<ChatSummary> = chats
        .iter()
        .filter(|chat| chat.is_chat())
        .filter(|chat| query.is_empty() || chat_matches_query(chat, query))
        .cloned()
        .collect();
    if query.is_empty() && !list.iter().any(|c| c.is_bot_chat) {
        list.insert(
            0,
            ChatSummary {
                id: "bot-chat".to_owned(),
                title: BOT_CHAT_TITLE.to_owned(),
                preview: String::new(),
                last_active_unix: None,
                pinned: false,
                unread: false,
                running: false,
                is_bot_chat: true,
                model: String::new(),
                source: String::new(),
            },
        );
    }
    list
}

fn chat_matches_query(chat: &ChatSummary, query: &str) -> bool {
    let title = if chat.is_bot_chat {
        BOT_CHAT_TITLE
    } else if chat.title.is_empty() {
        NEW_CHAT_FALLBACK
    } else {
        chat.title.as_str()
    };
    title.to_lowercase().contains(query) || chat.preview.to_lowercase().contains(query)
}

pub(crate) fn roster_order<'a>(
    bots: impl IntoIterator<Item = &'a BotSummary>,
) -> (Vec<&'a BotSummary>, Vec<&'a BotSummary>) {
    let (mut pinned, mut unpinned): (Vec<&BotSummary>, Vec<&BotSummary>) =
        bots.into_iter().partition(|bot| bot.pinned);
    pinned.sort_by(|a, b| {
        a.pin_order
            .unwrap_or(u64::MAX)
            .cmp(&b.pin_order.unwrap_or(u64::MAX))
            .then_with(|| a.profile.cmp(&b.profile))
    });
    let mut sections: Vec<&str> = Vec::new();
    for section in unpinned.iter().filter_map(|bot| bot.section.as_deref()) {
        if !sections.contains(&section) {
            sections.push(section);
        }
    }
    unpinned.sort_by_key(|bot| {
        bot.section
            .as_deref()
            .and_then(|section| sections.iter().position(|s| *s == section))
            .unwrap_or(sections.len())
    });
    (pinned, unpinned)
}

pub(crate) fn sidebar(
    mut props: Sidebar<'_>,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    props.avatars.set_appearance(props.appearance);
    let palette = tokens::palette(props.appearance);
    let query = if props.rail {
        String::new()
    } else {
        props.search.read(cx).value().trim().to_lowercase()
    };
    let mut visible_profiles = HashSet::new();

    let visible_bots: Vec<BotSummary> = props
        .bots
        .iter()
        .filter(|bot| !bot.hidden)
        .filter(|bot| matches_query(bot, props.selected, props.chats, &query))
        .cloned()
        .collect();
    let hidden_bots: Vec<BotSummary> = props
        .bots
        .iter()
        .filter(|bot| bot.hidden)
        .filter(|bot| query.is_empty() || matches_query(bot, props.selected, props.chats, &query))
        .cloned()
        .collect();

    let (pinned, unpinned) = roster_order(&visible_bots);
    let no_matches = visible_bots.is_empty() && props.message_hits.is_empty() && !query.is_empty();

    let header = sidebar_header(
        props.rail,
        palette,
        props.on_toggle_compact.clone(),
        props.on_new_bot.clone(),
        window,
        cx,
    );
    let search = (!props.rail).then(|| search_field(props.search, palette, window, cx));
    let roster = if props.rail {
        rail_roster(
            &pinned,
            &unpinned,
            &mut props,
            &mut visible_profiles,
            palette,
            cx,
        )
        .into_any_element()
    } else {
        let mut pass = RosterPass {
            props: &mut props,
            query: &query,
            visible: &mut visible_profiles,
            palette,
        };
        expanded_roster(
            &mut pass,
            &pinned,
            &unpinned,
            &hidden_bots,
            no_matches,
            window,
            cx,
        )
        .into_any_element()
    };
    props.avatars.retain_visible(&visible_profiles);

    let footer = if props.rail {
        rail_footer(&props, palette, window, cx).into_any_element()
    } else {
        expanded_footer(
            props.active_footer,
            props.account,
            palette,
            props.on_plugins,
            props.on_account,
        )
        .into_any_element()
    };
    let on_resize_start = props.on_resize_start;

    div()
        .id("sidebar")
        .test_support()
        .relative()
        .w(px(props.width))
        .h_full()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .bg(rgb(palette.bg_sidebar))
        .child(header)
        .children(search)
        .child(roster)
        .child(footer)
        .child(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .right_0()
                .w(px(tokens::BORDER_HAIRLINE))
                .bg(rgba(palette.border_tertiary)),
        )
        .child(
            div()
                .id("sidebar-resizer")
                .test_support()
                .absolute()
                .top_0()
                .bottom_0()
                .right(px(-(tokens::SIDEBAR_RESIZER_WIDTH / 2.0)))
                .w(px(tokens::SIDEBAR_RESIZER_WIDTH))
                .cursor(CursorStyle::ResizeLeftRight)
                .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                    on_resize_start(event.position, window, cx);
                }),
        )
}

fn matches_query(
    bot: &BotSummary,
    selected: Option<&str>,
    chats: &[ChatSummary],
    query: &str,
) -> bool {
    if query.is_empty() {
        return true;
    }
    if bot.name.to_lowercase().contains(query) || bot.preview.to_lowercase().contains(query) {
        return true;
    }
    selected == Some(bot.profile.as_str())
        && chats
            .iter()
            .filter(|c| c.is_chat())
            .any(|c| chat_matches_query(c, query))
}

fn sidebar_header(
    rail: bool,
    palette: Palette,
    on_toggle_compact: ClickHandler,
    on_new_bot: ClickHandler,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let toggle_btn = round_button(
        RoundButton {
            id: "sidebar-toggle",
            label: "Toggle compact sidebar".into(),
            size: tokens::SIDEBAR_HEADER_BUTTON_SIZE,
            bg: transparent_black(),
            hover_bg: rgba(palette.bg_hover).into(),
            border: None,
            shadows: Vec::new(),
            enabled: true,
        },
        icon(
            Icon::Sidebar,
            tokens::SIDEBAR_HEADER_ICON_SIZE,
            tokens::SIDEBAR_HEADER_ICON_SIZE,
            rgba(palette.icon_secondary),
        ),
        Some(Box::new(move |window, cx| on_toggle_compact(window, cx))),
        window,
        cx,
    );

    if rail {
        return div()
            .id("sidebar-titlebar")
            .test_support()
            .pt(px(tokens::SIDEBAR_CHROME_HEIGHT))
            .pb(px(tokens::ROSTER_ROW_PAD))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .items_center()
            .child(toggle_btn)
            .into_any_element();
    }

    let new_bot_btn = elevated_round_button(
        "sidebar-new-bot",
        "New Bot",
        icon(
            Icon::Plus,
            tokens::SIDEBAR_HEADER_ICON_SIZE,
            tokens::SIDEBAR_HEADER_ICON_SIZE,
            rgba(palette.icon_primary),
        ),
        palette,
        on_new_bot,
        window,
        cx,
    );

    div()
        .id("sidebar-titlebar")
        .test_support()
        .h(px(tokens::SIDEBAR_CHROME_HEIGHT))
        .px(px(tokens::SIDEBAR_PAD_X))
        .flex_shrink_0()
        .flex()
        .flex_row()
        .items_center()
        .justify_end()
        .gap(px(tokens::SIDEBAR_HEADER_BUTTON_GAP))
        .child(toggle_btn)
        .child(new_bot_btn)
        .into_any_element()
}

pub(crate) fn elevated_round_button(
    id: &'static str,
    label: &'static str,
    glyph: Svg,
    palette: Palette,
    on_click: ClickHandler,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    round_button(
        RoundButton {
            id,
            label: label.into(),
            size: tokens::SIDEBAR_HEADER_BUTTON_SIZE,
            bg: rgb(palette.bg_elevated).into(),
            hover_bg: rgb(palette.bg_elevated_hover).into(),
            border: Some(rgba(palette.border_tertiary).into()),
            shadows: tokens::control_shadows(palette),
            enabled: true,
        },
        glyph,
        Some(Box::new(move |window, cx| on_click(window, cx))),
        window,
        cx,
    )
}

struct RosterPass<'a, 'b> {
    props: &'a mut Sidebar<'b>,
    query: &'a str,
    visible: &'a mut HashSet<String>,
    palette: Palette,
}

fn expanded_roster(
    pass: &mut RosterPass<'_, '_>,
    pinned: &[&BotSummary],
    unpinned: &[&BotSummary],
    hidden: &[BotSummary],
    no_matches: bool,
    window: &Window,
    cx: &mut App,
) -> impl IntoElement {
    let palette = pass.palette;
    let dragging = cx.has_active_drag() || pass.props.drop_hover.is_some();
    let pinned_selected = pinned
        .iter()
        .find(|bot| pass.props.selected == Some(bot.profile.as_str()))
        .map(|bot| bot.profile.clone());

    let pinned_el = if !pinned.is_empty() {
        Some(pinned_grid(pinned, pass.props, pass.visible, palette, cx).into_any_element())
    } else if dragging {
        Some(empty_pin_drop_zone(pass.props, palette).into_any_element())
    } else {
        None
    };

    let pinned_chats = pinned_selected.as_deref().map(|profile| {
        nested_chat_list(profile, pass.props, pass.query, palette, window, cx).into_any_element()
    });

    let sections_el = build_unpinned_sections(unpinned, pass, window, cx);

    let message_results =
        (!pass.query.is_empty() && !pass.props.message_hits.is_empty()).then(|| {
            message_search_group(
                pass.props.message_hits,
                palette,
                pass.props.on_select_chat.clone(),
            )
            .into_any_element()
        });

    let hidden_el = (!hidden.is_empty())
        .then(|| hidden_group(hidden, pass.props, pass.visible, palette, cx).into_any_element());

    div()
        .id("sidebar-roster")
        .test_support()
        .mt(px(tokens::ROSTER_TOP_MARGIN))
        .px(px(tokens::SIDEBAR_PAD_X))
        .pb(px(tokens::SIDEBAR_PAD_X))
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .children(pinned_el)
        .children(pinned_chats)
        .child(sections_el)
        .children(message_results)
        .when(no_matches, |d| {
            d.child(
                div()
                    .id("sidebar-no-matches")
                    .test_support()
                    .px(px(tokens::ROSTER_ROW_PAD))
                    .py(px(tokens::ROSTER_ROW_PAD))
                    .text_size(px(tokens::FONT_SIZE_SM))
                    .line_height(px(tokens::LINE_HEIGHT_SM))
                    .text_color(rgba(palette.text_quaternary))
                    .child(NO_MATCHES),
            )
        })
        .children(hidden_el)
}

fn empty_pin_drop_zone(props: &Sidebar<'_>, palette: Palette) -> impl IntoElement {
    let active = props.drop_hover == Some(&DropTarget::PinEmpty);
    let on_drop = props.on_drop_bot.clone();
    let on_hover = props.on_drop_hover.clone();
    div()
        .id("sidebar-pin-drop-zone")
        .test_support()
        .w_full()
        .h(px(tokens::PIN_DROP_ZONE_HEIGHT))
        .mb(px(tokens::PINNED_BOTTOM_PAD))
        .rounded(px(tokens::RADIUS_ROW))
        .border(px(tokens::BORDER_CONTROL))
        .border_color(if active {
            rgb(palette.accent_primary)
        } else {
            rgba(palette.border_primary)
        })
        .when(active, |d| d.bg(rgba(palette.bg_hover)))
        .drag_over::<DraggedBot>(move |style, _, _, _| {
            style
                .border_color(rgb(palette.accent_primary))
                .bg(rgba(palette.bg_hover))
        })
        .on_drag_move::<DraggedBot>(move |event, window, cx| {
            if event.bounds.contains(&event.event.position) {
                on_hover(Some(DropTarget::PinEmpty), window, cx);
            }
        })
        .on_drop::<DraggedBot>(move |drag, window, cx| {
            on_drop(drag.clone(), DropTarget::PinEmpty, window, cx);
        })
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(tokens::FONT_SIZE_XS))
        .line_height(px(tokens::LINE_HEIGHT_XS))
        .text_color(rgba(palette.text_secondary))
        .child("Drop here to pin")
}

fn pinned_grid(
    pinned: &[&BotSummary],
    props: &mut Sidebar<'_>,
    visible_profiles: &mut HashSet<String>,
    palette: Palette,
    cx: &mut App,
) -> impl IntoElement {
    let tiles: Vec<AnyElement> = pinned
        .iter()
        .enumerate()
        .map(|(index, bot)| {
            visible_profiles.insert(bot.profile.clone());
            pinned_tile(bot, index, props, palette, cx).into_any_element()
        })
        .collect();
    div()
        .id("sidebar-pinned")
        .test_support()
        .w_full()
        .pb(px(tokens::PINNED_BOTTOM_PAD))
        .grid()
        .grid_cols(tokens::PINNED_COLS)
        .gap_x(px(tokens::PINNED_COL_GAP))
        .gap_y(px(tokens::PINNED_ROW_GAP))
        .children(tiles)
}

fn pinned_tile(
    bot: &BotSummary,
    index: usize,
    props: &mut Sidebar<'_>,
    palette: Palette,
    cx: &mut App,
) -> impl IntoElement {
    let selected = props.selected == Some(bot.profile.as_str());
    let avatar_view = props
        .avatars
        .view_for(bot, tokens::PINNED_AVATAR_SIZE, props.appearance, cx);
    let profile = bot.profile.clone();
    let bot_for_ctx = bot.clone();
    let on_select = props.on_select.clone();
    let on_ctx = props.on_bot_context.clone();
    let on_drop = props.on_drop_bot.clone();
    let on_hover = props.on_drop_hover.clone();
    let attention_color = attention_color(bot.attention, palette);
    let drop_active = props.drop_hover == Some(&DropTarget::PinAt(index));
    let drag_payload = DraggedBot {
        profile: bot.profile.clone(),
        name: bot.name.clone(),
        look: bot_look(bot),
        was_pinned: true,
    };
    let appearance = props.avatars.appearance_cell();

    div()
        .id(SharedString::from(format!("roster-row-{}", bot.profile)))
        .test_support()
        .role(Role::ListItem)
        .aria_label(bot.name.clone())
        .aria_selected(selected)
        .relative()
        .w_full()
        .pt(px(tokens::PINNED_TILE_PAD_TOP))
        .px(px(tokens::PINNED_TILE_PAD_X))
        .pb(px(tokens::PINNED_TILE_PAD_BOTTOM))
        .rounded(px(tokens::RADIUS_ROW))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(tokens::PINNED_TILE_GAP))
        .cursor_pointer()
        .when(selected, |d| d.bg(rgba(palette.bg_active)))
        .when(!selected, |d| d.hover(|s| s.bg(rgba(palette.bg_hover))))
        .on_click(move |_, window, cx| on_select(&profile, window, cx))
        .on_mouse_down(MouseButton::Right, move |event, window, cx| {
            cx.stop_propagation();
            on_ctx(bot_for_ctx.clone(), event.position, window, cx);
        })
        .on_drag(drag_payload, move |drag, _, _, cx| {
            let appearance = appearance.clone();
            cx.new(|_| BotDragGhost {
                name: drag.name.clone(),
                look: drag.look,
                profile: drag.profile.clone(),
                appearance,
            })
        })
        .drag_over::<DraggedBot>(move |style, _, _, _| style.bg(rgba(palette.bg_hover)))
        .on_drag_move::<DraggedBot>(move |event, window, cx| {
            if event.bounds.contains(&event.event.position) {
                on_hover(Some(DropTarget::PinAt(index)), window, cx);
            }
        })
        .on_drop::<DraggedBot>(move |drag, window, cx| {
            on_drop(drag.clone(), DropTarget::PinAt(index), window, cx);
        })
        .when(drop_active, |d| {
            d.child(
                div()
                    .id("sidebar-drop-indicator")
                    .test_support()
                    .absolute()
                    .top(px(4.0))
                    .bottom(px(4.0))
                    .left(px(0.0))
                    .w(px(tokens::DROP_INDICATOR_HEIGHT))
                    .rounded_full()
                    .bg(rgb(palette.accent_primary)),
            )
        })
        .child(
            div()
                .id("roster-avatar")
                .test_support()
                .relative()
                .w(px(tokens::PINNED_AVATAR_SIZE))
                .h(px(tokens::PINNED_AVATAR_SIZE))
                .flex_shrink_0()
                .child(avatar_view)
                .when(bot.is_default, |d| {
                    d.child(star_badge(
                        tokens::STAR_BADGE_PINNED,
                        tokens::STAR_GLYPH_PINNED,
                        palette,
                    ))
                })
                .when_some(attention_color, |d, color| {
                    d.child(
                        div()
                            .id("roster-unread")
                            .test_support()
                            .absolute()
                            .top(px(0.0))
                            .right(px(0.0))
                            .w(px(tokens::UNREAD_DOT_PINNED))
                            .h(px(tokens::UNREAD_DOT_PINNED))
                            .rounded_full()
                            .bg(rgb(color)),
                    )
                }),
        )
        .child(
            div()
                .w_full()
                .truncate()
                .text_center()
                .text_size(px(tokens::FONT_SIZE_XS))
                .line_height(px(tokens::LINE_HEIGHT_XS))
                .text_color(rgb(palette.text_primary))
                .child(bot.name.clone()),
        )
}

fn build_unpinned_sections(
    unpinned: &[&BotSummary],
    pass: &mut RosterPass<'_, '_>,
    window: &Window,
    cx: &mut App,
) -> AnyElement {
    let mut sections: Vec<String> = Vec::new();
    for section in unpinned.iter().filter_map(|bot| bot.section.as_deref()) {
        if !sections.iter().any(|s| s == section) {
            sections.push(section.to_owned());
        }
    }

    let mut groups: Vec<AnyElement> = Vec::new();
    for section in sections {
        let bots_in: Vec<&BotSummary> = unpinned
            .iter()
            .copied()
            .filter(|bot| bot.section.as_deref() == Some(section.as_str()))
            .collect();
        groups.push(section_group(&section, &bots_in, pass, window, cx).into_any_element());
    }

    let uncategorized: Vec<&BotSummary> = unpinned
        .iter()
        .copied()
        .filter(|bot| bot.section.is_none())
        .collect();
    groups.push(uncategorized_group(&uncategorized, pass, window, cx).into_any_element());

    div()
        .flex()
        .flex_col()
        .gap(px(tokens::ROSTER_ROW_GAP))
        .children(groups)
        .into_any_element()
}

fn section_group(
    name: &str,
    bots: &[&BotSummary],
    pass: &mut RosterPass<'_, '_>,
    window: &Window,
    cx: &mut App,
) -> impl IntoElement {
    let palette = pass.palette;
    let collapsed = pass.query.is_empty() && pass.props.collapsed_sections.contains(name);
    let drop_active = pass.props.drop_hover == Some(&DropTarget::Section(name.to_owned()));
    let header = section_header(name, collapsed, pass.props, palette, window, cx);
    let mut rows: Vec<AnyElement> = Vec::new();
    if !collapsed {
        for bot in bots {
            pass.visible.insert(bot.profile.clone());
            rows.push(roster_entry_with_chats(
                bot, pass.props, pass.query, palette, window, cx,
            ));
        }
    }

    let section_for_drop = name.to_owned();
    let section_for_hover = name.to_owned();
    let on_drop = pass.props.on_drop_bot.clone();
    let on_hover = pass.props.on_drop_hover.clone();

    div()
        .id(SharedString::from(format!("roster-section-group-{name}")))
        .test_support()
        .flex()
        .flex_col()
        .gap(px(tokens::ROSTER_ROW_GAP))
        .drag_over::<DraggedBot>(move |style, _, _, _| style.bg(rgba(palette.bg_hover)))
        .on_drag_move::<DraggedBot>(move |event, window, cx| {
            if event.bounds.contains(&event.event.position) {
                on_hover(
                    Some(DropTarget::Section(section_for_hover.clone())),
                    window,
                    cx,
                );
            }
        })
        .on_drop::<DraggedBot>(move |drag, window, cx| {
            on_drop(
                drag.clone(),
                DropTarget::Section(section_for_drop.clone()),
                window,
                cx,
            );
        })
        .child(header)
        .when(drop_active, |d| d.child(drop_line(palette)))
        .children(rows)
}

fn uncategorized_group(
    bots: &[&BotSummary],
    pass: &mut RosterPass<'_, '_>,
    window: &Window,
    cx: &mut App,
) -> impl IntoElement {
    let palette = pass.palette;
    let drop_active = pass.props.drop_hover == Some(&DropTarget::Uncategorized);
    let mut rows: Vec<AnyElement> = Vec::new();
    for bot in bots {
        pass.visible.insert(bot.profile.clone());
        rows.push(roster_entry_with_chats(
            bot, pass.props, pass.query, palette, window, cx,
        ));
    }
    let on_drop = pass.props.on_drop_bot.clone();
    let on_hover = pass.props.on_drop_hover.clone();
    let show_drop_pad = cx.has_active_drag() || drop_active;

    div()
        .id("sidebar-unpinned-drop")
        .test_support()
        .flex()
        .flex_col()
        .gap(px(tokens::ROSTER_ROW_GAP))
        .when(show_drop_pad, |d| d.min_h(px(28.0)))
        .drag_over::<DraggedBot>(move |style, _, _, _| style.bg(rgba(palette.bg_hover)))
        .on_drag_move::<DraggedBot>(move |event, window, cx| {
            if event.bounds.contains(&event.event.position) {
                on_hover(Some(DropTarget::Uncategorized), window, cx);
            }
        })
        .on_drop::<DraggedBot>(move |drag, window, cx| {
            on_drop(drag.clone(), DropTarget::Uncategorized, window, cx);
        })
        .when(drop_active, |d| d.child(drop_line(palette)))
        .children(rows)
}

fn drop_line(palette: Palette) -> impl IntoElement {
    div()
        .id("sidebar-drop-indicator")
        .test_support()
        .w_full()
        .h(px(tokens::DROP_INDICATOR_HEIGHT))
        .rounded_full()
        .bg(rgb(palette.accent_primary))
}

fn roster_entry_with_chats(
    bot: &BotSummary,
    props: &mut Sidebar<'_>,
    query: &str,
    palette: Palette,
    window: &Window,
    cx: &mut App,
) -> AnyElement {
    let is_selected = props.selected == Some(bot.profile.as_str());
    let row = roster_row(bot, is_selected, props, palette, window, cx);
    if !is_selected {
        return row.into_any_element();
    }
    let chats = nested_chat_list(&bot.profile, props, query, palette, window, cx);
    div()
        .flex()
        .flex_col()
        .gap(px(tokens::ROSTER_ROW_GAP))
        .child(row)
        .child(chats)
        .into_any_element()
}

fn nested_chat_list(
    profile: &str,
    props: &Sidebar<'_>,
    query: &str,
    palette: Palette,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    let visible_chats = visible_chats_for_selected(props.chats, query);
    let selected_chat = props.selected_chat;
    let rows = visible_chats.into_iter().map(|chat| {
        let active = match selected_chat {
            Some(sid) => chat.id == sid,
            None => chat.is_bot_chat,
        };
        chat_subrow(profile, &chat, active, props, palette, window, cx).into_any_element()
    });
    let new_chat = new_chat_subrow(profile, palette, props.on_create_chat.clone());

    div()
        .id(SharedString::from(format!("sidebar-chats-{profile}")))
        .test_support()
        .flex()
        .flex_col()
        .gap(px(tokens::ROSTER_ROW_GAP))
        .children(rows)
        .child(new_chat)
}

fn chat_subrow(
    profile: &str,
    chat: &ChatSummary,
    selected: bool,
    props: &Sidebar<'_>,
    palette: Palette,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    let renaming = props.inline_rename.as_ref().and_then(|rename| {
        matches!(
            rename.target,
            InlineRenameTarget::Chat {
                profile: p,
                session_id: sid,
            } if p == profile && sid == &chat.id
        )
        .then_some(rename.input)
    });
    let label = chat_display_title(chat);
    let profile_click = profile.to_owned();
    let sid_click = chat.id.clone();
    let on_select = props.on_select_chat.clone();
    let profile_ctx = profile.to_owned();
    let chat_ctx = chat.clone();
    let on_ctx = props.on_chat_context.clone();

    let inner = if let Some(input) = renaming {
        inline_rename_box("chat-rename-input", input, palette, window, cx).into_any_element()
    } else {
        div()
            .id(SharedString::from(format!("chat-row-{}", chat.id)))
            .test_support()
            .role(Role::Button)
            .aria_label(label.clone())
            .aria_selected(selected)
            .flex_1()
            .min_w_0()
            .h(px(tokens::CHAT_SUBROW_HEIGHT))
            .px(px(tokens::CHAT_SUBROW_PAD_X))
            .rounded(px(tokens::RADIUS_MD))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(tokens::CHAT_SUBROW_GAP))
            .cursor_pointer()
            .when(selected, |d| d.bg(rgba(palette.bg_active)))
            .when(!selected, |d| d.hover(|s| s.bg(rgba(palette.bg_hover))))
            .on_click(move |_, window, cx| on_select(&profile_click, &sid_click, window, cx))
            .on_mouse_down(MouseButton::Right, move |event, window, cx| {
                cx.stop_propagation();
                on_ctx(
                    profile_ctx.clone(),
                    chat_ctx.clone(),
                    event.position,
                    window,
                    cx,
                );
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(tokens::FONT_SIZE_SM))
                    .line_height(px(tokens::LINE_HEIGHT_SM))
                    .when(selected, |d| d.font_weight(FontWeight::MEDIUM))
                    .text_color(if selected {
                        rgb(palette.text_primary)
                    } else {
                        rgba(palette.text_secondary)
                    })
                    .child(label),
            )
            .when(chat.pinned, |d| {
                d.child(
                    div()
                        .id(SharedString::from(format!("chat-pinned-{}", chat.id)))
                        .test_support()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(
                            Icon::Pin,
                            tokens::CHAT_PIN_ICON_SIZE,
                            tokens::CHAT_PIN_ICON_SIZE,
                            rgba(palette.icon_tertiary),
                        )),
                )
            })
            .when(chat.running, |d| {
                d.child(
                    div()
                        .id(SharedString::from(format!("chat-running-{}", chat.id)))
                        .test_support()
                        .w(px(tokens::CHAT_DOT_SIZE))
                        .h(px(tokens::CHAT_DOT_SIZE))
                        .rounded_full()
                        .flex_shrink_0()
                        .bg(rgb(palette.success_primary)),
                )
            })
            .when(chat.unread, |d| {
                d.child(
                    div()
                        .id(SharedString::from(format!("chat-unread-{}", chat.id)))
                        .test_support()
                        .w(px(tokens::CHAT_DOT_SIZE))
                        .h(px(tokens::CHAT_DOT_SIZE))
                        .rounded_full()
                        .flex_shrink_0()
                        .bg(rgb(palette.accent_primary)),
                )
            })
            .into_any_element()
    };

    div()
        .w_full()
        .pl(px(tokens::CHAT_SUBROW_INDENT))
        .flex()
        .flex_row()
        .child(inner)
}

fn new_chat_subrow(
    profile: &str,
    palette: Palette,
    on_create_chat: CreateChatHandler,
) -> impl IntoElement {
    let profile = profile.to_owned();
    div()
        .w_full()
        .pl(px(tokens::CHAT_SUBROW_INDENT))
        .flex()
        .flex_row()
        .child(
            div()
                .id("sidebar-new-chat")
                .test_support()
                .role(Role::Button)
                .aria_label("New chat")
                .flex_1()
                .min_w_0()
                .h(px(tokens::CHAT_SUBROW_HEIGHT))
                .px(px(tokens::CHAT_SUBROW_PAD_X))
                .rounded(px(tokens::RADIUS_MD))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(tokens::CHAT_SUBROW_GAP))
                .cursor_pointer()
                .hover(|s| s.bg(rgba(palette.bg_hover)))
                .on_click(move |_, window, cx| on_create_chat(&profile, window, cx))
                .child(icon(
                    Icon::Plus,
                    tokens::SECTION_CHEVRON_SIZE,
                    tokens::SECTION_CHEVRON_SIZE,
                    rgba(palette.icon_tertiary),
                ))
                .child(
                    div()
                        .text_size(px(tokens::FONT_SIZE_SM))
                        .line_height(px(tokens::LINE_HEIGHT_SM))
                        .text_color(rgba(palette.text_tertiary))
                        .child("New chat"),
                ),
        )
}

fn chat_display_title(chat: &ChatSummary) -> String {
    if chat.is_bot_chat {
        BOT_CHAT_TITLE.to_owned()
    } else if chat.title.trim().is_empty() {
        NEW_CHAT_FALLBACK.to_owned()
    } else {
        chat.title.clone()
    }
}

fn inline_rename_box(
    id: &'static str,
    input: &Entity<InputState>,
    palette: Palette,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    let focused = input.read(cx).focus_handle(cx).is_focused(window);
    let focus_entity = input.clone();
    InputBase::new(id)
        .semantic_owner(input.entity_id())
        .role(RoleOverride::Presentational)
        .focused(focused)
        .flex_1()
        .min_w_0()
        .h(px(tokens::CHAT_SUBROW_HEIGHT))
        .px(px(tokens::CHAT_SUBROW_PAD_X))
        .rounded(px(tokens::RADIUS_MD))
        .bg(rgb(palette.bg_elevated))
        .border(px(tokens::BORDER_CONTROL))
        .border_color(rgb(palette.accent_primary))
        .flex()
        .items_center()
        .text_size(px(tokens::FONT_SIZE_SM))
        .line_height(px(tokens::LINE_HEIGHT_SM))
        .text_color(rgb(palette.text_primary))
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            cx.stop_propagation();
            let handle = focus_entity.read(cx).focus_handle(cx);
            window.focus(&handle, cx);
        })
        .child(input.clone())
}

fn message_search_group(
    hits: &[MessageSearchHit],
    palette: Palette,
    on_select_chat: SelectChatHandler,
) -> impl IntoElement {
    let rows = hits.iter().map(|hit| {
        let profile = hit.profile.clone();
        let session_id = hit.session_id.clone();
        let on_select = on_select_chat.clone();
        let title = if hit.title.trim().is_empty() {
            BOT_CHAT_TITLE.to_owned()
        } else {
            hit.title.clone()
        };
        div()
            .id(SharedString::from(format!("search-hit-{}", hit.session_id)))
            .test_support()
            .role(Role::Button)
            .aria_label(format!("{title}: {}", hit.snippet))
            .w_full()
            .px(px(tokens::ROSTER_ROW_PAD))
            .py(px(6.0))
            .rounded(px(tokens::RADIUS_MD))
            .flex()
            .flex_col()
            .gap(px(2.0))
            .cursor_pointer()
            .hover(|s| s.bg(rgba(palette.bg_hover)))
            .on_click(move |_, window, cx| on_select(&profile, &session_id, window, cx))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .child(icon(
                        Icon::Chat,
                        tokens::SECTION_CHEVRON_SIZE,
                        tokens::SECTION_CHEVRON_SIZE,
                        rgba(palette.icon_tertiary),
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(tokens::FONT_SIZE_SM))
                            .line_height(px(tokens::LINE_HEIGHT_SM))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(palette.text_primary))
                            .child(title),
                    ),
            )
            .when(!hit.snippet.is_empty(), |d| {
                d.child(
                    div()
                        .w_full()
                        .truncate()
                        .text_size(px(tokens::FONT_SIZE_XS))
                        .line_height(px(tokens::LINE_HEIGHT_XS))
                        .text_color(rgba(palette.text_secondary))
                        .child(hit.snippet.clone()),
                )
            })
    });

    div()
        .id("sidebar-message-results")
        .test_support()
        .mt(px(tokens::ROSTER_SECTION_PAD_TOP))
        .flex()
        .flex_col()
        .gap(px(tokens::ROSTER_ROW_GAP))
        .child(
            div()
                .px(px(tokens::ROSTER_SECTION_PAD_X))
                .pb(px(tokens::ROSTER_SECTION_PAD_BOTTOM))
                .text_size(px(tokens::FONT_SIZE_XS))
                .line_height(px(tokens::LINE_HEIGHT_XS))
                .text_color(rgba(palette.text_secondary))
                .child("Search messages"),
        )
        .children(rows)
}

fn hidden_group(
    hidden: &[BotSummary],
    props: &mut Sidebar<'_>,
    visible_profiles: &mut HashSet<String>,
    palette: Palette,
    cx: &mut App,
) -> impl IntoElement {
    let expanded = props.hidden_expanded;
    let on_toggle = props.on_toggle_hidden.clone();
    let count = hidden.len();
    let chevron = if expanded {
        Icon::ChevronDown
    } else {
        Icon::ChevronRight
    };
    let rows: Vec<AnyElement> = if expanded {
        hidden
            .iter()
            .map(|bot| {
                visible_profiles.insert(bot.profile.clone());
                hidden_bot_row(bot, props, palette, cx).into_any_element()
            })
            .collect()
    } else {
        Vec::new()
    };

    div()
        .mt(px(tokens::ROSTER_SECTION_PAD_TOP))
        .flex()
        .flex_col()
        .gap(px(tokens::ROSTER_ROW_GAP))
        .child(
            div()
                .id("sidebar-hidden-toggle")
                .test_support()
                .role(Role::Button)
                .aria_label(format!("Hidden ({count})"))
                .px(px(tokens::ROSTER_SECTION_PAD_X))
                .py(px(tokens::ROSTER_SECTION_PAD_BOTTOM))
                .rounded(px(tokens::RADIUS_MD))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(tokens::SECTION_HEADER_GAP))
                .cursor_pointer()
                .hover(|s| s.bg(rgba(palette.bg_hover)))
                .on_click(move |_, window, cx| on_toggle(window, cx))
                .child(icon(
                    chevron,
                    tokens::SECTION_CHEVRON_SIZE,
                    tokens::SECTION_CHEVRON_SIZE,
                    rgba(palette.icon_tertiary),
                ))
                .child(
                    div()
                        .text_size(px(tokens::FONT_SIZE_XS))
                        .line_height(px(tokens::LINE_HEIGHT_XS))
                        .text_color(rgba(palette.text_secondary))
                        .child(format!("Hidden ({count})")),
                ),
        )
        .when(expanded, |d| {
            d.child(
                div()
                    .id("sidebar-hidden-list")
                    .test_support()
                    .flex()
                    .flex_col()
                    .gap(px(tokens::ROSTER_ROW_GAP))
                    .children(rows),
            )
        })
}

fn hidden_bot_row(
    bot: &BotSummary,
    props: &mut Sidebar<'_>,
    palette: Palette,
    cx: &mut App,
) -> impl IntoElement {
    let avatar_view = props
        .avatars
        .view_for(bot, tokens::HEADER_AVATAR_SIZE, props.appearance, cx);
    let profile_unhide = bot.profile.clone();
    let on_unhide = props.on_unhide_bot.clone();
    let bot_ctx = bot.clone();
    let on_ctx = props.on_bot_context.clone();

    div()
        .id(SharedString::from(format!("roster-row-{}", bot.profile)))
        .test_support()
        .role(Role::ListItem)
        .aria_label(bot.name.clone())
        .w_full()
        .h(px(36.0))
        .px(px(tokens::ROSTER_ROW_PAD))
        .rounded(px(tokens::RADIUS_ROW))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(tokens::ROSTER_ROW_PAD))
        .hover(|s| s.bg(rgba(palette.bg_hover)))
        .on_mouse_down(MouseButton::Right, move |event, window, cx| {
            cx.stop_propagation();
            on_ctx(bot_ctx.clone(), event.position, window, cx);
        })
        .child(
            div()
                .w(px(tokens::HEADER_AVATAR_SIZE))
                .h(px(tokens::HEADER_AVATAR_SIZE))
                .flex_shrink_0()
                .opacity(0.65)
                .child(avatar_view),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(tokens::FONT_SIZE_SM))
                .line_height(px(tokens::LINE_HEIGHT_SM))
                .text_color(rgba(palette.text_secondary))
                .child(bot.name.clone()),
        )
        .child(
            div()
                .id(SharedString::from(format!("roster-unhide-{}", bot.profile)))
                .test_support()
                .role(Role::Button)
                .aria_label(format!("Show {}", bot.name))
                .px(px(8.0))
                .py(px(2.0))
                .rounded(px(tokens::RADIUS_SM))
                .cursor_pointer()
                .hover(|s| s.bg(rgba(palette.bg_secondary_hover)))
                .text_size(px(tokens::FONT_SIZE_XS))
                .line_height(px(tokens::LINE_HEIGHT_XS))
                .text_color(rgb(palette.text_primary))
                .on_click(move |_, window, cx| on_unhide(&profile_unhide, window, cx))
                .child("Show"),
        )
}

fn rail_roster(
    pinned: &[&BotSummary],
    unpinned: &[&BotSummary],
    props: &mut Sidebar<'_>,
    visible_profiles: &mut HashSet<String>,
    palette: Palette,
    cx: &mut App,
) -> impl IntoElement {
    let pinned_items: Vec<AnyElement> = pinned
        .iter()
        .map(|bot| {
            visible_profiles.insert(bot.profile.clone());
            rail_item(bot, props, palette, cx).into_any_element()
        })
        .collect();
    let unpinned_items: Vec<AnyElement> = unpinned
        .iter()
        .map(|bot| {
            visible_profiles.insert(bot.profile.clone());
            rail_item(bot, props, palette, cx).into_any_element()
        })
        .collect();
    let show_divider = !pinned.is_empty() && !unpinned.is_empty();

    div()
        .id("sidebar-roster")
        .test_support()
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .py(px(tokens::ROSTER_ROW_GAP))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(tokens::ROSTER_ROW_GAP))
        .children(pinned_items)
        .when(show_divider, |d| {
            d.child(
                div()
                    .w(px(tokens::ROSTER_AVATAR_SIZE))
                    .h(px(tokens::BORDER_HAIRLINE))
                    .my(px(tokens::ROSTER_ROW_PAD))
                    .bg(rgba(palette.border_tertiary)),
            )
        })
        .children(unpinned_items)
}

fn rail_item(
    bot: &BotSummary,
    props: &mut Sidebar<'_>,
    palette: Palette,
    cx: &mut App,
) -> impl IntoElement {
    let selected = props.selected == Some(bot.profile.as_str());
    let avatar_view = props
        .avatars
        .view_for(bot, tokens::ROSTER_AVATAR_SIZE, props.appearance, cx);
    let profile = bot.profile.clone();
    let tooltip_name = bot.name.clone();
    let bot_ctx = bot.clone();
    let on_select = props.on_rail_select.clone();
    let on_ctx = props.on_bot_context.clone();
    let attention_color = attention_color(bot.attention, palette);

    div()
        .id(SharedString::from(format!("roster-row-{}", bot.profile)))
        .test_support()
        .role(Role::ListItem)
        .aria_label(bot.name.clone())
        .aria_selected(selected)
        .w(px(tokens::ROSTER_RAIL_ITEM_SIZE))
        .h(px(tokens::ROSTER_RAIL_ITEM_SIZE))
        .rounded(px(tokens::RADIUS_ROW))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .when(selected, |d| d.bg(rgba(palette.bg_active)))
        .when(!selected, |d| d.hover(|s| s.bg(rgba(palette.bg_hover))))
        .tooltip_show_delay(RAIL_TOOLTIP_DELAY)
        .tooltip(move |_, cx| {
            let name = tooltip_name.clone();
            cx.new(|_| RailTooltip { name, palette }).into()
        })
        .on_click(move |_, window, cx| on_select(&profile, window, cx))
        .on_mouse_down(MouseButton::Right, move |event, window, cx| {
            cx.stop_propagation();
            on_ctx(bot_ctx.clone(), event.position, window, cx);
        })
        .child(
            div()
                .id("roster-avatar")
                .test_support()
                .relative()
                .w(px(tokens::ROSTER_AVATAR_SIZE))
                .h(px(tokens::ROSTER_AVATAR_SIZE))
                .flex_shrink_0()
                .child(avatar_view)
                .when(bot.is_default, |d| {
                    d.child(star_badge(
                        tokens::STAR_BADGE_ROW,
                        tokens::STAR_GLYPH_ROW,
                        palette,
                    ))
                })
                .when_some(attention_color, |d, color| {
                    d.child(
                        div()
                            .id("roster-unread")
                            .test_support()
                            .absolute()
                            .top(px(0.0))
                            .right(px(0.0))
                            .w(px(tokens::UNREAD_DOT_ROW))
                            .h(px(tokens::UNREAD_DOT_ROW))
                            .rounded_full()
                            .bg(rgb(color)),
                    )
                }),
        )
}

pub(crate) struct RailPopoverSpec<'a> {
    pub bot: &'a BotSummary,
    pub chats: &'a [ChatSummary],
    pub selected_chat: Option<&'a str>,
    pub palette: Palette,
    pub on_select_chat: SelectChatHandler,
    pub on_create_chat: CreateChatHandler,
    pub on_chat_context: ChatContextHandler,
    pub on_dismiss: ClickHandler,
}

pub(crate) fn rail_chats_popover(spec: RailPopoverSpec<'_>) -> impl IntoElement {
    let RailPopoverSpec {
        bot,
        chats,
        selected_chat,
        palette,
        on_select_chat,
        on_create_chat,
        on_chat_context,
        on_dismiss,
    } = spec;
    let visible = visible_chats_for_selected(chats, "");
    let profile = bot.profile.clone();
    let dismiss_bg = on_dismiss.clone();
    let dismiss_esc = on_dismiss.clone();
    let rows: Vec<AnyElement> = visible
        .into_iter()
        .map(|chat| {
            let active = match selected_chat {
                Some(sid) => chat.id == sid,
                None => chat.is_bot_chat,
            };
            let label = chat_display_title(&chat);
            let p = profile.clone();
            let sid = chat.id.clone();
            let on_sel = on_select_chat.clone();
            let on_close = on_dismiss.clone();
            let p_ctx = profile.clone();
            let chat_ctx = chat.clone();
            let on_ctx = on_chat_context.clone();
            div()
                .id(SharedString::from(format!("rail-chat-row-{}", chat.id)))
                .test_support()
                .role(Role::ListItem)
                .aria_label(label.clone())
                .aria_selected(active)
                .w_full()
                .h(px(tokens::CHAT_SUBROW_HEIGHT))
                .px(px(tokens::CHAT_SUBROW_PAD_X))
                .rounded(px(tokens::RADIUS_MD))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(tokens::CHAT_SUBROW_GAP))
                .cursor_pointer()
                .when(active, |d| d.bg(rgba(palette.bg_active)))
                .when(!active, |d| d.hover(|s| s.bg(rgba(palette.bg_hover))))
                .on_click(move |_, window, cx| {
                    on_sel(&p, &sid, window, cx);
                    on_close(window, cx);
                })
                .on_mouse_down(MouseButton::Right, move |event, window, cx| {
                    cx.stop_propagation();
                    on_ctx(p_ctx.clone(), chat_ctx.clone(), event.position, window, cx);
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(tokens::FONT_SIZE_SM))
                        .line_height(px(tokens::LINE_HEIGHT_SM))
                        .text_color(rgb(palette.text_primary))
                        .child(label),
                )
                .when(chat.running, |d| {
                    d.child(
                        div()
                            .w(px(tokens::CHAT_DOT_SIZE))
                            .h(px(tokens::CHAT_DOT_SIZE))
                            .rounded_full()
                            .bg(rgb(palette.success_primary)),
                    )
                })
                .when(chat.unread, |d| {
                    d.child(
                        div()
                            .w(px(tokens::CHAT_DOT_SIZE))
                            .h(px(tokens::CHAT_DOT_SIZE))
                            .rounded_full()
                            .bg(rgb(palette.accent_primary)),
                    )
                })
                .into_any_element()
        })
        .collect();

    let p_new = profile.clone();
    let on_close_new = on_dismiss;

    div()
        .id("rail-chats-backdrop")
        .test_support()
        .absolute()
        .inset_0()
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            dismiss_bg(window, cx);
        })
        .on_key_down(move |event: &KeyDownEvent, window, cx| {
            if event.keystroke.key == "escape" {
                dismiss_esc(window, cx);
            }
        })
        .child(
            div()
                .id("rail-chats-popover")
                .test_support()
                .role(Role::Menu)
                .aria_label(format!("{} chats", bot.name))
                .absolute()
                .left(px(
                    tokens::SIDEBAR_RAIL_WIDTH + tokens::RAIL_POPOVER_OFFSET_X
                ))
                .top(px(
                    tokens::SIDEBAR_CHROME_HEIGHT + tokens::SIDEBAR_HEADER_BUTTON_SIZE
                ))
                .w(px(tokens::RAIL_POPOVER_WIDTH))
                .p(px(tokens::RAIL_POPOVER_PAD))
                .rounded(px(tokens::RADIUS_OVERLAY))
                .bg(rgb(palette.bg_elevated))
                .border(px(tokens::BORDER_HAIRLINE))
                .border_color(rgba(palette.border_secondary))
                .shadow(tokens::popover_shadows(palette))
                .flex()
                .flex_col()
                .gap(px(tokens::ROSTER_ROW_GAP))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .px(px(tokens::CHAT_SUBROW_PAD_X))
                        .py(px(4.0))
                        .text_size(px(tokens::FONT_SIZE_XS))
                        .line_height(px(tokens::LINE_HEIGHT_XS))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgba(palette.text_secondary))
                        .child(bot.name.clone()),
                )
                .children(rows)
                .child(
                    div()
                        .id("rail-new-chat")
                        .test_support()
                        .role(Role::Button)
                        .aria_label("New chat")
                        .w_full()
                        .h(px(tokens::CHAT_SUBROW_HEIGHT))
                        .px(px(tokens::CHAT_SUBROW_PAD_X))
                        .rounded(px(tokens::RADIUS_MD))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(tokens::CHAT_SUBROW_GAP))
                        .cursor_pointer()
                        .hover(|s| s.bg(rgba(palette.bg_hover)))
                        .on_click(move |_, window, cx| {
                            on_create_chat(&p_new, window, cx);
                            on_close_new(window, cx);
                        })
                        .child(icon(
                            Icon::Plus,
                            tokens::SECTION_CHEVRON_SIZE,
                            tokens::SECTION_CHEVRON_SIZE,
                            rgba(palette.icon_tertiary),
                        ))
                        .child(
                            div()
                                .text_size(px(tokens::FONT_SIZE_SM))
                                .line_height(px(tokens::LINE_HEIGHT_SM))
                                .text_color(rgba(palette.text_tertiary))
                                .child("New chat"),
                        ),
                ),
        )
}

fn search_field(search: &Entity<InputState>, palette: Palette, window: &Window, cx: &App) -> Div {
    let focused = search.read(cx).focus_handle(cx).is_focused(window);
    let input = search.clone();
    div()
        .px(px(tokens::SIDEBAR_PAD_X))
        .pt(px(tokens::SEARCH_OUTER_PAD_TOP))
        .flex_shrink_0()
        .child(
            div()
                .id("sidebar-search")
                .test_support()
                .h(px(tokens::SEARCH_HEIGHT))
                .w_full()
                .rounded(px(tokens::RADIUS_MD))
                .pl(px(tokens::SEARCH_PAD_LEFT))
                .pr(px(tokens::SEARCH_PAD_RIGHT))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(tokens::SEARCH_GAP))
                .bg(rgba(palette.bg_secondary))
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    let handle = input.read(cx).focus_handle(cx);
                    window.focus(&handle, cx);
                })
                .child(icon(
                    Icon::Search,
                    tokens::SEARCH_ICON_SIZE,
                    tokens::SEARCH_ICON_SIZE,
                    rgba(palette.icon_tertiary),
                ))
                .child(
                    InputBase::new("sidebar-search-input")
                        .semantic_owner(search.entity_id())
                        .role(RoleOverride::Presentational)
                        .focused(focused)
                        .flex_1()
                        .min_w_0()
                        .text_size(px(tokens::FONT_SIZE_BASE))
                        .line_height(px(tokens::LINE_HEIGHT_BASE))
                        .text_color(rgb(palette.text_primary))
                        .child(search.clone()),
                ),
        )
}

fn expanded_footer(
    active_footer: Option<FooterRow>,
    account: &str,
    palette: Palette,
    on_plugins: ClickHandler,
    on_account: ClickHandler,
) -> impl IntoElement {
    div()
        .id("sidebar-footer")
        .test_support()
        .px(px(tokens::FOOTER_PAD))
        .pb(px(tokens::FOOTER_PAD))
        .flex_shrink_0()
        .flex()
        .flex_col()
        .gap(px(tokens::ROSTER_ROW_GAP))
        .child(footer_row(
            "sidebar-plugins",
            "Plugins",
            icon(
                Icon::Plug,
                tokens::PLUG_ICON_WIDTH,
                tokens::PLUG_ICON_HEIGHT,
                rgba(palette.icon_primary),
            ),
            active_footer == Some(FooterRow::Plugins),
            palette,
            on_plugins,
        ))
        .child(footer_row(
            "sidebar-account",
            account,
            icon(
                Icon::Person,
                tokens::PERSON_ICON_SIZE,
                tokens::PERSON_ICON_SIZE,
                rgba(palette.icon_secondary),
            ),
            active_footer == Some(FooterRow::Account),
            palette,
            on_account,
        ))
}

fn rail_footer(
    props: &Sidebar<'_>,
    palette: Palette,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let on_new_bot = props.on_new_bot.clone();
    let on_plugins = props.on_plugins.clone();
    let on_account = props.on_account.clone();
    let active_footer = props.active_footer;
    let account = props.account;
    let new_bot = elevated_round_button(
        "sidebar-new-bot",
        "New Bot",
        icon(
            Icon::Plus,
            tokens::SIDEBAR_HEADER_ICON_SIZE,
            tokens::SIDEBAR_HEADER_ICON_SIZE,
            rgba(palette.icon_primary),
        ),
        palette,
        on_new_bot,
        window,
        cx,
    );
    let plugins = round_button(
        RoundButton {
            id: "sidebar-plugins",
            label: "Plugins".into(),
            size: tokens::SIDEBAR_HEADER_BUTTON_SIZE,
            bg: if active_footer == Some(FooterRow::Plugins) {
                rgba(palette.bg_active).into()
            } else {
                rgb(palette.bg_elevated).into()
            },
            hover_bg: rgb(palette.bg_elevated_hover).into(),
            border: Some(rgba(palette.border_tertiary).into()),
            shadows: tokens::control_shadows(palette),
            enabled: true,
        },
        icon(
            Icon::Plug,
            tokens::PLUG_ICON_WIDTH,
            tokens::PLUG_ICON_HEIGHT,
            rgba(palette.icon_primary),
        ),
        Some(Box::new(move |window, cx| on_plugins(window, cx))),
        window,
        cx,
    );
    let account_btn = round_button(
        RoundButton {
            id: "sidebar-account",
            label: account.to_owned().into(),
            size: tokens::SIDEBAR_HEADER_BUTTON_SIZE,
            bg: if active_footer == Some(FooterRow::Account) {
                rgba(palette.bg_active).into()
            } else {
                rgb(palette.bg_elevated).into()
            },
            hover_bg: rgb(palette.bg_elevated_hover).into(),
            border: Some(rgba(palette.border_tertiary).into()),
            shadows: tokens::control_shadows(palette),
            enabled: true,
        },
        icon(
            Icon::Person,
            tokens::PERSON_ICON_SIZE,
            tokens::PERSON_ICON_SIZE,
            rgba(palette.icon_secondary),
        ),
        Some(Box::new(move |window, cx| on_account(window, cx))),
        window,
        cx,
    );

    div()
        .id("sidebar-footer")
        .test_support()
        .py(px(tokens::FOOTER_PAD))
        .flex_shrink_0()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(tokens::FOOTER_GAP))
        .child(new_bot)
        .child(plugins)
        .child(account_btn)
}

fn footer_row(
    id: &'static str,
    label: &str,
    glyph: Svg,
    selected: bool,
    palette: Palette,
    on_click: ClickHandler,
) -> impl IntoElement {
    div()
        .id(id)
        .test_support()
        .role(Role::Button)
        .aria_label(label.to_owned())
        .aria_selected(selected)
        .w_full()
        .p(px(tokens::FOOTER_ROW_PAD))
        .rounded(px(tokens::RADIUS_ROW))
        .flex_shrink_0()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(tokens::FOOTER_ROW_GAP))
        .cursor_pointer()
        .when(selected, |d| d.bg(rgba(palette.bg_active)))
        .when(!selected, |d| d.hover(|s| s.bg(rgba(palette.bg_hover))))
        .on_click(move |_, window, cx| on_click(window, cx))
        .child(
            div()
                .w(px(tokens::FOOTER_ICON_SIZE))
                .h(px(tokens::FOOTER_ICON_SIZE))
                .rounded_full()
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(rgb(palette.bg_elevated))
                .border(px(tokens::BORDER_HAIRLINE))
                .border_color(rgba(palette.border_tertiary))
                .child(glyph),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(tokens::FONT_SIZE_SM))
                .line_height(px(tokens::LINE_HEIGHT_SM))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(palette.text_primary))
                .child(label.to_owned()),
        )
}

fn section_header(
    name: &str,
    collapsed: bool,
    props: &Sidebar<'_>,
    palette: Palette,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let renaming = props.inline_rename.as_ref().and_then(|rename| {
        matches!(rename.target, InlineRenameTarget::Section { name: n } if n == name)
            .then_some(rename.input)
    });
    if let Some(input) = renaming {
        return div()
            .id(SharedString::from(format!("roster-section-{name}")))
            .test_support()
            .px(px(tokens::ROSTER_SECTION_PAD_X))
            .pt(px(tokens::ROSTER_SECTION_PAD_TOP))
            .pb(px(tokens::ROSTER_SECTION_PAD_BOTTOM))
            .flex()
            .child(inline_rename_box(
                "section-rename-input",
                input,
                palette,
                window,
                cx,
            ))
            .into_any_element();
    }

    let toggle_name = name.to_owned();
    let ctx_name = name.to_owned();
    let on_toggle = props.on_toggle_section.clone();
    let on_ctx = props.on_section_context.clone();
    let chevron = if collapsed {
        Icon::ChevronRight
    } else {
        Icon::ChevronDown
    };

    div()
        .id(SharedString::from(format!("roster-section-{name}")))
        .test_support()
        .role(Role::Button)
        .aria_label(name.to_owned())
        .px(px(tokens::ROSTER_SECTION_PAD_X))
        .pt(px(tokens::ROSTER_SECTION_PAD_TOP))
        .pb(px(tokens::ROSTER_SECTION_PAD_BOTTOM))
        .rounded(px(tokens::RADIUS_SM))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(tokens::SECTION_HEADER_GAP))
        .cursor_pointer()
        .hover(|s| s.bg(rgba(palette.bg_hover)))
        .on_click(move |_, window, cx| on_toggle(&toggle_name, window, cx))
        .on_mouse_down(MouseButton::Right, move |event, window, cx| {
            cx.stop_propagation();
            on_ctx(ctx_name.clone(), event.position, window, cx);
        })
        .child(icon(
            chevron,
            tokens::SECTION_CHEVRON_SIZE,
            tokens::SECTION_CHEVRON_SIZE,
            rgba(palette.icon_tertiary),
        ))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(tokens::FONT_SIZE_XS))
                .line_height(px(tokens::LINE_HEIGHT_XS))
                .text_color(rgba(palette.text_secondary))
                .child(name.to_owned()),
        )
        .into_any_element()
}

fn roster_row(
    bot: &BotSummary,
    selected: bool,
    props: &mut Sidebar<'_>,
    palette: Palette,
    window: &Window,
    cx: &mut App,
) -> AnyElement {
    let avatar_view = props
        .avatars
        .view_for(bot, tokens::ROSTER_AVATAR_SIZE, props.appearance, cx);
    let local_now = props.now_unix + props.utc_offset;
    let time_label = bot
        .last_active_unix
        .map(|ts| format_timestamp(ts + props.utc_offset, local_now))
        .unwrap_or_default();
    let attention = attention_color(bot.attention, palette);
    let preview_color = if bot.attention == Attention::NeedsAnswer {
        rgb(palette.warn_text)
    } else {
        rgba(palette.text_secondary)
    };
    let profile = bot.profile.clone();
    let bot_ctx = bot.clone();
    let on_select = props.on_select.clone();
    let on_ctx = props.on_bot_context.clone();
    let appearance = props.avatars.appearance_cell();
    let drag_payload = DraggedBot {
        profile: bot.profile.clone(),
        name: bot.name.clone(),
        look: bot_look(bot),
        was_pinned: false,
    };
    let renaming = props.inline_rename.as_ref().and_then(|rename| {
        matches!(rename.target, InlineRenameTarget::Bot { profile: p } if p == &bot.profile)
            .then_some(rename.input)
    });

    let name_el = if let Some(input) = renaming {
        inline_rename_box("bot-rename-input", input, palette, window, cx).into_any_element()
    } else {
        div()
            .flex_1()
            .min_w_0()
            .truncate()
            .text_size(px(tokens::FONT_SIZE_BASE))
            .line_height(px(tokens::LINE_HEIGHT_BASE))
            .font_weight(FontWeight::MEDIUM)
            .text_color(rgb(palette.text_primary))
            .child(bot.name.clone())
            .into_any_element()
    };

    div()
        .id(SharedString::from(format!("roster-row-{}", bot.profile)))
        .test_support()
        .role(Role::ListItem)
        .aria_label(bot.name.clone())
        .aria_selected(selected)
        .w_full()
        .h(px(tokens::ROSTER_ROW_HEIGHT))
        .px(px(tokens::ROSTER_ROW_PAD))
        .rounded(px(tokens::RADIUS_ROW))
        .flex_shrink_0()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(tokens::ROSTER_ROW_PAD))
        .cursor_pointer()
        .when(selected, |d| d.bg(rgba(palette.bg_active)))
        .when(!selected, |d| d.hover(|s| s.bg(rgba(palette.bg_hover))))
        .on_click(move |_, window, cx| on_select(&profile, window, cx))
        .on_mouse_down(MouseButton::Right, move |event, window, cx| {
            cx.stop_propagation();
            on_ctx(bot_ctx.clone(), event.position, window, cx);
        })
        .on_drag(drag_payload, move |drag, _, _, cx| {
            let appearance = appearance.clone();
            cx.new(|_| BotDragGhost {
                name: drag.name.clone(),
                look: drag.look,
                profile: drag.profile.clone(),
                appearance,
            })
        })
        .child(
            div()
                .id("roster-avatar")
                .test_support()
                .relative()
                .w(px(tokens::ROSTER_AVATAR_SIZE))
                .h(px(tokens::ROSTER_AVATAR_SIZE))
                .flex_shrink_0()
                .child(avatar_view)
                .when(bot.is_default, |d| {
                    d.child(star_badge(
                        tokens::STAR_BADGE_ROW,
                        tokens::STAR_GLYPH_ROW,
                        palette,
                    ))
                }),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .justify_center()
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(tokens::ROSTER_ROW_PAD))
                        .child(name_el)
                        .when(!time_label.is_empty() && renaming.is_none(), |d| {
                            d.child(
                                div()
                                    .flex_shrink_0()
                                    .whitespace_nowrap()
                                    .text_size(px(tokens::FONT_SIZE_XS))
                                    .line_height(px(tokens::LINE_HEIGHT_XS))
                                    .text_color(rgba(palette.text_tertiary))
                                    .child(time_label),
                            )
                        }),
                )
                .when(renaming.is_none(), |d| {
                    d.child(
                        div()
                            .w_full()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(tokens::ROSTER_ROW_GAP))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(tokens::FONT_SIZE_SM))
                                    .line_height(px(tokens::LINE_HEIGHT_SM))
                                    .text_color(preview_color)
                                    .child(bot.preview.clone()),
                            )
                            .when_some(attention, |d, color| {
                                d.child(
                                    div()
                                        .id("roster-unread")
                                        .test_support()
                                        .w(px(tokens::UNREAD_DOT_ROW))
                                        .h(px(tokens::UNREAD_DOT_ROW))
                                        .rounded_full()
                                        .flex_shrink_0()
                                        .bg(rgb(color)),
                                )
                            }),
                    )
                }),
        )
        .into_any_element()
}

fn star_badge(size: f32, glyph: f32, palette: Palette) -> impl IntoElement {
    div()
        .id("roster-star-badge")
        .test_support()
        .role(Role::Image)
        .aria_label("Default Bot")
        .absolute()
        .bottom(px(-1.0))
        .right(px(-1.0))
        .w(px(size))
        .h(px(size))
        .rounded_full()
        .bg(rgb(palette.bg_sidebar))
        .flex()
        .items_center()
        .justify_center()
        .child(icon(Icon::Star, glyph, glyph, rgb(palette.warn_primary)))
}

fn attention_color(attention: Attention, palette: Palette) -> Option<u32> {
    match attention {
        Attention::None => None,
        Attention::Unread => Some(palette.accent_primary),
        Attention::NeedsAnswer => Some(palette.warn_primary),
    }
}

fn format_timestamp(local: i64, local_now: i64) -> String {
    let day = local.div_euclid(SECONDS_PER_DAY);
    let now_day = local_now.div_euclid(SECONDS_PER_DAY);
    let delta_days = now_day - day;
    if delta_days == 0 {
        let sec = local.rem_euclid(SECONDS_PER_DAY);
        let hour24 = sec / SECONDS_PER_HOUR;
        let minute = (sec % SECONDS_PER_HOUR) / SECONDS_PER_MINUTE;
        let suffix = if hour24 >= HOURS_HALF_DAY { "PM" } else { "AM" };
        let hour12 = match hour24 % HOURS_HALF_DAY {
            0 => HOURS_HALF_DAY,
            h => h,
        };
        return format!("{hour12}:{minute:02} {suffix}");
    }
    if delta_days == 1 {
        return "Yesterday".to_owned();
    }
    let idx = day.rem_euclid(DAYS_IN_WEEK) as usize;
    WEEKDAYS[idx].to_owned()
}
