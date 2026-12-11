use gpui_kit::{prelude::FluentBuilder as _, *};
use hermes_avatar::{Identity, pose};
use hermes_core::{BotSummary, Routine};

use crate::avatar::Avatar;
use crate::icon::{Icon, icon};
use crate::sidebar::{ClickHandler, DragStartHandler, activity_to_avatar_state};
use crate::tokens::{self, Palette};

const NO_ROUTINES: &str = "No routines yet";
const PAUSED: &str = "Paused";

pub(crate) struct DetailsPanel<'a> {
    pub bot: &'a BotSummary,
    pub routines: Option<&'a [Routine]>,
    pub avatar_t: f32,
    pub width: f32,
    pub open: bool,
    pub docked: bool,
    pub progress: f32,
    pub palette: Palette,
    pub on_close: ClickHandler,
    pub on_resize_start: DragStartHandler,
    pub on_resize_reset: ClickHandler,
}

const MIN_OPENING_WIDTH: f32 = tokens::HEADER_BUTTON_SIZE + tokens::DETAILS_PAD_X * 2.0;

pub(crate) fn inspector(props: DetailsPanel<'_>, header: impl IntoElement) -> AnyElement {
    let palette = props.palette;
    let body = panel_body(props.bot, props.routines, props.avatar_t, palette);
    let resizer = resize_handle(props.on_resize_start, props.on_resize_reset);

    if props.docked {
        let visible_width = if props.open {
            MIN_OPENING_WIDTH + (props.width - MIN_OPENING_WIDTH).max(0.0) * props.progress
        } else {
            (props.width * props.progress).max(0.0)
        };
        return div()
            .id("inspector")
            .test_support()
            .relative()
            .w(px(visible_width))
            .h_full()
            .overflow_hidden()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .bg(rgb(palette.bg_pane))
            .child(header)
            .child(
                div()
                    .w(px(props.width))
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(body),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left_0()
                    .w(px(tokens::BORDER_HAIRLINE))
                    .bg(rgba(palette.border_tertiary)),
            )
            .child(resizer)
            .into_any_element();
    }

    let slide_offset = (props.width + tokens::DETAILS_OVERLAY_INSET) * (1.0 - props.progress);
    let on_close = props.on_close;

    div()
        .id("inspector-overlay")
        .test_support()
        .absolute()
        .inset_0()
        .on_mouse_down(MouseButton::Left, move |_, window, cx| on_close(window, cx))
        .child(
            div()
                .id("inspector")
                .test_support()
                .absolute()
                .top(px(tokens::DETAILS_OVERLAY_INSET))
                .bottom(px(tokens::DETAILS_OVERLAY_INSET))
                .right(px(tokens::DETAILS_OVERLAY_INSET - slide_offset))
                .w(px(props.width))
                .rounded(px(tokens::RADIUS_OVERLAY))
                .overflow_hidden()
                .bg(rgb(palette.bg_elevated))
                .border(px(tokens::BORDER_HAIRLINE))
                .border_color(rgba(palette.border_secondary))
                .shadow(tokens::popover_shadows(palette))
                .flex()
                .flex_col()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(header)
                .child(body)
                .child(resizer),
        )
        .into_any_element()
}

fn resize_handle(on_resize_start: DragStartHandler, on_resize_reset: ClickHandler) -> AnyElement {
    div()
        .id("inspector-resizer")
        .test_support()
        .absolute()
        .top_0()
        .bottom_0()
        .left_0()
        .w(px(tokens::SIDEBAR_RESIZER_WIDTH))
        .cursor(CursorStyle::ResizeLeftRight)
        .on_mouse_down(MouseButton::Left, move |event, window, cx| {
            cx.stop_propagation();
            if event.click_count >= 2 {
                on_resize_reset(window, cx);
            } else {
                on_resize_start(event.position, window, cx);
            }
        })
        .into_any_element()
}

fn panel_body(
    bot: &BotSummary,
    routines: Option<&[Routine]>,
    avatar_t: f32,
    palette: Palette,
) -> impl IntoElement {
    let avatar_pose = pose(
        Identity::from_name(&bot.profile),
        activity_to_avatar_state(&bot.activity),
        avatar_t,
    );
    div()
        .id("inspector-body")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .px(px(tokens::DETAILS_PAD_X))
        .pb(px(tokens::DETAILS_PAD_X))
        .flex()
        .flex_col()
        .child(
            div()
                .py(px(tokens::DETAILS_IDENTITY_PAD_Y))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(tokens::DETAILS_IDENTITY_GAP))
                .child(
                    div()
                        .id("inspector-avatar")
                        .test_support()
                        .w(px(tokens::DETAILS_AVATAR_SIZE))
                        .h(px(tokens::DETAILS_AVATAR_SIZE))
                        .flex_shrink_0()
                        .child(Avatar::new(avatar_pose, px(tokens::DETAILS_AVATAR_SIZE))),
                )
                .child(
                    div()
                        .id("inspector-name")
                        .test_support()
                        .text_size(px(tokens::FONT_SIZE_BASE))
                        .line_height(px(tokens::LINE_HEIGHT_BASE))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(palette.text_primary))
                        .child(bot.name.clone()),
                )
                .when(!bot.description.is_empty(), |d| {
                    d.child(caption(
                        "inspector-description",
                        bot.description.clone(),
                        tokens::FONT_SIZE_SM,
                        tokens::LINE_HEIGHT_SM,
                        rgba(palette.text_secondary),
                    ))
                })
                .when(!bot.model.is_empty(), |d| {
                    d.child(caption(
                        "inspector-model",
                        bot.model.clone(),
                        tokens::FONT_SIZE_XS,
                        tokens::LINE_HEIGHT_XS,
                        rgba(palette.text_tertiary),
                    ))
                }),
        )
        .when_some(routines, |d, routines| {
            d.child(routine_list(routines, palette))
        })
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
                .text_size(px(tokens::FONT_SIZE_XS))
                .line_height(px(tokens::LINE_HEIGHT_XS))
                .text_color(rgba(palette.text_secondary))
                .child("Routines"),
        )
        .when(routines.is_empty(), |d| {
            d.child(
                div()
                    .id("inspector-no-routines")
                    .test_support()
                    .px(px(tokens::ROUTINE_ROW_PAD_X))
                    .py(px(tokens::ROUTINE_ROW_PAD_Y))
                    .text_size(px(tokens::FONT_SIZE_SM))
                    .line_height(px(tokens::LINE_HEIGHT_SM))
                    .text_color(rgba(palette.text_quaternary))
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
        (
            Icon::Clock,
            rgb(palette.success_primary),
            routine.schedule.as_str(),
        )
    } else {
        (Icon::Pause, rgba(palette.icon_secondary), PAUSED)
    };
    div()
        .id(("inspector-routine", index))
        .test_support()
        .role(Role::ListItem)
        .aria_label(format!("{}, {schedule}", routine.name))
        .px(px(tokens::ROUTINE_ROW_PAD_X))
        .py(px(tokens::ROUTINE_ROW_PAD_Y))
        .rounded(px(tokens::RADIUS_MD))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(tokens::ROUTINE_ROW_GAP))
        .text_size(px(tokens::FONT_SIZE_SM))
        .line_height(px(tokens::LINE_HEIGHT_SM))
        .hover(|s| s.bg(rgba(palette.bg_hover)))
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
                        .text_color(rgb(palette.text_primary))
                        .child(routine.name.clone()),
                )
                .child(
                    div()
                        .truncate()
                        .text_color(rgba(palette.text_secondary))
                        .child(schedule.to_owned()),
                ),
        )
}
