use std::collections::BTreeMap;
use std::rc::Rc;

use gpui_kit::{
    base::input::{InputEvent, InputState},
    prelude::FluentBuilder as _,
    *,
};
use hermes_core::{ClarifyItem, RowId};

use crate::cards::{
    PillAction, PillSpec, PillTone, SettledTone, batch_handler, card_input_box, card_row_wrap,
    card_shell, ensure_focus_handles, handle_tab_key, pill_button, settled_card,
};
use crate::form::{field_editor_style, text_field};
use crate::tokens::px;
use crate::tokens::{self, Appearance};

const BATCH_INPUT_PLACEHOLDER: &str = "Your own answer";
const FORM_INPUT_PLACEHOLDER: &str = "Type your answer";

pub(crate) fn is_form_batch(questions: &[ClarifyItem]) -> bool {
    !questions.is_empty() && questions.iter().all(|q| q.choices.is_empty())
}

#[derive(IntoElement)]
pub(crate) struct BatchCard {
    pub row_id: RowId,
    pub prompt_id: String,
    pub questions: Vec<ClarifyItem>,
    pub answers: BTreeMap<String, Option<String>>,
    pub settled: bool,
    pub max_w: f32,
    pub appearance: Appearance,
    pub transcript_id: EntityId,
}

struct BatchState {
    step: usize,
    selections: BTreeMap<String, Vec<String>>,
    inputs: Vec<Entity<InputState>>,
    choice_handles: Vec<FocusHandle>,
    back_handle: FocusHandle,
    skip_handle: FocusHandle,
    next_handle: FocusHandle,
    appearance: Appearance,
    _subs: Vec<Subscription>,
}

impl BatchState {
    fn new(
        questions: &[ClarifyItem],
        initial: &BTreeMap<String, Option<String>>,
        appearance: Appearance,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut selections = BTreeMap::new();
        let mut inputs = Vec::with_capacity(questions.len());
        let mut subs = Vec::with_capacity(questions.len());
        for q in questions {
            let input = text_field("Answer", BATCH_INPUT_PLACEHOLDER, appearance, window, cx);
            if let Some(Some(prefilled)) = initial.get(&q.qid) {
                if q.choices.iter().any(|c| c == prefilled) {
                    selections.insert(q.qid.clone(), vec![prefilled.clone()]);
                } else {
                    input.update(cx, |state, cx| {
                        state.set_value(prefilled.clone(), window, cx);
                    });
                }
            }
            subs.push(cx.subscribe(&input, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }));
            inputs.push(input);
        }
        Self {
            step: 0,
            selections,
            inputs,
            choice_handles: Vec::new(),
            back_handle: cx.focus_handle(),
            skip_handle: cx.focus_handle(),
            next_handle: cx.focus_handle(),
            appearance,
            _subs: subs,
        }
    }

    fn sync_appearance(&mut self, appearance: Appearance, cx: &mut Context<Self>) {
        if self.appearance == appearance {
            return;
        }
        self.appearance = appearance;
        let style = field_editor_style(appearance);
        for input in &self.inputs {
            input.update(cx, |state, cx| {
                state.set_editor_style(style.clone());
                cx.notify();
            });
        }
    }

    fn pick_choice(&mut self, qid: &str, choice: &str, multi_select: bool) {
        let entry = self.selections.entry(qid.to_owned()).or_default();
        if multi_select {
            if let Some(pos) = entry.iter().position(|item| item == choice) {
                entry.remove(pos);
            } else {
                entry.push(choice.to_owned());
            }
            return;
        }
        entry.clear();
        entry.push(choice.to_owned());
    }

    fn answer_for(&self, index: usize, q: &ClarifyItem, cx: &App) -> Option<String> {
        let typed = self
            .inputs
            .get(index)
            .map(|input| input.read(cx).value().trim().to_owned())
            .unwrap_or_default();
        if !q.multi_select && !typed.is_empty() {
            return Some(typed);
        }
        let mut parts = self.selections.get(&q.qid).cloned().unwrap_or_default();
        if !typed.is_empty() && !parts.iter().any(|p| p == &typed) {
            parts.push(typed);
        }
        (!parts.is_empty()).then(|| parts.join(", "))
    }

    fn collect_answers(
        &self,
        questions: &[ClarifyItem],
        cx: &App,
    ) -> BTreeMap<String, Option<String>> {
        questions
            .iter()
            .enumerate()
            .map(|(idx, q)| (q.qid.clone(), self.answer_for(idx, q, cx)))
            .collect()
    }
}

impl RenderOnce for BatchCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = tokens::palette(self.appearance);
        let appearance = self.appearance;
        let questions = self.questions.clone();
        let initial = self.answers.clone();
        let state = window.use_keyed_state(
            SharedString::from(format!("card-batch-{:?}", self.row_id)),
            cx,
            |window, cx| BatchState::new(&questions, &initial, appearance, window, cx),
        );
        state.update(cx, |s, cx| s.sync_appearance(appearance, cx));

        if self.settled {
            return render_settled_batch(
                &self.questions,
                &self.answers,
                false,
                self.max_w,
                palette,
            );
        }
        if self.questions.is_empty() {
            return div().into_any_element();
        }

        let total = self.questions.len();
        let step = state.read(cx).step.min(total - 1);
        let current = self.questions[step].clone();
        state.update(cx, |s, cx| {
            ensure_focus_handles(&mut s.choice_handles, current.choices.len(), cx);
        });

        let (choice_handles, back_handle, skip_handle, next_handle, selected_list, step_input) = {
            let s = state.read(cx);
            (
                s.choice_handles.clone(),
                s.back_handle.clone(),
                s.skip_handle.clone(),
                s.next_handle.clone(),
                s.selections.get(&current.qid).cloned().unwrap_or_default(),
                s.inputs[step].clone(),
            )
        };
        let is_last = step + 1 >= total;
        let progress_label = format!("{} of {total}", step + 1);
        let progress_aria = format!("Question {} of {total}", step + 1);

        let choice_buttons = render_batch_choices(
            BatchChoiceCtx {
                row_id: self.row_id,
                step,
                current: &current,
                selected_list: &selected_list,
                handles: &choice_handles,
                state: &state,
                appearance: self.appearance,
            },
            window,
            cx,
        );
        let skip_action = make_skip_action(&self.prompt_id, self.transcript_id);
        let forward_action = make_batch_forward(
            &state,
            &self.questions,
            &self.prompt_id,
            self.transcript_id,
            is_last,
            total,
        );
        let footer = render_batch_footer(
            BatchFooter {
                row_id: self.row_id,
                step,
                is_last,
                base_tab: (current.choices.len() + 1) as isize,
                back_handle,
                skip_handle,
                next_handle,
                state: state.clone(),
                skip_action: skip_action.clone(),
                forward_action: forward_action.clone(),
                appearance: self.appearance,
            },
            window,
            cx,
        );
        let dots = (0..total).map(|idx| {
            let dot_color = if idx == step {
                rgb(palette.text_primary)
            } else {
                rgba(palette.border_primary)
            };
            div()
                .w(px(tokens::STATUS_DOT_SIZE))
                .h(px(tokens::STATUS_DOT_SIZE))
                .rounded_full()
                .bg(dot_color)
        });
        let input_focused = step_input.read(cx).focus_handle(cx).is_focused(window);

        card_row_wrap(
            card_shell(
                "transcript-ask",
                current.question.clone(),
                self.max_w,
                palette,
            )
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                handle_step_key(
                    event,
                    input_focused,
                    &skip_action,
                    &forward_action,
                    window,
                    cx,
                );
            })
            .child(
                div()
                    .id("card-batch")
                    .test_support()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(tokens::CARD_GAP))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .id("card-batch-progress")
                                    .test_support()
                                    .role(Role::Status)
                                    .aria_label(progress_aria)
                                    .text_size(px(tokens::FONT_SIZE_XS))
                                    .line_height(px(tokens::LINE_HEIGHT_XS))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgba(palette.text_tertiary))
                                    .child(progress_label),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(tokens::FOLD_CALL_GAP))
                                    .children(dots),
                            ),
                    )
                    .child(
                        div()
                            .id("card-batch-question")
                            .test_support()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(palette.text_primary))
                            .child(current.question),
                    )
                    .when(!choice_buttons.is_empty(), |d| {
                        d.child(
                            div()
                                .flex()
                                .flex_row()
                                .flex_wrap()
                                .gap(px(tokens::CARD_BUTTON_GAP))
                                .children(choice_buttons),
                        )
                    })
                    .child(card_input_box(
                        "card-batch-input",
                        &step_input,
                        self.appearance,
                        window,
                        cx,
                    ))
                    .child(footer),
            ),
        )
        .into_any_element()
    }
}

struct BatchFooter {
    row_id: RowId,
    step: usize,
    is_last: bool,
    base_tab: isize,
    back_handle: FocusHandle,
    skip_handle: FocusHandle,
    next_handle: FocusHandle,
    state: Entity<BatchState>,
    skip_action: PillAction,
    forward_action: PillAction,
    appearance: Appearance,
}

fn make_skip_action(prompt_id: &str, transcript_id: EntityId) -> PillAction {
    let prompt_id = prompt_id.to_owned();
    Rc::new(move |window, cx| {
        if let Some(handler) = batch_handler(transcript_id, cx) {
            handler(&prompt_id, BTreeMap::new(), window, cx);
        }
    })
}

fn make_batch_forward(
    state: &Entity<BatchState>,
    questions: &[ClarifyItem],
    prompt_id: &str,
    transcript_id: EntityId,
    is_last: bool,
    total: usize,
) -> PillAction {
    let state = state.clone();
    let questions = questions.to_vec();
    let prompt_id = prompt_id.to_owned();
    Rc::new(move |window, cx| {
        if is_last {
            let collected = state.read(cx).collect_answers(&questions, cx);
            if let Some(handler) = batch_handler(transcript_id, cx) {
                handler(&prompt_id, collected, window, cx);
            }
            return;
        }
        state.update(cx, |s, cx| {
            s.step = (s.step + 1).min(total - 1);
            cx.notify();
        });
    })
}

fn handle_step_key(
    event: &KeyDownEvent,
    input_focused: bool,
    on_skip: &PillAction,
    on_forward: &PillAction,
    window: &mut Window,
    cx: &mut App,
) {
    if handle_tab_key(event, window, cx) {
        return;
    }
    if event.keystroke.key == "escape" {
        cx.stop_propagation();
        on_skip(window, cx);
    } else if event.keystroke.key == "enter" && input_focused {
        cx.stop_propagation();
        on_forward(window, cx);
    }
}

struct BatchChoiceCtx<'a> {
    row_id: RowId,
    step: usize,
    current: &'a ClarifyItem,
    selected_list: &'a [String],
    handles: &'a [FocusHandle],
    state: &'a Entity<BatchState>,
    appearance: Appearance,
}

fn render_batch_choices(
    ctx: BatchChoiceCtx<'_>,
    window: &mut Window,
    cx: &mut App,
) -> Vec<AnyElement> {
    let BatchChoiceCtx {
        row_id,
        step,
        current,
        selected_list,
        handles,
        state,
        appearance,
    } = ctx;
    let palette = tokens::palette(appearance);
    current
        .choices
        .iter()
        .enumerate()
        .map(|(idx, choice)| {
            let selected = selected_list.iter().any(|item| item == choice);
            let tone = if selected {
                PillTone::Selected
            } else {
                PillTone::Secondary
            };
            let state = state.clone();
            let qid = current.qid.clone();
            let value = choice.clone();
            let multi = current.multi_select;
            let action: PillAction = Rc::new(move |_, cx| {
                state.update(cx, |s, cx| {
                    s.pick_choice(&qid, &value, multi);
                    cx.notify();
                });
            });
            pill_button(
                PillSpec {
                    id: ("card-batch-choice", idx).into(),
                    key: SharedString::from(format!("batch-{row_id:?}-s{step}-c{idx}")),
                    label: choice.clone(),
                    tone,
                    enabled: true,
                    selected,
                    focus_handle: handles[idx].clone(),
                    tab_index: idx as isize,
                    appearance,
                    palette,
                },
                Some(action),
                window,
                cx,
            )
        })
        .collect()
}

fn render_batch_footer(props: BatchFooter, window: &mut Window, cx: &mut App) -> Div {
    let palette = tokens::palette(props.appearance);
    let back_state = props.state;
    let back_action: PillAction = Rc::new(move |_, cx| {
        back_state.update(cx, |s, cx| {
            s.step = s.step.saturating_sub(1);
            cx.notify();
        });
    });
    let back_btn = pill_button(
        PillSpec {
            id: "card-batch-back".into(),
            key: SharedString::from(format!("batch-back-{:?}", props.row_id)),
            label: "Back".to_owned(),
            tone: PillTone::Secondary,
            enabled: props.step > 0,
            selected: false,
            focus_handle: props.back_handle,
            tab_index: props.base_tab,
            appearance: props.appearance,
            palette,
        },
        Some(back_action),
        window,
        cx,
    );
    let skip_btn = pill_button(
        PillSpec {
            id: "card-batch-skip".into(),
            key: SharedString::from(format!("batch-skip-{:?}", props.row_id)),
            label: "Skip".to_owned(),
            tone: PillTone::Secondary,
            enabled: true,
            selected: false,
            focus_handle: props.skip_handle,
            tab_index: props.base_tab + 1,
            appearance: props.appearance,
            palette,
        },
        Some(props.skip_action),
        window,
        cx,
    );
    let (fwd_id, fwd_label) = if props.is_last {
        ("card-batch-submit", "Submit")
    } else {
        ("card-batch-next", "Next")
    };
    let forward_btn = pill_button(
        PillSpec {
            id: fwd_id.into(),
            key: SharedString::from(format!("batch-fwd-{:?}-{}", props.row_id, props.is_last)),
            label: fwd_label.to_owned(),
            tone: PillTone::Primary,
            enabled: true,
            selected: false,
            focus_handle: props.next_handle,
            tab_index: props.base_tab + 2,
            appearance: props.appearance,
            palette,
        },
        Some(props.forward_action),
        window,
        cx,
    );
    div()
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .child(back_btn)
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(tokens::CARD_BUTTON_GAP))
                .child(skip_btn)
                .child(forward_btn),
        )
}

#[derive(IntoElement)]
pub(crate) struct FormCard {
    pub row_id: RowId,
    pub prompt_id: String,
    pub questions: Vec<ClarifyItem>,
    pub answers: BTreeMap<String, Option<String>>,
    pub settled: bool,
    pub max_w: f32,
    pub appearance: Appearance,
    pub transcript_id: EntityId,
}

struct FormState {
    inputs: Vec<Entity<InputState>>,
    skip_handle: FocusHandle,
    submit_handle: FocusHandle,
    appearance: Appearance,
    _subs: Vec<Subscription>,
}

impl FormState {
    fn new(
        questions: &[ClarifyItem],
        initial: &BTreeMap<String, Option<String>>,
        appearance: Appearance,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut inputs = Vec::with_capacity(questions.len());
        let mut subs = Vec::with_capacity(questions.len());
        for q in questions {
            let input = text_field("Field", FORM_INPUT_PLACEHOLDER, appearance, window, cx);
            if let Some(Some(prefilled)) = initial.get(&q.qid) {
                input.update(cx, |state, cx| {
                    state.set_value(prefilled.clone(), window, cx);
                });
            }
            subs.push(cx.subscribe(&input, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }));
            inputs.push(input);
        }
        Self {
            inputs,
            skip_handle: cx.focus_handle(),
            submit_handle: cx.focus_handle(),
            appearance,
            _subs: subs,
        }
    }

    fn sync_appearance(&mut self, appearance: Appearance, cx: &mut Context<Self>) {
        if self.appearance == appearance {
            return;
        }
        self.appearance = appearance;
        let style = field_editor_style(appearance);
        for input in &self.inputs {
            input.update(cx, |state, cx| {
                state.set_editor_style(style.clone());
                cx.notify();
            });
        }
    }

    fn has_any_value(&self, cx: &App) -> bool {
        self.inputs
            .iter()
            .any(|input| !input.read(cx).value().trim().is_empty())
    }

    fn collect(&self, questions: &[ClarifyItem], cx: &App) -> BTreeMap<String, Option<String>> {
        questions
            .iter()
            .enumerate()
            .map(|(idx, q)| {
                let val = self
                    .inputs
                    .get(idx)
                    .map(|input| input.read(cx).value().trim().to_owned())
                    .filter(|text| !text.is_empty());
                (q.qid.clone(), val)
            })
            .collect()
    }
}

impl RenderOnce for FormCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = tokens::palette(self.appearance);
        let appearance = self.appearance;
        let questions = self.questions.clone();
        let initial = self.answers.clone();
        let state = window.use_keyed_state(
            SharedString::from(format!("card-form-{:?}", self.row_id)),
            cx,
            |window, cx| FormState::new(&questions, &initial, appearance, window, cx),
        );
        state.update(cx, |s, cx| s.sync_appearance(appearance, cx));

        if self.settled {
            return render_settled_batch(&self.questions, &self.answers, true, self.max_w, palette);
        }

        let (inputs, skip_handle, submit_handle, can_submit) = {
            let s = state.read(cx);
            (
                s.inputs.clone(),
                s.skip_handle.clone(),
                s.submit_handle.clone(),
                s.has_any_value(cx),
            )
        };
        let focused_field = inputs
            .iter()
            .position(|input| input.read(cx).focus_handle(cx).is_focused(window));
        let fields: Vec<_> = self
            .questions
            .iter()
            .enumerate()
            .map(|(idx, q)| {
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(tokens::CONNECT_FIELD_GAP))
                    .child(
                        div()
                            .id(("card-form-label", idx))
                            .test_support()
                            .text_size(px(tokens::FONT_SIZE_XS))
                            .line_height(px(tokens::LINE_HEIGHT_XS))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgba(palette.text_secondary))
                            .child(q.question.clone()),
                    )
                    .child(card_input_box(
                        ("card-form-input", idx),
                        &inputs[idx],
                        self.appearance,
                        window,
                        cx,
                    ))
            })
            .collect();

        let skip_action = make_skip_action(&self.prompt_id, self.transcript_id);
        let submit_action: PillAction = {
            let state = state.clone();
            let questions = self.questions.clone();
            let prompt_id = self.prompt_id.clone();
            let transcript_id = self.transcript_id;
            Rc::new(move |window, cx| {
                if !state.read(cx).has_any_value(cx) {
                    return;
                }
                let collected = state.read(cx).collect(&questions, cx);
                if let Some(handler) = batch_handler(transcript_id, cx) {
                    handler(&prompt_id, collected, window, cx);
                }
            })
        };
        let base_tab = self.questions.len() as isize;
        let skip_btn = pill_button(
            PillSpec {
                id: "card-form-skip".into(),
                key: SharedString::from(format!("form-skip-{:?}", self.row_id)),
                label: "Skip".to_owned(),
                tone: PillTone::Secondary,
                enabled: true,
                selected: false,
                focus_handle: skip_handle,
                tab_index: base_tab,
                appearance: self.appearance,
                palette,
            },
            Some(skip_action.clone()),
            window,
            cx,
        );
        let submit_btn = pill_button(
            PillSpec {
                id: "card-form-submit".into(),
                key: SharedString::from(format!("form-sub-{:?}", self.row_id)),
                label: "Submit".to_owned(),
                tone: PillTone::Primary,
                enabled: can_submit,
                selected: false,
                focus_handle: submit_handle,
                tab_index: base_tab + 1,
                appearance: self.appearance,
                palette,
            },
            Some(submit_action.clone()),
            window,
            cx,
        );

        let title = self
            .questions
            .first()
            .map(|q| q.question.clone())
            .unwrap_or_else(|| "Form".to_owned());

        card_row_wrap(
            card_shell("transcript-ask", title, self.max_w, palette)
                .on_key_down(move |event: &KeyDownEvent, window, cx| {
                    handle_form_key(
                        event,
                        focused_field,
                        &inputs,
                        &skip_action,
                        &submit_action,
                        window,
                        cx,
                    );
                })
                .child(
                    div()
                        .id("card-form")
                        .test_support()
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap(px(tokens::CARD_GAP))
                        .children(fields)
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_end()
                                .gap(px(tokens::CARD_BUTTON_GAP))
                                .child(skip_btn)
                                .child(submit_btn),
                        ),
                ),
        )
        .into_any_element()
    }
}

fn handle_form_key(
    event: &KeyDownEvent,
    focused_field: Option<usize>,
    inputs: &[Entity<InputState>],
    on_skip: &PillAction,
    on_submit: &PillAction,
    window: &mut Window,
    cx: &mut App,
) {
    if handle_tab_key(event, window, cx) {
        return;
    }
    if event.keystroke.key == "escape" {
        cx.stop_propagation();
        on_skip(window, cx);
        return;
    }
    if event.keystroke.key != "enter" {
        return;
    }
    let Some(idx) = focused_field else {
        return;
    };
    cx.stop_propagation();
    if let Some(next_input) = inputs.get(idx + 1) {
        let next = next_input.read(cx).focus_handle(cx);
        window.focus(&next, cx);
    } else {
        on_submit(window, cx);
    }
}

fn render_settled_batch(
    questions: &[ClarifyItem],
    answers: &BTreeMap<String, Option<String>>,
    is_form: bool,
    max_w: f32,
    palette: tokens::Palette,
) -> AnyElement {
    let values: Vec<&str> = questions
        .iter()
        .filter_map(|q| answers.get(&q.qid).and_then(|v| v.as_deref()))
        .filter(|v| !v.trim().is_empty())
        .collect();
    let (status, tone, ctx) = if values.is_empty() {
        ("Skipped".to_owned(), SettledTone::Muted, None)
    } else if is_form {
        (
            "Submitted form".to_owned(),
            SettledTone::Success,
            Some(values.join(", ")),
        )
    } else {
        (
            "Submitted".to_owned(),
            SettledTone::Success,
            Some(values.join(", ")),
        )
    };
    let aria = questions
        .first()
        .map(|q| q.question.clone())
        .unwrap_or_else(|| status.clone());
    settled_card(aria, status, ctx, tone, max_w, palette).into_any_element()
}

#[cfg(test)]
mod tests {
    use hermes_core::ClarifyItem;

    use super::is_form_batch;

    #[test]
    fn detects_all_free_text_batch_as_form() {
        let form = vec![
            ClarifyItem {
                qid: "q0".to_owned(),
                question: "Name".to_owned(),
                choices: Vec::new(),
                multi_select: false,
            },
            ClarifyItem {
                qid: "q1".to_owned(),
                question: "Email".to_owned(),
                choices: Vec::new(),
                multi_select: false,
            },
        ];
        assert!(is_form_batch(&form));

        let mixed = vec![
            form[0].clone(),
            ClarifyItem {
                qid: "q2".to_owned(),
                question: "Region".to_owned(),
                choices: vec!["US".to_owned(), "EU".to_owned()],
                multi_select: false,
            },
        ];
        assert!(!is_form_batch(&mixed));
        assert!(!is_form_batch(&[]));
    }
}
