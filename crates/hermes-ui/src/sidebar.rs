use std::rc::Rc;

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
use crate::tokens::{self, Appearance, Palette};

pub type SelectBotHandler = Rc<dyn Fn(&str, &mut Window, &mut App)>;
pub(crate) type ClickHandler = Rc<dyn Fn(&mut Window, &mut App)>;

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
    pub now_unix: i64,
    pub utc_offset: i64,
    pub avatar_t: f32,
    pub on_select: SelectBotHandler,
    pub on_new_bot: ClickHandler,
    pub on_plugins: ClickHandler,
    pub on_account: ClickHandler,
}

pub(crate) fn activity_to_avatar_state(activity: &Activity) -> State {
    match activity {
        Activity::Idle => State::Idle,
        Activity::Thinking { .. } => State::Thinking,
        Activity::Working { .. } | Activity::Streaming => State::Working,
        Activity::Blocked => State::Blocked,
    }
}

pub(crate) fn sidebar(props: Sidebar<'_>, window: &Window, cx: &App) -> impl IntoElement {
    let palette = tokens::palette(props.appearance);
    let query = props.search.read(cx).value().trim().to_lowercase();
    let matching: Vec<BotSummary> = props
        .bots
        .iter()
        .filter(|bot| matches_query(bot, &query))
        .cloned()
        .collect();
    let rows: Vec<AnyElement> = ordered_entries(&matching)
        .into_iter()
        .map(|entry| match entry {
            RosterEntry::Section(name) => section_header(name, palette).into_any_element(),
            RosterEntry::Bot(bot) => roster_row(
                bot,
                props.selected == Some(bot.profile.as_str()),
                palette,
                props.now_unix + props.utc_offset,
                props.utc_offset,
                props.avatar_t,
                props.on_select.clone(),
            )
            .into_any_element(),
        })
        .collect();
    let no_matches = rows.is_empty() && !query.is_empty();

    div()
        .id("sidebar")
        .test_support()
        .relative()
        .w(px(tokens::SIDEBAR_WIDTH))
        .h_full()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .bg(rgb(palette.sidebar))
        .child(title_bar(palette, props.on_new_bot))
        .child(search_field(props.search, palette, window, cx))
        .child(
            div()
                .id("sidebar-roster")
                .test_support()
                .mt(px(tokens::ROSTER_TOP_MARGIN))
                .px(px(tokens::ROSTER_PAD_X))
                .pb(px(tokens::ROSTER_PAD_X))
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(tokens::ROSTER_ROW_GAP))
                .children(rows)
                .when(no_matches, |d| {
                    d.child(
                        div()
                            .id("sidebar-no-matches")
                            .test_support()
                            .px(px(tokens::ROSTER_ROW_PAD))
                            .py(px(tokens::ROSTER_ROW_PAD))
                            .text_size(px(tokens::FONT_SIZE_SUB))
                            .line_height(px(tokens::LINE_HEIGHT_SUB))
                            .text_color(rgba(palette.ink_40))
                            .child(NO_MATCHES),
                    )
                }),
        )
        .child(
            div()
                .id("sidebar-footer")
                .test_support()
                .px(px(tokens::FOOTER_PAD))
                .pb(px(tokens::FOOTER_PAD))
                .flex_shrink_0()
                .flex()
                .flex_col()
                .gap(px(tokens::FOOTER_GAP))
                .child(footer_row(
                    "sidebar-plugins",
                    "Plugins",
                    icon(
                        Icon::Plug,
                        tokens::PLUG_ICON_WIDTH,
                        tokens::PLUG_ICON_HEIGHT,
                        rgb(palette.ink),
                    ),
                    props.active_footer == Some(FooterRow::Plugins),
                    palette,
                    props.on_plugins,
                ))
                .child(footer_row(
                    "sidebar-account",
                    props.account,
                    icon(
                        Icon::Person,
                        tokens::PERSON_ICON_SIZE,
                        tokens::PERSON_ICON_SIZE,
                        rgba(palette.ink_60),
                    ),
                    props.active_footer == Some(FooterRow::Account),
                    palette,
                    props.on_account,
                )),
        )
        .child(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .right_0()
                .w(px(tokens::HAIRLINE))
                .bg(rgba(palette.ink_10)),
        )
}

fn matches_query(bot: &BotSummary, query: &str) -> bool {
    query.is_empty()
        || bot.name.to_lowercase().contains(query)
        || bot.preview.to_lowercase().contains(query)
}

fn ordered_entries(bots: &[BotSummary]) -> Vec<RosterEntry<'_>> {
    let mut entries: Vec<RosterEntry<'_>> = bots
        .iter()
        .filter(|bot| bot.pinned)
        .map(RosterEntry::Bot)
        .collect();

    let mut sections: Vec<&str> = Vec::new();
    for section in bots
        .iter()
        .filter(|bot| !bot.pinned)
        .filter_map(|bot| bot.section.as_deref())
    {
        if !sections.contains(&section) {
            sections.push(section);
        }
    }
    for section in sections {
        entries.push(RosterEntry::Section(section));
        entries.extend(
            bots.iter()
                .filter(|bot| !bot.pinned && bot.section.as_deref() == Some(section))
                .map(RosterEntry::Bot),
        );
    }

    entries.extend(
        bots.iter()
            .filter(|bot| !bot.pinned && bot.section.is_none())
            .map(RosterEntry::Bot),
    );
    entries
}

fn title_bar(palette: Palette, on_new_bot: ClickHandler) -> impl IntoElement {
    div()
        .id("sidebar-titlebar")
        .test_support()
        .h(px(tokens::TITLE_BAR_HEIGHT))
        .px(px(tokens::TITLE_BAR_PAD_X))
        .flex_shrink_0()
        .flex()
        .flex_row()
        .items_center()
        .justify_end()
        .child(icon_button(
            "sidebar-new-bot",
            "New Bot",
            icon(
                Icon::Plus,
                tokens::PLUS_ICON_SIZE,
                tokens::PLUS_ICON_SIZE,
                rgba(palette.ink_60),
            ),
            palette,
            on_new_bot,
        ))
}

pub(crate) fn icon_button(
    id: &'static str,
    label: &'static str,
    glyph: Svg,
    palette: Palette,
    on_click: ClickHandler,
) -> impl IntoElement {
    div()
        .id(id)
        .test_support()
        .role(Role::Button)
        .aria_label(label)
        .w(px(tokens::ICON_BUTTON_SIZE))
        .h(px(tokens::ICON_BUTTON_SIZE))
        .rounded(px(tokens::ICON_BUTTON_RADIUS))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|s| s.bg(rgba(palette.hover)))
        .on_click(move |_, window, cx| on_click(window, cx))
        .child(glyph)
}

fn search_field(
    search: &Entity<InputState>,
    palette: Palette,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    let focused = search.read(cx).focus_handle(cx).is_focused(window);
    let input = search.clone();
    div()
        .px(px(tokens::SEARCH_OUTER_PAD_X))
        .pt(px(tokens::SEARCH_OUTER_PAD_TOP))
        .flex_shrink_0()
        .child(
            div()
                .id("sidebar-search")
                .test_support()
                .h(px(tokens::SEARCH_HEIGHT))
                .w_full()
                .rounded(px(tokens::SEARCH_RADIUS))
                .pl(px(tokens::SEARCH_PAD_LEFT))
                .pr(px(tokens::SEARCH_PAD_RIGHT))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(tokens::SEARCH_GAP))
                .bg(rgba(palette.control_fill))
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    let handle = input.read(cx).focus_handle(cx);
                    window.focus(&handle, cx);
                })
                .child(icon(
                    Icon::Search,
                    tokens::SEARCH_ICON_SIZE,
                    tokens::SEARCH_ICON_SIZE,
                    rgba(palette.ink_40),
                ))
                .child(
                    InputBase::new("sidebar-search-input")
                        .semantic_owner(search.entity_id())
                        .role(RoleOverride::Presentational)
                        .focused(focused)
                        .flex_1()
                        .min_w_0()
                        .text_size(px(tokens::FONT_SIZE_BODY))
                        .line_height(px(tokens::LINE_HEIGHT_BODY))
                        .text_color(rgb(palette.ink))
                        .child(search.clone()),
                ),
        )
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
        .rounded(px(tokens::ROSTER_ROW_RADIUS))
        .flex_shrink_0()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(tokens::FOOTER_ROW_GAP))
        .cursor_pointer()
        .when(selected, |d| d.bg(rgba(palette.selected)))
        .when(!selected, |d| d.hover(|s| s.bg(rgba(palette.hover))))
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
                .bg(rgb(palette.panel))
                .border(px(tokens::SUBTLE_BORDER))
                .border_color(rgba(palette.ink_10))
                .child(glyph),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(tokens::FONT_SIZE_SUB))
                .line_height(px(tokens::LINE_HEIGHT_SUB))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(palette.ink))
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
        .text_size(px(tokens::FONT_SIZE_META))
        .line_height(px(tokens::LINE_HEIGHT_META))
        .text_color(rgba(palette.ink_60))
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
    let attention_color = match bot.attention {
        Attention::None => None,
        Attention::Unread => Some(palette.brand),
        Attention::NeedsAnswer => Some(palette.warning),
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
        .rounded(px(tokens::ROSTER_ROW_RADIUS))
        .flex_shrink_0()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(tokens::ROSTER_ROW_PAD))
        .cursor_pointer()
        .when(selected, |d| d.bg(rgba(palette.selected)))
        .when(!selected, |d| d.hover(|s| s.bg(rgba(palette.hover))))
        .on_click(move |_, window, cx| on_select(&profile, window, cx))
        .child(
            div()
                .id("roster-avatar")
                .test_support()
                .w(px(tokens::ROSTER_AVATAR_SIZE))
                .h(px(tokens::ROSTER_AVATAR_SIZE))
                .flex_shrink_0()
                .child(Avatar::new(avatar_pose, px(tokens::ROSTER_AVATAR_SIZE))),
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
                                .text_size(px(tokens::FONT_SIZE_BODY))
                                .line_height(px(tokens::LINE_HEIGHT_BODY))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(palette.ink))
                                .child(bot.name.clone()),
                        )
                        .when(!time_label.is_empty(), |d| {
                            d.child(
                                div()
                                    .flex_shrink_0()
                                    .whitespace_nowrap()
                                    .text_size(px(tokens::FONT_SIZE_META))
                                    .line_height(px(tokens::LINE_HEIGHT_META))
                                    .text_color(rgba(palette.ink_40))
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
                                .text_size(px(tokens::FONT_SIZE_SUB))
                                .line_height(px(tokens::LINE_HEIGHT_SUB))
                                .text_color(rgba(palette.ink_60))
                                .child(bot.preview.clone()),
                        )
                        .when_some(attention_color, |d, color| {
                            d.child(
                                div()
                                    .id("roster-unread")
                                    .test_support()
                                    .w(px(tokens::UNREAD_MARK_SIZE))
                                    .h(px(tokens::UNREAD_MARK_SIZE))
                                    .rounded_full()
                                    .flex_shrink_0()
                                    .bg(rgb(color)),
                            )
                        }),
                ),
        )
}

fn format_timestamp(local: i64, local_now: i64) -> String {
    let unix = local;
    let day = unix.div_euclid(SECONDS_PER_DAY);
    let now_day = local_now.div_euclid(SECONDS_PER_DAY);
    let delta_days = now_day - day;
    if delta_days == 0 {
        let sec = unix.rem_euclid(SECONDS_PER_DAY);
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
