use gpui_kit::*;
use hermes_core::{Step, ToolOutcome};

use crate::tokens::{self, Palette};

pub(crate) fn step_list(steps: &[Step], palette: Palette) -> AnyElement {
    div()
        .id("steps-list")
        .test_support()
        .flex()
        .flex_col()
        .gap(px(tokens::FOLD_CALL_GAP))
        .children(steps.iter().enumerate().map(|(index, step)| {
            let (label, detail, dot_color) = match step {
                Step::Reasoning { text } => (
                    "Thinking".to_owned(),
                    text.lines().next().unwrap_or("").trim().to_owned(),
                    rgba(palette.icon_tertiary),
                ),
                Step::Tool(call) => {
                    let color = match call.outcome {
                        ToolOutcome::Running => rgb(palette.warn_primary),
                        ToolOutcome::Succeeded { .. } => rgb(palette.success_primary),
                        ToolOutcome::Failed { .. } => rgb(palette.danger_primary),
                    };
                    (call.name.clone(), call.context.clone(), color)
                }
            };
            div()
                .id(("steps-list-item", index))
                .test_support()
                .role(Role::ListItem)
                .aria_label(label.clone())
                .px(px(tokens::ROUTINE_ROW_PAD_X))
                .py(px(tokens::ROUTINE_ROW_PAD_Y))
                .rounded(px(tokens::RADIUS_MD))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(tokens::ROUTINE_ROW_GAP))
                .text_size(px(tokens::FONT_SIZE_SM))
                .line_height(px(tokens::LINE_HEIGHT_SM))
                .child(
                    div()
                        .w(px(tokens::STATUS_DOT_SIZE))
                        .h(px(tokens::STATUS_DOT_SIZE))
                        .rounded_full()
                        .flex_shrink_0()
                        .bg(dot_color),
                )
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
                                .child(label),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(px(tokens::FONT_SIZE_XS))
                                .line_height(px(tokens::LINE_HEIGHT_XS))
                                .text_color(rgba(palette.text_secondary))
                                .child(detail),
                        ),
                )
        }))
        .into_any_element()
}
