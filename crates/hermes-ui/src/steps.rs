use std::collections::HashSet;
use std::rc::Rc;

use gpui_kit::{prelude::FluentBuilder as _, *};
use hermes_core::{Step, ToolCall, ToolOutcome};

use crate::icon::{Icon, icon};
use crate::tokens::px;
use crate::tokens::{self, Palette};

pub(crate) type ToggleStepHandler = Rc<dyn Fn(usize, &mut Window, &mut App)>;

const SECONDS_PER_MINUTE: u64 = 60;
const PREVIEW_MAX_CHARS: usize = 80;

struct StepDisplay {
    icon_kind: Icon,
    icon_color: Rgba,
    title: String,
    preview: String,
    duration: Option<String>,
    detail: Option<String>,
}

pub fn step_list(steps: &[Step], palette: Palette) -> AnyElement {
    render_step_list(steps, None, None, palette)
}

pub(crate) fn interactive_step_list(
    steps: &[Step],
    expanded: &HashSet<usize>,
    on_toggle: ToggleStepHandler,
    palette: Palette,
) -> AnyElement {
    render_step_list(steps, Some(expanded), Some(on_toggle), palette)
}

fn render_step_list(
    steps: &[Step],
    expanded: Option<&HashSet<usize>>,
    on_toggle: Option<ToggleStepHandler>,
    palette: Palette,
) -> AnyElement {
    let rows = steps.iter().enumerate().map(|(index, step)| {
        let is_expanded = expanded.is_some_and(|set| set.contains(&index));
        render_step_row(index, step, is_expanded, on_toggle.clone(), palette)
    });

    div()
        .id("step-list")
        .test_support()
        .role(Role::List)
        .w_full()
        .rounded(px(tokens::BLOCK_RADIUS))
        .bg(rgb(palette.bg_elevated))
        .border(px(tokens::BORDER_HAIRLINE))
        .border_color(rgba(palette.border_secondary))
        .p(px(tokens::STEP_LIST_PAD))
        .flex()
        .flex_col()
        .gap(px(tokens::STEP_LIST_GAP))
        .children(rows)
        .into_any_element()
}

fn render_step_row(
    index: usize,
    step: &Step,
    expanded: bool,
    on_toggle: Option<ToggleStepHandler>,
    palette: Palette,
) -> impl IntoElement {
    let display = describe_step(step, palette);
    let has_detail = display.detail.is_some();
    let chevron = if expanded {
        Icon::ChevronDown
    } else {
        Icon::ChevronRight
    };

    let header = div()
        .id(("step-row", index))
        .test_support()
        .role(Role::Button)
        .aria_label(display.title.clone())
        .aria_expanded(expanded)
        .min_h(px(tokens::STEP_ROW_MIN_HEIGHT))
        .w_full()
        .rounded(px(tokens::RADIUS_MD))
        .px(px(tokens::STEP_ROW_PAD_X))
        .py(px(tokens::STEP_ROW_PAD_Y))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(tokens::STEP_ROW_GAP))
        .text_size(px(tokens::FONT_SIZE_SM))
        .line_height(px(tokens::LINE_HEIGHT_SM))
        .when(has_detail && on_toggle.is_some(), |d| {
            d.cursor_pointer().hover(|s| s.bg(rgba(palette.bg_hover)))
        })
        .when_some(on_toggle.filter(|_| has_detail), |d, handler| {
            d.on_click(move |_, window, cx| handler(index, window, cx))
        })
        .child(icon(
            display.icon_kind,
            tokens::STEP_ICON_SIZE,
            tokens::STEP_ICON_SIZE,
            display.icon_color,
        ))
        .child(
            div()
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(palette.text_primary))
                .whitespace_nowrap()
                .child(display.title),
        )
        .when(!display.preview.is_empty(), |d| {
            d.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_color(rgba(palette.text_secondary))
                    .child(display.preview),
            )
        })
        .when_some(display.duration, |d, dur| {
            d.child(
                div()
                    .flex_shrink_0()
                    .text_size(px(tokens::FONT_SIZE_XS))
                    .line_height(px(tokens::LINE_HEIGHT_XS))
                    .text_color(rgba(palette.text_tertiary))
                    .child(dur),
            )
        })
        .when(has_detail, |d| {
            d.child(icon(
                chevron,
                tokens::STEP_ICON_SIZE,
                tokens::STEP_ICON_SIZE,
                rgba(palette.icon_tertiary),
            ))
        });

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(tokens::STEP_LIST_GAP))
        .child(header)
        .when_some(display.detail.filter(|_| expanded), |d, detail| {
            d.child(
                div()
                    .id(("step-detail", index))
                    .test_support()
                    .ml(px(tokens::FOLD_DETAIL_INDENT))
                    .rounded(px(tokens::RADIUS_MD))
                    .bg(rgba(palette.bg_secondary))
                    .border(px(tokens::BORDER_HAIRLINE))
                    .border_color(rgba(palette.border_tertiary))
                    .px(px(tokens::FOLD_ROW_PAD_X))
                    .py(px(tokens::FOLD_ROW_PAD_Y))
                    .font_family("Menlo")
                    .text_size(px(tokens::FONT_SIZE_XS))
                    .line_height(px(tokens::LINE_HEIGHT_XS))
                    .text_color(rgba(palette.text_secondary))
                    .child(detail),
            )
        })
}

fn describe_step(step: &Step, palette: Palette) -> StepDisplay {
    match step {
        Step::Reasoning { text } => {
            let trimmed = text.trim();
            StepDisplay {
                icon_kind: Icon::Sparkle,
                icon_color: rgb(palette.accent_primary),
                title: "Thinking".to_owned(),
                preview: single_line_preview(trimmed),
                duration: None,
                detail: (!trimmed.is_empty()).then(|| trimmed.to_owned()),
            }
        }
        Step::Tool(call) => describe_tool(call, palette),
    }
}

fn describe_tool(call: &ToolCall, palette: Palette) -> StepDisplay {
    let (icon_kind, icon_color, duration) = match call.outcome {
        ToolOutcome::Running => (
            Icon::Wrench,
            rgb(palette.accent_primary),
            "running".to_owned(),
        ),
        ToolOutcome::Succeeded { seconds } => (
            Icon::Check,
            rgb(palette.success_primary),
            format_seconds(seconds),
        ),
        ToolOutcome::Failed { seconds } => (
            Icon::Close,
            rgb(palette.danger_primary),
            format!("failed · {}", format_seconds(seconds)),
        ),
    };
    let trimmed = call.context.trim();
    StepDisplay {
        icon_kind,
        icon_color,
        title: call.name.clone(),
        preview: single_line_preview(trimmed),
        duration: Some(duration),
        detail: (!trimmed.is_empty()).then(|| trimmed.to_owned()),
    }
}

fn single_line_preview(text: &str) -> String {
    let collapsed: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = collapsed.chars();
    let prefix: String = chars.by_ref().take(PREVIEW_MAX_CHARS).collect();
    if chars.next().is_some() {
        format!("{prefix}…")
    } else {
        prefix
    }
}

fn format_seconds(seconds: f64) -> String {
    let whole = seconds.round().max(0.0) as u64;
    if whole >= SECONDS_PER_MINUTE {
        let mins = whole / SECONDS_PER_MINUTE;
        let rem = whole % SECONDS_PER_MINUTE;
        return format!("{mins}m {rem}s");
    }
    if seconds < 1.0 && seconds > 0.0 {
        return format!("{:.0}ms", seconds * 1000.0);
    }
    format!("{whole}s")
}
