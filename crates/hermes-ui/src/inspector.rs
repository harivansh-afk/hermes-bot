use gpui_kit::{prelude::FluentBuilder as _, *};
use hermes_avatar::{Identity, pose};
use hermes_core::{BotSummary, Routine};

use crate::avatar::Avatar;
use crate::icon::{Icon, icon};
use crate::sidebar::activity_to_avatar_state;
use crate::tokens::{self, Palette};

const NO_ROUTINES: &str = "No routines yet";
const PAUSED: &str = "Paused";

pub(crate) fn inspector(
    bot: &BotSummary,
    routines: Option<&[Routine]>,
    avatar_t: f32,
    palette: Palette,
    header: impl IntoElement,
) -> impl IntoElement {
    let avatar_pose = pose(
        Identity::from_name(&bot.profile),
        activity_to_avatar_state(&bot.activity),
        avatar_t,
    );
    div()
        .id("inspector")
        .test_support()
        .relative()
        .w(px(tokens::INSPECTOR_WIDTH))
        .h_full()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .bg(rgb(palette.panel))
        .child(header)
        .child(
            div()
                .id("inspector-body")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px(px(tokens::INSPECTOR_PAD_X))
                .pb(px(tokens::INSPECTOR_PAD_X))
                .flex()
                .flex_col()
                .child(
                    div()
                        .py(px(tokens::INSPECTOR_IDENTITY_PAD_Y))
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(tokens::INSPECTOR_IDENTITY_GAP))
                        .child(
                            div()
                                .id("inspector-avatar")
                                .test_support()
                                .w(px(tokens::INSPECTOR_AVATAR_SIZE))
                                .h(px(tokens::INSPECTOR_AVATAR_SIZE))
                                .flex_shrink_0()
                                .child(Avatar::new(avatar_pose, px(tokens::INSPECTOR_AVATAR_SIZE))),
                        )
                        .child(
                            div()
                                .id("inspector-name")
                                .test_support()
                                .text_size(px(tokens::FONT_SIZE_BODY))
                                .line_height(px(tokens::LINE_HEIGHT_BODY))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(palette.ink))
                                .child(bot.name.clone()),
                        )
                        .when(!bot.description.is_empty(), |d| {
                            d.child(caption(
                                "inspector-description",
                                bot.description.clone(),
                                tokens::FONT_SIZE_SUB,
                                tokens::LINE_HEIGHT_SUB,
                                rgba(palette.ink_60),
                            ))
                        })
                        .when(!bot.model.is_empty(), |d| {
                            d.child(caption(
                                "inspector-model",
                                bot.model.clone(),
                                tokens::FONT_SIZE_META,
                                tokens::LINE_HEIGHT_META,
                                rgba(palette.ink_40),
                            ))
                        }),
                )
                .when_some(routines, |d, routines| {
                    d.child(routine_list(routines, palette))
                }),
        )
        .child(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left_0()
                .w(px(tokens::HAIRLINE))
                .bg(rgba(palette.ink_15)),
        )
}

fn caption(
    id: &'static str,
    text: String,
    size: f32,
    line_height: f32,
    color: Rgba,
) -> impl IntoElement {
    div()
        .id(id)
        .test_support()
        .role(Role::Label)
        .aria_label(text.clone())
        .w_full()
        .text_center()
        .text_size(px(size))
        .line_height(px(line_height))
        .text_color(color)
        .child(text)
}

fn routine_list(routines: &[Routine], palette: Palette) -> impl IntoElement {
    div()
        .id("inspector-routines")
        .test_support()
        .flex()
        .flex_col()
        .child(
            div()
                .px(px(tokens::ROUTINE_ROW_PAD_X))
                .pt(px(tokens::ROUTINE_HEADING_PAD_TOP))
                .pb(px(tokens::ROUTINE_HEADING_PAD_BOTTOM))
                .text_size(px(tokens::FONT_SIZE_META))
                .line_height(px(tokens::LINE_HEIGHT_META))
                .text_color(rgba(palette.ink_60))
                .child("Routines"),
        )
        .when(routines.is_empty(), |d| {
            d.child(
                div()
                    .id("inspector-no-routines")
                    .test_support()
                    .px(px(tokens::ROUTINE_ROW_PAD_X))
                    .py(px(tokens::ROUTINE_ROW_PAD_Y))
                    .text_size(px(tokens::FONT_SIZE_SUB))
                    .line_height(px(tokens::LINE_HEIGHT_SUB))
                    .text_color(rgba(palette.ink_40))
                    .child(NO_ROUTINES),
            )
        })
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(tokens::ROUTINE_LIST_GAP))
                .children(
                    routines
                        .iter()
                        .enumerate()
                        .map(|(index, routine)| routine_row(index, routine, palette)),
                ),
        )
}

fn routine_row(index: usize, routine: &Routine, palette: Palette) -> impl IntoElement {
    let (glyph, color, schedule) = if routine.enabled {
        (Icon::Clock, rgb(palette.success), routine.schedule.as_str())
    } else {
        (Icon::Pause, rgba(palette.ink_60), PAUSED)
    };
    div()
        .id(("inspector-routine", index))
        .test_support()
        .role(Role::ListItem)
        .aria_label(format!("{}, {schedule}", routine.name))
        .px(px(tokens::ROUTINE_ROW_PAD_X))
        .py(px(tokens::ROUTINE_ROW_PAD_Y))
        .rounded(px(tokens::ROUTINE_ROW_RADIUS))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(tokens::ROUTINE_ROW_GAP))
        .text_size(px(tokens::FONT_SIZE_SUB))
        .line_height(px(tokens::LINE_HEIGHT_SUB))
        .hover(|s| s.bg(rgba(palette.hover)))
        .child(icon(
            glyph,
            tokens::ROUTINE_ICON_SIZE,
            tokens::ROUTINE_ICON_SIZE,
            color,
        ))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .truncate()
                        .text_color(rgb(palette.ink))
                        .child(routine.name.clone()),
                )
                .child(
                    div()
                        .truncate()
                        .text_color(rgba(palette.ink_60))
                        .child(schedule.to_owned()),
                ),
        )
}
