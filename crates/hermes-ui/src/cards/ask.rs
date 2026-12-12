use std::rc::Rc;

use gpui_kit::{
    base::input::{InputEvent, InputState},
    prelude::FluentBuilder as _,
    *,
};
use hermes_core::RowId;

use crate::cards::{
    PillAction, PillSpec, PillTone, SettledTone, card_input_box, card_row_wrap, card_shell,
    ensure_focus_handles, handle_tab_key, pill_button, settled_card,
};
use crate::form::{field_editor_style, text_field};
use crate::tokens::px;
use crate::tokens::{self, Appearance};
use crate::transcript::AnswerHandler;

const APPROVAL_LABELS: [(&str, &str); 4] = [
    ("once", "Allow once"),
    ("session", "Allow this session"),
    ("always", "Always allow"),
    ("deny", "Deny"),
];

const APPROVAL_SETTLED_LABELS: [(&str, &str); 4] = [
    ("once", "Allowed once"),
    ("session", "Allowed for this session"),
    ("always", "Always allowed"),
    ("deny", "Denied"),
];

const APPROVAL_ORDER: [&str; 4] = ["once", "session", "always", "deny"];
const CUSTOM_PLACEHOLDER: &str = "Your own answer";

#[derive(IntoElement)]
pub(crate) struct ApprovalCard {
    pub row_id: RowId,
    pub prompt_id: String,
    pub command: String,
    pub description: String,
    pub choices: Vec<String>,
    pub settled: bool,
    pub answer: Option<String>,
    pub max_w: f32,
    pub appearance: Appearance,
    pub on_answer: Option<AnswerHandler>,
}

#[derive(Default)]
struct ApprovalState {
    chosen: Option<String>,
    handles: Vec<FocusHandle>,
}

impl RenderOnce for ApprovalCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = tokens::palette(self.appearance);
        let state = window.use_keyed_state(
            SharedString::from(format!(
                "card-approval-{:?}-{}",
                self.row_id, self.prompt_id
            )),
            cx,
            |_, _| ApprovalState::default(),
        );
        let title = if self.description.trim().is_empty() {
            "Needs approval".to_owned()
        } else {
            self.description.clone()
        };

        if self.settled {
            let chosen = self
                .answer
                .as_deref()
                .or_else(|| state.read(cx).chosen.as_deref());
            let status = chosen
                .map(approval_settled_label)
                .unwrap_or("Answered")
                .to_owned();
            let tone = match chosen {
                Some("deny") => SettledTone::Danger,
                Some("once" | "session" | "always") => SettledTone::Success,
                _ => SettledTone::Muted,
            };
            let ctx = (!self.command.trim().is_empty()).then_some(self.command);
            return settled_card(title, status, ctx, tone, self.max_w, palette);
        }

        let ordered = ordered_approval_choices(&self.choices);
        state.update(cx, |s, cx| {
            ensure_focus_handles(&mut s.handles, ordered.len(), cx);
        });
        let handles = state.read(cx).handles.clone();
        let buttons = render_approval_buttons(&self, &ordered, &handles, &state, window, cx);

        let has_deny = self.choices.iter().any(|c| c == "deny");
        let esc_prompt = self.prompt_id.clone();
        let esc_answer = self.on_answer.clone();
        let esc_state = state;

        card_row_wrap(
            card_shell("transcript-ask", title.clone(), self.max_w, palette)
                .on_key_down(move |event: &KeyDownEvent, window, cx| {
                    if handle_tab_key(event, window, cx) || !has_deny {
                        return;
                    }
                    if event.keystroke.key == "escape" {
                        cx.stop_propagation();
                        submit_approval(&esc_state, &esc_answer, &esc_prompt, "deny", window, cx);
                    }
                })
                .child(
                    div()
                        .id("card-approval-title")
                        .test_support()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(palette.text_primary))
                        .child(title),
                )
                .when(!self.command.is_empty(), |d| {
                    d.child(
                        div()
                            .id("transcript-ask-command")
                            .test_support()
                            .rounded(px(tokens::RADIUS_MD))
                            .px(px(tokens::FOLD_ROW_PAD_X))
                            .py(px(tokens::FOLD_ROW_PAD_Y))
                            .bg(rgba(palette.bg_secondary))
                            .font_family("Menlo")
                            .text_size(px(tokens::FONT_SIZE_SM))
                            .line_height(px(tokens::LINE_HEIGHT_SM))
                            .text_color(rgb(palette.text_primary))
                            .child(self.command),
                    )
                })
                .child(
                    div()
                        .id("card-approval-actions")
                        .test_support()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(tokens::CARD_BUTTON_GAP))
                        .children(buttons),
                ),
        )
    }
}

fn submit_approval(
    state: &Entity<ApprovalState>,
    on_answer: &Option<AnswerHandler>,
    prompt_id: &str,
    choice: &str,
    window: &mut Window,
    cx: &mut App,
) {
    if state.read(cx).chosen.is_some() {
        return;
    }
    state.update(cx, |s, cx| {
        s.chosen = Some(choice.to_owned());
        cx.notify();
    });
    if let Some(handler) = on_answer {
        handler(prompt_id, choice, window, cx);
    }
}

fn render_approval_buttons(
    card: &ApprovalCard,
    ordered: &[(usize, &str)],
    handles: &[FocusHandle],
    state: &Entity<ApprovalState>,
    window: &mut Window,
    cx: &mut App,
) -> Vec<AnyElement> {
    let palette = tokens::palette(card.appearance);
    ordered
        .iter()
        .enumerate()
        .map(|(visual_idx, &(wire_idx, choice))| {
            let tone = match choice {
                "once" => PillTone::Primary,
                "deny" => PillTone::Danger,
                _ if visual_idx == 0 => PillTone::Primary,
                _ => PillTone::Secondary,
            };
            let prompt_id = card.prompt_id.clone();
            let value = choice.to_owned();
            let state = state.clone();
            let on_answer = card.on_answer.clone();
            let action: PillAction = Rc::new(move |window, cx| {
                submit_approval(&state, &on_answer, &prompt_id, &value, window, cx);
            });
            pill_button(
                PillSpec {
                    id: ("transcript-ask-choice", wire_idx).into(),
                    key: SharedString::from(format!("apr-{:?}-{wire_idx}", card.row_id)),
                    label: approval_label(choice).to_owned(),
                    tone,
                    enabled: true,
                    selected: false,
                    focus_handle: handles[visual_idx].clone(),
                    tab_index: visual_idx as isize,
                    appearance: card.appearance,
                    palette,
                },
                Some(action),
                window,
                cx,
            )
        })
        .collect()
}

#[derive(IntoElement)]
pub(crate) struct ClarifyCard {
    pub row_id: RowId,
    pub prompt_id: String,
    pub question: String,
    pub choices: Vec<String>,
    pub multi_select: bool,
    pub settled: bool,
    pub answer: Option<String>,
    pub max_w: f32,
    pub appearance: Appearance,
    pub on_answer: Option<AnswerHandler>,
}

struct ClarifyState {
    input: Entity<InputState>,
    selected: Vec<String>,
    chosen: Option<String>,
    choice_handles: Vec<FocusHandle>,
    submit_handle: FocusHandle,
    appearance: Appearance,
    _sub: Subscription,
}

impl ClarifyState {
    fn new(appearance: Appearance, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = text_field("Answer", CUSTOM_PLACEHOLDER, appearance, window, cx);
        let sub = cx.subscribe(&input, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        Self {
            input,
            selected: Vec::new(),
            chosen: None,
            choice_handles: Vec::new(),
            submit_handle: cx.focus_handle(),
            appearance,
            _sub: sub,
        }
    }

    fn sync_appearance(&mut self, appearance: Appearance, cx: &mut Context<Self>) {
        if self.appearance == appearance {
            return;
        }
        self.appearance = appearance;
        self.input.update(cx, |input, cx| {
            input.set_editor_style(field_editor_style(appearance));
            cx.notify();
        });
    }

    fn parts(&self, cx: &App) -> Vec<String> {
        super::draft::parts(&self.selected, &self.input.read(cx).value(), true)
    }
}

impl RenderOnce for ClarifyCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = tokens::palette(self.appearance);
        let appearance = self.appearance;
        let state = window.use_keyed_state(
            SharedString::from(format!("card-clarify-{:?}-{}", self.row_id, self.prompt_id)),
            cx,
            |window, cx| ClarifyState::new(appearance, window, cx),
        );
        state.update(cx, |s, cx| {
            s.sync_appearance(appearance, cx);
            ensure_focus_handles(&mut s.choice_handles, self.choices.len(), cx);
        });

        if self.settled {
            let chosen = self
                .answer
                .as_deref()
                .or_else(|| state.read(cx).chosen.as_deref())
                .filter(|text| !text.trim().is_empty());
            let status = match chosen {
                Some(ans) if self.multi_select => {
                    format!(
                        "Answered · {}",
                        hermes_core::decode_multi_answer(ans).join(", ")
                    )
                }
                Some(ans) => format!("Answered · {ans}"),
                None => "Answered".to_owned(),
            };
            return settled_card(
                self.question.clone(),
                status,
                Some(self.question),
                SettledTone::Success,
                self.max_w,
                palette,
            );
        }

        let (input, selected, choice_handles, submit_handle, composed) = {
            let s = state.read(cx);
            (
                s.input.clone(),
                s.selected.clone(),
                s.choice_handles.clone(),
                s.submit_handle.clone(),
                s.parts(cx),
            )
        };
        let buttons = render_clarify_choices(&self, &selected, &choice_handles, &state, window, cx);

        let submit_action =
            make_clarify_submit(&self.prompt_id, &self.on_answer, &state, self.multi_select);
        let submit_btn = pill_button(
            PillSpec {
                id: "card-clarify-submit".into(),
                key: SharedString::from(format!("clr-sub-{:?}", self.row_id)),
                label: "Submit".to_owned(),
                tone: PillTone::Primary,
                enabled: !composed.is_empty(),
                selected: false,
                focus_handle: submit_handle,
                tab_index: (self.choices.len() + 1) as isize,
                appearance: self.appearance,
                palette,
            },
            Some(submit_action.clone()),
            window,
            cx,
        );
        let input_focused = input.read(cx).focus_handle(cx).is_focused(window);

        card_row_wrap(
            card_shell("transcript-ask", self.question.clone(), self.max_w, palette)
                .on_key_down(move |event: &KeyDownEvent, window, cx| {
                    if handle_tab_key(event, window, cx) {
                        return;
                    }
                    if event.keystroke.key == "enter" && input_focused {
                        cx.stop_propagation();
                        submit_action(window, cx);
                    }
                })
                .child(
                    div()
                        .id("card-clarify-question")
                        .test_support()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(palette.text_primary))
                        .child(self.question),
                )
                .when(!buttons.is_empty(), |d| {
                    d.child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .gap(px(tokens::CARD_BUTTON_GAP))
                            .children(buttons),
                    )
                })
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(tokens::CARD_BUTTON_GAP))
                        .child(div().flex_1().min_w_0().child(card_input_box(
                            "card-clarify-input",
                            &input,
                            self.appearance,
                            window,
                            cx,
                        )))
                        .child(submit_btn),
                ),
        )
    }
}

fn make_clarify_submit(
    prompt_id: &str,
    on_answer: &Option<AnswerHandler>,
    state: &Entity<ClarifyState>,
    multi: bool,
) -> PillAction {
    let prompt_id = prompt_id.to_owned();
    let state = state.clone();
    let on_answer = on_answer.clone();
    Rc::new(move |window, cx| {
        let s = state.read(cx);
        let parts = s.parts(cx);
        if parts.is_empty() || s.chosen.is_some() {
            return;
        }
        let value = if multi {
            hermes_core::encode_multi_answer(&parts)
        } else {
            parts.join("")
        };
        state.update(cx, |s, cx| {
            s.chosen = Some(value.clone());
            cx.notify();
        });
        if let Some(handler) = &on_answer {
            handler(&prompt_id, &value, window, cx);
        }
    })
}

fn render_clarify_choices(
    card: &ClarifyCard,
    selected: &[String],
    handles: &[FocusHandle],
    state: &Entity<ClarifyState>,
    window: &mut Window,
    cx: &mut App,
) -> Vec<AnyElement> {
    let palette = tokens::palette(card.appearance);
    let multi = card.multi_select;
    card.choices
        .iter()
        .enumerate()
        .map(|(index, choice)| {
            let is_selected = multi && selected.iter().any(|item| item == choice);
            let tone = if is_selected {
                PillTone::Selected
            } else if !multi && index == 0 {
                PillTone::Primary
            } else {
                PillTone::Secondary
            };
            let value = choice.clone();
            let prompt_id = card.prompt_id.clone();
            let state = state.clone();
            let on_answer = card.on_answer.clone();
            let action: PillAction = Rc::new(move |window, cx| {
                if state.read(cx).chosen.is_some() {
                    return;
                }
                if multi {
                    state.update(cx, |s, cx| {
                        super::draft::pick(&mut s.selected, &value, true);
                        cx.notify();
                    });
                    return;
                }
                state.update(cx, |s, cx| {
                    s.chosen = Some(value.clone());
                    cx.notify();
                });
                if let Some(handler) = &on_answer {
                    handler(&prompt_id, &value, window, cx);
                }
            });
            pill_button(
                PillSpec {
                    id: ("transcript-ask-choice", index).into(),
                    key: SharedString::from(format!("clr-{:?}-{index}", card.row_id)),
                    label: choice.clone(),
                    tone,
                    enabled: true,
                    selected: is_selected,
                    focus_handle: handles[index].clone(),
                    tab_index: index as isize,
                    appearance: card.appearance,
                    palette,
                },
                Some(action),
                window,
                cx,
            )
        })
        .collect()
}

pub(crate) fn approval_label(choice: &str) -> &str {
    APPROVAL_LABELS
        .iter()
        .find(|(key, _)| *key == choice)
        .map_or(choice, |(_, label)| label)
}

pub(crate) fn approval_settled_label(choice: &str) -> &str {
    APPROVAL_SETTLED_LABELS
        .iter()
        .find(|(key, _)| *key == choice)
        .map_or(choice, |(_, label)| label)
}

fn ordered_approval_choices(choices: &[String]) -> Vec<(usize, &str)> {
    let mut ordered = Vec::with_capacity(choices.len());
    for wanted in APPROVAL_ORDER {
        if let Some((idx, choice)) = choices
            .iter()
            .enumerate()
            .find(|(_, c)| c.as_str() == wanted)
        {
            ordered.push((idx, choice.as_str()));
        }
    }
    for (idx, choice) in choices.iter().enumerate() {
        if !APPROVAL_ORDER.contains(&choice.as_str()) {
            ordered.push((idx, choice.as_str()));
        }
    }
    ordered
}

#[cfg(test)]
mod tests {
    use super::{approval_label, approval_settled_label, ordered_approval_choices};

    #[test]
    fn approval_choices_reorder_to_reference_order_preserving_wire_indices() {
        let wire: Vec<String> = ["once", "deny", "session", "always"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        let ordered = ordered_approval_choices(&wire);
        assert_eq!(
            ordered,
            vec![(0, "once"), (2, "session"), (3, "always"), (1, "deny")]
        );
        assert_eq!(approval_label("once"), "Allow once");
        assert_eq!(approval_settled_label("once"), "Allowed once");
        assert_eq!(approval_settled_label("deny"), "Denied");
    }
}
