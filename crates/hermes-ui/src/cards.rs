mod ask;
mod batch;
mod draft;
mod masked;
mod status;

use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use gpui_kit::{
    base::{
        RoleOverride,
        input::{InputBase, InputState},
        motion::{Easing, Transition, transition},
    },
    prelude::FluentBuilder as _,
    *,
};
use hermes_core::{ChecklistItem, Question, RowId, SubagentStatus};

use crate::icon::{Icon, icon};
use crate::tokens::px;
use crate::tokens::{self, Appearance, Palette};
use crate::transcript::AnswerHandler;

pub type AnswerBatchHandler =
    Rc<dyn Fn(&str, BTreeMap<String, Option<String>>, &mut Window, &mut App)>;

#[derive(Default)]
struct CardCallbacks {
    batch: HashMap<EntityId, AnswerBatchHandler>,
}

impl Global for CardCallbacks {}

pub(crate) fn set_batch_handler(
    transcript_id: EntityId,
    handler: AnswerBatchHandler,
    cx: &mut App,
) {
    cx.default_global::<CardCallbacks>()
        .batch
        .insert(transcript_id, handler);
}

pub(crate) fn batch_handler(transcript_id: EntityId, cx: &App) -> Option<AnswerBatchHandler> {
    cx.try_global::<CardCallbacks>()
        .and_then(|callbacks| callbacks.batch.get(&transcript_id).cloned())
}

pub(crate) struct AskRowProps<'a> {
    pub row_id: RowId,
    pub prompt_id: &'a str,
    pub question: &'a Question,
    pub settled: bool,
    pub answer: Option<&'a str>,
    pub max_w: f32,
    pub appearance: Appearance,
    pub on_answer: Option<AnswerHandler>,
    pub transcript_id: EntityId,
}

pub(crate) fn render_ask_row(props: AskRowProps<'_>) -> AnyElement {
    let AskRowProps {
        row_id,
        prompt_id,
        question,
        settled,
        answer,
        max_w,
        appearance,
        on_answer,
        transcript_id,
    } = props;
    let width = card_max_width(max_w);
    match question {
        Question::Approval {
            command,
            description,
            choices,
        } => ask::ApprovalCard {
            row_id,
            prompt_id: prompt_id.to_owned(),
            command: command.clone(),
            description: description.clone(),
            choices: choices.clone(),
            settled,
            answer: answer.map(str::to_owned),
            max_w: width,
            appearance,
            on_answer,
        }
        .into_any_element(),
        Question::Clarify {
            question,
            choices,
            multi_select,
        } => ask::ClarifyCard {
            row_id,
            prompt_id: prompt_id.to_owned(),
            question: question.clone(),
            choices: choices.clone(),
            multi_select: *multi_select,
            settled,
            answer: answer.map(str::to_owned),
            max_w: width,
            appearance,
            on_answer,
        }
        .into_any_element(),
        Question::ClarifyBatch { questions, answers } => {
            if batch::is_form_batch(questions) {
                batch::FormCard {
                    row_id,
                    prompt_id: prompt_id.to_owned(),
                    questions: questions.clone(),
                    answers: answers.clone(),
                    settled,
                    max_w: width,
                    appearance,
                    transcript_id,
                }
                .into_any_element()
            } else {
                batch::BatchCard {
                    row_id,
                    prompt_id: prompt_id.to_owned(),
                    questions: questions.clone(),
                    answers: answers.clone(),
                    settled,
                    max_w: width,
                    appearance,
                    transcript_id,
                }
                .into_any_element()
            }
        }
        Question::Masked {
            kind,
            label,
            detail,
        } => masked::MaskedCard {
            row_id,
            prompt_id: prompt_id.to_owned(),
            kind: *kind,
            label: label.clone(),
            detail: detail.clone(),
            settled,
            max_w: width,
            appearance,
            on_answer,
        }
        .into_any_element(),
    }
}

pub(crate) fn render_subagent_row(
    row_id: RowId,
    id: &str,
    title: &str,
    status: SubagentStatus,
    max_w: f32,
    appearance: Appearance,
    avatar_t: f32,
) -> AnyElement {
    status::SubagentCard {
        row_id,
        id: id.to_owned(),
        title: title.to_owned(),
        status,
        max_w: card_max_width(max_w),
        appearance,
        avatar_t,
    }
    .into_any_element()
}

pub(crate) fn render_checklist_row(
    revision: u64,
    items: &[ChecklistItem],
    max_w: f32,
    appearance: Appearance,
    avatar_t: f32,
) -> AnyElement {
    status::ChecklistCard {
        revision,
        items: items.to_vec(),
        max_w: card_max_width(max_w),
        appearance,
        avatar_t,
    }
    .into_any_element()
}

pub(crate) fn card_max_width(max_w: f32) -> f32 {
    max_w.min(tokens::CARD_MAX_WIDTH)
}

pub(crate) fn focus_ring_color(appearance: Appearance) -> u32 {
    match appearance {
        Appearance::Light => tokens::FOCUS_RING_LIGHT,
        Appearance::Dark => tokens::FOCUS_RING_DARK,
    }
}

pub(crate) fn card_row_wrap(card: impl IntoElement) -> Div {
    div().w_full().flex().flex_row().justify_start().child(card)
}

pub(crate) fn card_shell(
    id: impl Into<ElementId>,
    aria_label: String,
    max_w: f32,
    palette: Palette,
) -> impl ParentElement + InteractiveElement + Styled + IntoElement {
    div()
        .id(id)
        .test_support()
        .role(Role::Group)
        .aria_label(aria_label)
        .tab_group()
        .w_full()
        .min_w_0()
        .max_w(px(max_w))
        .rounded(px(tokens::RADIUS_BUBBLE))
        .bg(rgb(palette.bg_elevated))
        .border(px(tokens::BORDER_HAIRLINE))
        .border_color(rgba(palette.border_secondary))
        .shadow(tokens::control_shadows(palette))
        .px(px(tokens::CARD_PAD_X))
        .py(px(tokens::CARD_PAD_Y))
        .flex()
        .flex_col()
        .gap(px(tokens::CARD_GAP))
        .text_size(px(tokens::FONT_SIZE_BASE))
        .line_height(px(tokens::LINE_HEIGHT_BASE))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SettledTone {
    Success,
    Danger,
    Muted,
}

pub(crate) fn settled_card(
    aria_label: String,
    status_text: String,
    context: Option<String>,
    tone: SettledTone,
    max_w: f32,
    palette: Palette,
) -> Div {
    let (badge_icon, icon_color, label_color) = match tone {
        SettledTone::Success => (
            Icon::Check,
            rgb(palette.success_primary),
            rgb(palette.text_primary),
        ),
        SettledTone::Danger => (
            Icon::Close,
            rgb(palette.danger_text),
            rgb(palette.danger_text),
        ),
        SettledTone::Muted => (
            Icon::Close,
            rgba(palette.icon_tertiary),
            rgba(palette.text_secondary),
        ),
    };
    let icon_size = match tone {
        SettledTone::Success => tokens::CARD_BADGE_ICON_SIZE,
        SettledTone::Danger | SettledTone::Muted => tokens::CLOSE_ICON_SIZE,
    };

    card_row_wrap(
        div()
            .id("transcript-ask")
            .test_support()
            .role(Role::Group)
            .aria_label(aria_label)
            .min_w_0()
            .max_w(px(max_w))
            .rounded(px(tokens::RADIUS_BUBBLE))
            .bg(rgb(palette.bg_elevated))
            .border(px(tokens::BORDER_HAIRLINE))
            .border_color(rgba(palette.border_secondary))
            .shadow(tokens::control_shadows(palette))
            .px(px(tokens::CARD_SETTLED_PAD_X))
            .py(px(tokens::CARD_SETTLED_PAD_Y))
            .child(
                div()
                    .id("transcript-ask-settled")
                    .test_support()
                    .role(Role::Status)
                    .aria_label(status_text.clone())
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(tokens::CARD_SECTION_GAP))
                    .text_size(px(tokens::FONT_SIZE_SM))
                    .line_height(px(tokens::LINE_HEIGHT_SM))
                    .child(icon(badge_icon, icon_size, icon_size, icon_color))
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(label_color)
                            .whitespace_nowrap()
                            .child(status_text),
                    )
                    .when_some(context.filter(|text| !text.trim().is_empty()), |d, text| {
                        d.child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_color(rgba(palette.text_tertiary))
                                .child(text),
                        )
                    }),
            ),
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PillTone {
    Primary,
    Secondary,
    Danger,
    Selected,
}

#[derive(Default, Clone, Copy)]
struct PillState {
    hovered: bool,
    pressed: bool,
}

pub(crate) struct PillSpec {
    pub id: ElementId,
    pub key: SharedString,
    pub label: String,
    pub tone: PillTone,
    pub enabled: bool,
    pub selected: bool,
    pub focus_handle: FocusHandle,
    pub tab_index: isize,
    pub appearance: Appearance,
    pub palette: Palette,
}

pub(crate) type PillAction = Rc<dyn Fn(&mut Window, &mut App)>;

pub(crate) fn pill_button(
    spec: PillSpec,
    on_activate: Option<PillAction>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (base_fill, hover_fill, ink) = pill_colors(spec.tone, spec.palette);
    let state = window.use_keyed_state(
        SharedString::from(format!("{}-pill-st", spec.key)),
        cx,
        |_, _| PillState::default(),
    );
    let snap = *state.read(cx);
    let target_bg = if spec.enabled && snap.hovered {
        hover_fill
    } else {
        base_fill
    };
    let bg = transition(
        SharedString::from(format!(
            "{}-pill-bg-{:x}-{}",
            spec.key, spec.palette.bg_pane, spec.tone as u8
        )),
        target_bg,
        Transition::new(tokens::DURATION_BUTTON_COLOR).easing(Easing::EaseOut),
        window,
        cx,
    );
    let focused = spec.focus_handle.is_focused(window);
    let ring = rgb(focus_ring_color(spec.appearance));
    let focus_handle = spec
        .focus_handle
        .tab_stop(spec.enabled)
        .tab_index(spec.tab_index);
    let scale = if spec.enabled && snap.pressed && !cx.reduce_motion() {
        tokens::BUTTON_PRESS_SCALE
    } else {
        1.0
    };
    let hover_state = state.clone();
    let down_state = state.clone();
    let up_state = state.clone();
    let out_state = state;

    div()
        .id(spec.id)
        .test_support()
        .role(Role::Button)
        .aria_label(spec.label.clone())
        .when(spec.selected, |d| d.aria_selected(true))
        .track_focus(&focus_handle)
        .h(px(tokens::CARD_BUTTON_HEIGHT))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .when(focused, |d| {
            d.border(px(tokens::FOCUS_RING_WIDTH)).border_color(ring)
        })
        .when(!spec.enabled, |d| d.opacity(tokens::DISABLED_OPACITY))
        .when(spec.enabled, |d| {
            d.cursor_pointer()
                .on_hover(move |&hovered, _, cx| {
                    hover_state.update(cx, |s, cx| {
                        s.hovered = hovered;
                        if !hovered {
                            s.pressed = false;
                        }
                        cx.notify();
                    });
                })
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    down_state.update(cx, |s, cx| {
                        s.pressed = true;
                        cx.notify();
                    });
                })
                .on_mouse_up(MouseButton::Left, move |_, _, cx| {
                    up_state.update(cx, |s, cx| {
                        s.pressed = false;
                        cx.notify();
                    });
                })
                .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
                    out_state.update(cx, |s, cx| {
                        s.pressed = false;
                        cx.notify();
                    });
                })
        })
        .when_some(on_activate.filter(|_| spec.enabled), |d, action| {
            d.on_click(move |_, window, cx| action(window, cx))
        })
        .child(
            div()
                .h(px(tokens::CARD_BUTTON_HEIGHT * scale))
                .px(px(tokens::CARD_BUTTON_PAD_X))
                .rounded_full()
                .bg(bg)
                .flex()
                .flex_row()
                .items_center()
                .gap(px(tokens::CARD_CHOICE_ICON_GAP))
                .text_size(px(tokens::FONT_SIZE_BASE))
                .line_height(px(tokens::LINE_HEIGHT_BASE))
                .font_weight(FontWeight::MEDIUM)
                .text_color(ink)
                .when(spec.selected, |d| {
                    d.child(icon(
                        Icon::Check,
                        tokens::CARD_BADGE_ICON_SIZE,
                        tokens::CARD_BADGE_ICON_SIZE,
                        ink,
                    ))
                })
                .child(spec.label),
        )
        .into_any_element()
}

fn pill_colors(tone: PillTone, palette: Palette) -> (Hsla, Hsla, Rgba) {
    match tone {
        PillTone::Primary | PillTone::Selected => (
            Hsla::from(rgb(palette.bg_primary)),
            Hsla::from(rgb(palette.bg_primary_hover)),
            rgb(palette.text_inverted),
        ),
        PillTone::Secondary => (
            Hsla::from(rgba(palette.bg_secondary)),
            Hsla::from(rgba(palette.bg_secondary_hover)),
            rgb(palette.text_primary),
        ),
        PillTone::Danger => (
            Hsla::from(rgba(palette.danger_secondary)),
            Hsla::from(rgba(palette.bg_secondary_hover)),
            rgb(palette.danger_text),
        ),
    }
}

pub(crate) fn card_input_box(
    id: impl Into<ElementId>,
    state: &Entity<InputState>,
    appearance: Appearance,
    window: &Window,
    cx: &App,
) -> Div {
    let palette = tokens::palette(appearance);
    let focused = state.read(cx).focus_handle(cx).is_focused(window);
    let input_entity = state.clone();

    div().w_full().child(
        InputBase::new(id)
            .semantic_owner(state.entity_id())
            .role(RoleOverride::Presentational)
            .focused(focused)
            .flex()
            .items_center()
            .w_full()
            .h(px(tokens::CARD_INPUT_HEIGHT))
            .px(px(tokens::CONNECT_FIELD_PAD_X))
            .rounded(px(tokens::RADIUS_MD))
            .bg(rgba(palette.bg_secondary))
            .border(px(if focused {
                tokens::BORDER_CONTROL
            } else {
                tokens::BORDER_HAIRLINE
            }))
            .border_color(if focused {
                rgb(focus_ring_color(appearance))
            } else {
                rgba(palette.border_secondary)
            })
            .text_size(px(tokens::FONT_SIZE_BASE))
            .line_height(px(tokens::LINE_HEIGHT_BASE))
            .text_color(rgb(palette.text_primary))
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                let handle = input_entity.read(cx).focus_handle(cx);
                window.focus(&handle, cx);
            })
            .child(state.clone()),
    )
}

pub(crate) fn handle_tab_key(event: &KeyDownEvent, window: &mut Window, cx: &mut App) -> bool {
    if event.keystroke.key != "tab" {
        return false;
    }
    if event.keystroke.modifiers.shift {
        window.focus_prev(cx);
    } else {
        window.focus_next(cx);
    }
    cx.stop_propagation();
    true
}

pub(crate) fn ensure_focus_handles(handles: &mut Vec<FocusHandle>, count: usize, cx: &mut App) {
    while handles.len() < count {
        handles.push(cx.focus_handle());
    }
}
