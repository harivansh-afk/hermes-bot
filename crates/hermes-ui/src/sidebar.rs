use std::rc::Rc;

use gpui_kit::{prelude::FluentBuilder as _, *};
use hermes_avatar::{Identity, State, pose};
use hermes_core::{Activity, Attention, BotSummary};

use crate::avatar::Avatar;
use crate::tokens::{self, Appearance, Palette};

pub type SelectBotHandler = Rc<dyn Fn(&str, &mut Window, &mut App)>;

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

enum RosterEntry<'a> {
    Section(&'a str),
    Bot(&'a BotSummary),
}

pub(crate) fn activity_to_avatar_state(activity: &Activity) -> State {
    match activity {
        Activity::Idle => State::Idle,
        Activity::Thinking { .. } => State::Thinking,
        Activity::Working { .. } | Activity::Streaming => State::Working,
        Activity::Blocked => State::Blocked,
    }
}

pub fn sidebar(
    bots: &[BotSummary],
    selected: Option<&str>,
    appearance: Appearance,
    now_unix: i64,
    avatar_t: f32,
    on_select: Option<SelectBotHandler>,
) -> impl IntoElement {
    let palette = tokens::palette(appearance);
    let entries = ordered_entries(bots);
    let rows = entries.into_iter().map(|entry| match entry {
        RosterEntry::Section(name) => section_header(name, palette).into_any_element(),
        RosterEntry::Bot(bot) => roster_row(
            bot,
            selected == Some(bot.profile.as_str()),
            palette,
            now_unix,
            avatar_t,
            on_select.clone(),
        )
        .into_any_element(),
    });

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
        .child(title_bar(palette))
        .child(search_field(palette))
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
                .children(rows),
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

fn title_bar(palette: Palette) -> impl IntoElement {
    let lights = [
        tokens::TRAFFIC_CLOSE,
        tokens::TRAFFIC_MINIMIZE,
        tokens::TRAFFIC_ZOOM,
    ]
    .into_iter()
    .map(|fill| {
        div()
            .w(px(tokens::TRAFFIC_LIGHT_SIZE))
            .h(px(tokens::TRAFFIC_LIGHT_SIZE))
            .rounded_full()
            .bg(rgb(fill))
            .border(px(tokens::SUBTLE_BORDER))
            .border_color(rgba(tokens::TRAFFIC_BORDER))
    });

    div()
        .id("sidebar-titlebar")
        .test_support()
        .h(px(tokens::TITLE_BAR_HEIGHT))
        .px(px(tokens::TITLE_BAR_PAD_X))
        .flex_shrink_0()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(tokens::TRAFFIC_LIGHT_GAP))
                .children(lights),
        )
        .child(
            div()
                .w(px(tokens::ICON_BUTTON_SIZE))
                .h(px(tokens::ICON_BUTTON_SIZE))
                .rounded(px(tokens::SEARCH_RADIUS))
                .flex()
                .items_center()
                .justify_center()
                .child(plus_glyph(px(tokens::PLUS_ICON_SIZE), rgba(palette.ink_60))),
        )
}

fn search_field(palette: Palette) -> impl IntoElement {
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
                .border(px(tokens::SUBTLE_BORDER))
                .border_color(rgba(palette.ink_10))
                .child(magnifier_glyph(
                    px(tokens::SEARCH_ICON_SIZE),
                    rgba(palette.ink_40),
                ))
                .child(
                    div()
                        .text_size(px(tokens::FONT_SIZE_BODY))
                        .line_height(px(tokens::LINE_HEIGHT_BODY))
                        .text_color(rgba(palette.ink_40))
                        .child("Search"),
                ),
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
    now_unix: i64,
    avatar_t: f32,
    on_select: Option<SelectBotHandler>,
) -> impl IntoElement {
    let avatar_pose = pose(
        Identity::from_name(&bot.profile),
        activity_to_avatar_state(&bot.activity),
        avatar_t,
    );
    let time_label = bot
        .last_active_unix
        .map(|ts| format_timestamp(ts, now_unix))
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
        .when_some(on_select, |d, handler| {
            d.on_click(move |_, window, cx| handler(&profile, window, cx))
        })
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

fn format_timestamp(unix: i64, now_unix: i64) -> String {
    let day = unix.div_euclid(SECONDS_PER_DAY);
    let now_day = now_unix.div_euclid(SECONDS_PER_DAY);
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

const PLUS_HALF_SPAN: f32 = 0.4;
const MAGNIFIER_CENTER: f32 = 0.42;
const MAGNIFIER_RADIUS: f32 = 0.30;
const CIRCLE_KAPPA: f32 = 0.5523;
const MAGNIFIER_HANDLE_START: f32 = 0.64;
const MAGNIFIER_HANDLE_END: f32 = 0.88;

pub(crate) fn plus_glyph(size: Pixels, color: Rgba) -> impl IntoElement {
    canvas(
        move |bounds, _, _| {
            let mut builder = PathBuilder::stroke(px(tokens::ICON_STROKE));
            let cx = bounds.center().x;
            let cy = bounds.center().y;
            let half = bounds.size.width * PLUS_HALF_SPAN;
            builder.move_to(point(cx - half, cy));
            builder.line_to(point(cx + half, cy));
            builder.move_to(point(cx, cy - half));
            builder.line_to(point(cx, cy + half));
            builder.build().ok()
        },
        move |_, path, window, _| {
            if let Some(path) = path {
                window.paint_path(path, color);
            }
        },
    )
    .w(size)
    .h(size)
    .flex_shrink_0()
}

fn magnifier_glyph(size: Pixels, color: Rgba) -> impl IntoElement {
    canvas(
        move |bounds, _, _| {
            let mut builder = PathBuilder::stroke(px(tokens::ICON_STROKE));
            let w: f32 = bounds.size.width.into();
            let ox = bounds.origin.x;
            let oy = bounds.origin.y;
            let cx = MAGNIFIER_CENTER * w;
            let cy = MAGNIFIER_CENTER * w;
            let r = MAGNIFIER_RADIUS * w;
            let k = r * CIRCLE_KAPPA;
            builder.move_to(point(ox + px(cx), oy + px(cy - r)));
            builder.cubic_bezier_to(
                point(ox + px(cx + r), oy + px(cy)),
                point(ox + px(cx + k), oy + px(cy - r)),
                point(ox + px(cx + r), oy + px(cy - k)),
            );
            builder.cubic_bezier_to(
                point(ox + px(cx), oy + px(cy + r)),
                point(ox + px(cx + r), oy + px(cy + k)),
                point(ox + px(cx + k), oy + px(cy + r)),
            );
            builder.cubic_bezier_to(
                point(ox + px(cx - r), oy + px(cy)),
                point(ox + px(cx - k), oy + px(cy + r)),
                point(ox + px(cx - r), oy + px(cy + k)),
            );
            builder.cubic_bezier_to(
                point(ox + px(cx), oy + px(cy - r)),
                point(ox + px(cx - r), oy + px(cy - k)),
                point(ox + px(cx - k), oy + px(cy - r)),
            );
            builder.move_to(point(
                ox + px(MAGNIFIER_HANDLE_START * w),
                oy + px(MAGNIFIER_HANDLE_START * w),
            ));
            builder.line_to(point(
                ox + px(MAGNIFIER_HANDLE_END * w),
                oy + px(MAGNIFIER_HANDLE_END * w),
            ));
            builder.build().ok()
        },
        move |_, path, window, _| {
            if let Some(path) = path {
                window.paint_path(path, color);
            }
        },
    )
    .w(size)
    .h(size)
    .flex_shrink_0()
}
