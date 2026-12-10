use gpui_kit::*;
use hermes_avatar::{Identity, pose};
use hermes_core::BotSummary;

use crate::avatar::Avatar;
use crate::sidebar::activity_to_avatar_state;
use crate::tokens::{self, Palette};

pub(crate) fn inspector(
    bot: &BotSummary,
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
                        ),
                ),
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
