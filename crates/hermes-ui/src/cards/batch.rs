use std::collections::BTreeMap;
use std::rc::Rc;

use gpui_kit::{
    base::input::{InputEvent, InputState},
    prelude::FluentBuilder as _,
    *,
};
use hermes_core::{BatchOutcome, ClarifyItem, RowId};

use super::BatchAnswer;
use super::draft::{self, Action, Draft};
use crate::cards::{
    AnswerBatchHandler, PillAction, PillSpec, PillTone, SettledTone, card_input_box, card_row_wrap,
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
    pub outcome: Option<BatchOutcome>,
    pub max_w: f32,
    pub appearance: Appearance,
    pub on_batch: Option<AnswerBatchHandler>,
}

struct BatchState {
    draft: Draft,
    locks: BTreeMap<String, Option<String>>,
    pending: BTreeMap<String, Option<String>>,
    inputs: Vec<Entity<InputState>>,
    choice_handles: Vec<FocusHandle>,
    back_handle: FocusHandle,
    skip_handle: FocusHandle,
    skip_all_handle: FocusHandle,
    next_handle: FocusHandle,
    appearance: Appearance,
    _subs: Vec<Subscription>,
}

fn prefill(q: &ClarifyItem, value: &str) -> (Vec<String>, Vec<String>) {
    let parts = if q.multi_select {
        hermes_core::decode_multi_answer(value)
    } else {
        vec![value.to_owned()]
    };
    parts
        .into_iter()
        .partition(|value| q.choices.contains(value))
}

impl BatchState {
    fn new(
        questions: &[ClarifyItem],
        appearance: Appearance,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut draft = Draft::default();
        let mut inputs = Vec::with_capacity(questions.len());
        let mut subs = Vec::with_capacity(questions.len());
        let (label, placeholder) = if is_form_batch(questions) {
            ("Field", FORM_INPUT_PLACEHOLDER)
        } else {
            ("Answer", BATCH_INPUT_PLACEHOLDER)
        };
        for (index, q) in questions.iter().enumerate() {
            let input = text_field(label, placeholder, appearance, window, cx);
            draft.choices.push(Vec::new());
            let multi = q.multi_select;
            subs.push(
                cx.subscribe(&input, move |s, input, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        if !multi && !input.read(cx).value().trim().is_empty() {
                            s.draft.choices[index].clear();
                        }
                        cx.notify();
                    }
                }),
            );
            inputs.push(input);
        }
        Self {
            draft,
            locks: BTreeMap::new(),
            pending: BTreeMap::new(),
            inputs,
            choice_handles: Vec::new(),
            back_handle: cx.focus_handle(),
            skip_handle: cx.focus_handle(),
            skip_all_handle: cx.focus_handle(),
            next_handle: cx.focus_handle(),
            appearance,
            _subs: subs,
        }
    }

    fn sync_locks(
        &mut self,
        questions: &[ClarifyItem],
        answers: &BTreeMap<String, Option<String>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for (index, q) in questions.iter().enumerate() {
            let Some(answer) = answers.get(&q.qid) else {
                continue;
            };
            if self.locks.get(&q.qid) == Some(answer) {
                continue;
            }
            self.locks.insert(q.qid.clone(), answer.clone());
            if self.pending.remove(&q.qid).as_ref() == Some(answer) {
                continue;
            }
            let (selected, other) = answer
                .as_deref()
                .map(|value| prefill(q, value))
                .unwrap_or_default();
            self.draft.choices[index] = selected;
            self.inputs[index].update(cx, |state, cx| {
                state.set_value(other.join(", "), window, cx)
            });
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

    fn answer_for(&self, index: usize, q: &ClarifyItem, cx: &App) -> Option<String> {
        let typed = self.inputs[index].read(cx).value();
        let parts = draft::parts(&self.draft.choices[index], &typed, q.multi_select);
        if q.multi_select && !parts.is_empty() {
            Some(hermes_core::encode_multi_answer(&parts))
        } else {
            parts.into_iter().next()
        }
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
        if self.settled {
            return render_settled_batch(
                &self.questions,
                &self.answers,
                self.outcome,
                self.max_w,
                palette,
            );
        }
        if self.questions.is_empty() {
            return div().into_any_element();
        }

        let total = self.questions.len();
        let state = window.use_keyed_state(
            SharedString::from(format!("card-batch-{:?}-{}", self.row_id, self.prompt_id)),
            cx,
            |window, cx| BatchState::new(&self.questions, appearance, window, cx),
        );
        state.update(cx, |s, cx| {
            s.sync_appearance(appearance, cx);
            s.sync_locks(&self.questions, &self.answers, window, cx);
        });
        if is_form_batch(&self.questions) {
            return self.render_form(state, window, cx);
        }
        let step = state.read(cx).draft.step;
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
                s.draft.choices[step].clone(),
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
        let actions = Rc::new(BatchActions {
            state: state.clone(),
            questions: self.questions,
            prompt_id: self.prompt_id,
            on_batch: self.on_batch,
            step,
        });
        let footer = render_batch_footer(
            BatchFooter {
                row_id: self.row_id,
                step,
                is_last,
                base_tab: (current.choices.len() + 1) as isize,
                back_handle,
                skip_handle,
                next_handle,
                back_action: actions.button(Action::Back),
                skip_all_handle: state.read(cx).skip_all_handle.clone(),
                skip_all_action: actions.button(Action::SkipAll),
                total,
                skip_action: actions.button(Action::Skip),
                forward_action: actions.button(Action::Next),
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
            .capture_key_down(move |event: &KeyDownEvent, window, cx| {
                if handle_tab_key(event, window, cx) {
                    return;
                }
                if let Some(action) = Action::from_key(&event.keystroke.key, input_focused) {
                    cx.stop_propagation();
                    if !event.is_held {
                        actions.activate(action, window, cx);
                    }
                }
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
    back_action: PillAction,
    skip_all_handle: FocusHandle,
    skip_all_action: PillAction,
    total: usize,
    skip_action: PillAction,
    forward_action: PillAction,
    appearance: Appearance,
}

struct BatchActions {
    state: Entity<BatchState>,
    questions: Vec<ClarifyItem>,
    prompt_id: String,
    on_batch: Option<AnswerBatchHandler>,
    step: usize,
}

impl BatchActions {
    fn button(self: &Rc<Self>, action: Action) -> PillAction {
        let actions = self.clone();
        Rc::new(move |window, cx| actions.activate(action, window, cx))
    }

    fn activate(&self, action: Action, window: &mut Window, cx: &mut App) {
        let answers = self.state.update(cx, |s, cx| {
            if !s.draft.navigate(self.step, action) {
                return None;
            }
            if action == Action::Skip {
                s.inputs[self.step].update(cx, |input, cx| input.set_value("", window, cx));
            }
            cx.notify();
            if !s.draft.submitted {
                window.focus(&s.inputs[s.draft.step].read(cx).focus_handle(cx), cx);
                if action == Action::Back {
                    return None;
                }
                let q = &self.questions[self.step];
                return Some(BatchAnswer::Lock(
                    q.qid.clone(),
                    s.answer_for(self.step, q, cx),
                ));
            }
            Some(BatchAnswer::Submit(if action == Action::SkipAll {
                BTreeMap::new()
            } else {
                s.collect_answers(&self.questions, cx)
            }))
        });
        let Some(answers) = answers else { return };
        let lock = match &answers {
            BatchAnswer::Lock(id, answer) => Some((id.clone(), answer.clone())),
            BatchAnswer::Submit(_) => None,
        };
        if !self
            .on_batch
            .as_ref()
            .is_some_and(|send| send(&self.prompt_id, answers, window, cx))
        {
            self.state.update(cx, |s, cx| {
                s.draft.submitted = false;
                s.draft.step = self.step;
                window.focus(&s.inputs[self.step].read(cx).focus_handle(cx), cx);
                cx.notify();
            });
        } else if let Some((id, answer)) = lock {
            self.state.update(cx, |s, _| {
                s.pending.insert(id, answer);
            });
        }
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
            let value = choice.clone();
            let multi = current.multi_select;
            let action: PillAction = Rc::new(move |window, cx| {
                state.update(cx, |s, cx| {
                    if !s.draft.active(step) {
                        return;
                    }
                    if !multi {
                        s.inputs[step].update(cx, |input, cx| input.set_value("", window, cx));
                    }
                    draft::pick(&mut s.draft.choices[step], &value, multi);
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
        Some(props.back_action),
        window,
        cx,
    );
    let skip_all = (props.total > 1).then(|| {
        pill_button(
            PillSpec {
                id: "card-batch-skip-all".into(),
                key: SharedString::from(format!("batch-skip-all-{:?}", props.row_id)),
                label: "Skip all".to_owned(),
                tone: PillTone::Secondary,
                enabled: true,
                selected: false,
                focus_handle: props.skip_all_handle,
                tab_index: props.base_tab + 1,
                appearance: props.appearance,
                palette,
            },
            Some(props.skip_all_action),
            window,
            cx,
        )
    });
    let skip_btn = pill_button(
        PillSpec {
            id: "card-batch-skip".into(),
            key: SharedString::from(format!("batch-skip-{:?}", props.row_id)),
            label: "Skip".to_owned(),
            tone: PillTone::Secondary,
            enabled: true,
            selected: false,
            focus_handle: props.skip_handle,
            tab_index: props.base_tab + 2,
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
            tab_index: props.base_tab + 3,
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
        .flex_wrap()
        .gap(px(tokens::CARD_BUTTON_GAP))
        .items_center()
        .justify_between()
        .child(
            div()
                .flex()
                .gap(px(tokens::CARD_BUTTON_GAP))
                .child(back_btn)
                .children(skip_all),
        )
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

impl BatchState {
    fn has_any_value(&self, cx: &App) -> bool {
        self.inputs
            .iter()
            .any(|input| !input.read(cx).value().trim().is_empty())
    }
}

impl BatchCard {
    fn render_form(
        self,
        state: Entity<BatchState>,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let palette = tokens::palette(self.appearance);

        let (inputs, skip_handle, submit_handle, can_submit) = {
            let s = state.read(cx);
            (
                s.inputs.clone(),
                s.skip_handle.clone(),
                s.next_handle.clone(),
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

        let action = |skip: bool| -> PillAction {
            let state = state.clone();
            let questions = self.questions.clone();
            let prompt_id = self.prompt_id.clone();
            let on_batch = self.on_batch.clone();
            Rc::new(move |window, cx| {
                let s = state.read(cx);
                if s.draft.submitted || (!skip && !s.has_any_value(cx)) {
                    return;
                }
                let collected = if skip {
                    BTreeMap::new()
                } else {
                    s.collect_answers(&questions, cx)
                };
                if on_batch.as_ref().is_some_and(|send| {
                    send(&prompt_id, BatchAnswer::Submit(collected), window, cx)
                }) {
                    state.update(cx, |s, _| s.draft.submitted = true);
                }
            })
        };
        let submit_action = action(false);
        let base_tab = self.questions.len() as isize;
        let skip_btn = pill_button(
            PillSpec {
                id: "card-form-skip".into(),
                key: SharedString::from(format!("form-skip-{:?}", self.row_id)),
                label: if self.questions.len() > 1 {
                    "Skip all"
                } else {
                    "Skip"
                }
                .to_owned(),
                tone: PillTone::Secondary,
                enabled: true,
                selected: false,
                focus_handle: skip_handle,
                tab_index: base_tab,
                appearance: self.appearance,
                palette,
            },
            Some(action(true)),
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
                    handle_form_key(event, focused_field, &inputs, &submit_action, window, cx);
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
    on_submit: &PillAction,
    window: &mut Window,
    cx: &mut App,
) {
    if handle_tab_key(event, window, cx) {
        return;
    }
    if event.keystroke.key == "escape" {
        cx.stop_propagation();
        window.blur(cx);
        return;
    }
    if event.keystroke.key != "enter" {
        return;
    }
    let Some(idx) = focused_field else {
        return;
    };
    cx.stop_propagation();
    if event.is_held {
        return;
    }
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
    outcome: Option<BatchOutcome>,
    max_w: f32,
    palette: tokens::Palette,
) -> AnyElement {
    let values: Vec<String> = questions
        .iter()
        .filter_map(|q| {
            let value = answers.get(&q.qid)?.as_ref()?;
            Some(if q.multi_select {
                hermes_core::decode_multi_answer(value).join(", ")
            } else {
                value.clone()
            })
        })
        .filter(|v| !v.trim().is_empty())
        .collect();
    let (status, tone) = batch_status(outcome, questions, values.is_empty());
    let ctx = (outcome.is_some() && !values.is_empty()).then(|| values.join(", "));
    let aria = questions.first().map_or(status, |q| q.question.as_str());
    settled_card(
        aria.to_owned(),
        status.to_owned(),
        ctx,
        tone,
        max_w,
        palette,
    )
    .into_any_element()
}

fn batch_status(
    outcome: Option<BatchOutcome>,
    questions: &[ClarifyItem],
    empty: bool,
) -> (&'static str, SettledTone) {
    match outcome {
        None => ("Closed", SettledTone::Muted),
        Some(BatchOutcome::TimedOut) => ("Timed out", SettledTone::Muted),
        Some(BatchOutcome::Cancelled) => ("Cancelled", SettledTone::Muted),
        Some(BatchOutcome::Submitted) if empty => ("Skipped", SettledTone::Muted),
        Some(BatchOutcome::Submitted) if is_form_batch(questions) => {
            ("Submitted form", SettledTone::Success)
        }
        Some(BatchOutcome::Submitted) => ("Submitted", SettledTone::Success),
    }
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
