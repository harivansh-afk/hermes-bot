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
use hermes_avatar::{Identity, State, pose};
use hermes_core::{Activity, Attention, BotSummary};

use crate::avatar::Avatar;
use crate::icon::{Icon, icon};
use crate::motion::{RoundButton, round_button};
use crate::tokens::{self, Appearance, Palette};

pub type SelectBotHandler = Rc<dyn Fn(&str, &mut Window, &mut App)>;
pub type ClickHandler = Rc<dyn Fn(&mut Window, &mut App)>;
pub(crate) type DragStartHandler = Rc<dyn Fn(Point<Pixels>, &mut Window, &mut App)>;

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
const RAIL_TOOLTIP_DELAY: Duration = Duration::from_millis(120);

enum RosterEntry<'a> {
    Section(&'a str),
    Bot(&'a BotSummary),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FooterRow {
    Plugins,
    Account,
}

pub(crate) struct Sidebar<'a> {
    pub bots: &'a [BotSummary],
    pub selected: Option<&'a str>,
    pub active_footer: Option<FooterRow>,
    pub search: &'a Entity<InputState>,
    pub account: &'a str,
    pub appearance: Appearance,
    pub width: f32,
    pub rail: bool,
    pub now_unix: i64,
    pub utc_offset: i64,
    pub avatar_t: f32,
    pub on_select: SelectBotHandler,
    pub on_new_bot: ClickHandler,
    pub on_toggle_compact: ClickHandler,
    pub on_plugins: ClickHandler,
    pub on_account: ClickHandler,
    pub on_resize_start: DragStartHandler,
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

pub(crate) fn sidebar(props: Sidebar<'_>, window: &mut Window, cx: &mut App) -> impl IntoElement {
    let palette = tokens::palette(props.appearance);
    let query = if props.rail {
        String::new()
    } else {
        props.search.read(cx).value().trim().to_lowercase()
    };
    let matching: Vec<BotSummary> = props
        .bots
        .iter()
        .filter(|bot| matches_query(bot, &query))
        .cloned()
        .collect();
    let pinned: Vec<&BotSummary> = matching.iter().filter(|bot| bot.pinned).collect();
    let unpinned: Vec<&BotSummary> = matching.iter().filter(|bot| !bot.pinned).collect();
    let no_matches = matching.is_empty() && !query.is_empty();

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
            props.selected,
            palette,
            props.avatar_t,
            props.on_select.clone(),
        )
        .into_any_element()
    } else {
        expanded_roster(&props, &pinned, &unpinned, no_matches, palette).into_any_element()
    };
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

fn matches_query(bot: &BotSummary, query: &str) -> bool {
    query.is_empty()
        || bot.name.to_lowercase().contains(query)
        || bot.preview.to_lowercase().contains(query)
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

fn expanded_roster(
    props: &Sidebar<'_>,
    pinned: &[&BotSummary],
    unpinned: &[&BotSummary],
    no_matches: bool,
    palette: Palette,
) -> impl IntoElement {
    let entries = ordered_unpinned(unpinned);
    let local_now = props.now_unix + props.utc_offset;
    let rows: Vec<AnyElement> = entries
        .into_iter()
        .map(|entry| match entry {
            RosterEntry::Section(name) => section_header(name, palette).into_any_element(),
            RosterEntry::Bot(bot) => roster_row(
                bot,
                props.selected == Some(bot.profile.as_str()),
                palette,
                local_now,
                props.utc_offset,
                props.avatar_t,
                props.on_select.clone(),
            )
            .into_any_element(),
        })
        .collect();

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
        .when(!pinned.is_empty(), |d| {
            d.child(pinned_grid(
                pinned,
                props.selected,
                palette,
                props.avatar_t,
                props.on_select.clone(),
            ))
        })
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(tokens::ROSTER_ROW_GAP))
                .children(rows),
        )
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
}

fn pinned_grid(
    pinned: &[&BotSummary],
    selected: Option<&str>,
    palette: Palette,
    avatar_t: f32,
    on_select: SelectBotHandler,
) -> impl IntoElement {
    let tiles = pinned.iter().map(|bot| {
        pinned_tile(
            bot,
            selected == Some(bot.profile.as_str()),
            palette,
            avatar_t,
            on_select.clone(),
        )
    });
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
    selected: bool,
    palette: Palette,
    avatar_t: f32,
    on_select: SelectBotHandler,
) -> impl IntoElement {
    let avatar_pose = pose(
        Identity::from_name(&bot.profile),
        activity_to_avatar_state(&bot.activity),
        avatar_t,
    );
    let profile = bot.profile.clone();
    let attention_color = attention_color(bot.attention, palette);

    div()
        .id(SharedString::from(format!("roster-row-{}", bot.profile)))
        .test_support()
        .role(Role::ListItem)
        .aria_label(bot.name.clone())
        .aria_selected(selected)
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
        .child(
            div()
                .id("roster-avatar")
                .test_support()
                .relative()
                .w(px(tokens::PINNED_AVATAR_SIZE))
                .h(px(tokens::PINNED_AVATAR_SIZE))
                .flex_shrink_0()
                .child(Avatar::new(avatar_pose, px(tokens::PINNED_AVATAR_SIZE)))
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

fn rail_roster(
    pinned: &[&BotSummary],
    unpinned: &[&BotSummary],
    selected: Option<&str>,
    palette: Palette,
    avatar_t: f32,
    on_select: SelectBotHandler,
) -> impl IntoElement {
    let pinned_items = pinned.iter().map(|bot| {
        rail_item(
            bot,
            selected == Some(bot.profile.as_str()),
            palette,
            avatar_t,
            on_select.clone(),
        )
    });
    let unpinned_items = unpinned.iter().map(|bot| {
        rail_item(
            bot,
            selected == Some(bot.profile.as_str()),
            palette,
            avatar_t,
            on_select.clone(),
        )
    });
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
    selected: bool,
    palette: Palette,
    avatar_t: f32,
    on_select: SelectBotHandler,
) -> impl IntoElement {
    let avatar_pose = pose(
        Identity::from_name(&bot.profile),
        activity_to_avatar_state(&bot.activity),
        avatar_t,
    );
    let profile = bot.profile.clone();
    let tooltip_name = bot.name.clone();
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
        .child(
            div()
                .id("roster-avatar")
                .test_support()
                .relative()
                .w(px(tokens::ROSTER_AVATAR_SIZE))
                .h(px(tokens::ROSTER_AVATAR_SIZE))
                .flex_shrink_0()
                .child(Avatar::new(avatar_pose, px(tokens::ROSTER_AVATAR_SIZE)))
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

fn ordered_unpinned<'a>(bots: &[&'a BotSummary]) -> Vec<RosterEntry<'a>> {
    let mut entries = Vec::new();
    let mut sections: Vec<&str> = Vec::new();
    for section in bots.iter().filter_map(|bot| bot.section.as_deref()) {
        if !sections.contains(&section) {
            sections.push(section);
        }
    }
    for section in sections {
        entries.push(RosterEntry::Section(section));
        entries.extend(
            bots.iter()
                .copied()
                .filter(|bot| bot.section.as_deref() == Some(section))
                .map(RosterEntry::Bot),
        );
    }
    entries.extend(
        bots.iter()
            .copied()
            .filter(|bot| bot.section.is_none())
            .map(RosterEntry::Bot),
    );
    entries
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

fn section_header(name: &str, palette: Palette) -> impl IntoElement {
    div()
        .id(SharedString::from(format!("roster-section-{name}")))
        .test_support()
        .px(px(tokens::ROSTER_SECTION_PAD_X))
        .pt(px(tokens::ROSTER_SECTION_PAD_TOP))
        .pb(px(tokens::ROSTER_SECTION_PAD_BOTTOM))
        .text_size(px(tokens::FONT_SIZE_XS))
        .line_height(px(tokens::LINE_HEIGHT_XS))
        .text_color(rgba(palette.text_secondary))
        .child(name.to_owned())
}

fn roster_row(
    bot: &BotSummary,
    selected: bool,
    palette: Palette,
    local_now: i64,
    utc_offset: i64,
    avatar_t: f32,
    on_select: SelectBotHandler,
) -> impl IntoElement {
    let avatar_pose = pose(
        Identity::from_name(&bot.profile),
        activity_to_avatar_state(&bot.activity),
        avatar_t,
    );
    let time_label = bot
        .last_active_unix
        .map(|ts| format_timestamp(ts + utc_offset, local_now))
        .unwrap_or_default();
    let attention = attention_color(bot.attention, palette);
    let preview_color = if bot.attention == Attention::NeedsAnswer {
        rgb(palette.warn_text)
    } else {
        rgba(palette.text_secondary)
    };
    let profile = bot.profile.clone();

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
        .child(
            div()
                .id("roster-avatar")
                .test_support()
                .relative()
                .w(px(tokens::ROSTER_AVATAR_SIZE))
                .h(px(tokens::ROSTER_AVATAR_SIZE))
                .flex_shrink_0()
                .child(Avatar::new(avatar_pose, px(tokens::ROSTER_AVATAR_SIZE)))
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
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(tokens::FONT_SIZE_BASE))
                                .line_height(px(tokens::LINE_HEIGHT_BASE))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(palette.text_primary))
                                .child(bot.name.clone()),
                        )
                        .when(!time_label.is_empty(), |d| {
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
                .child(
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
                ),
        )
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
