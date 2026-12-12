use std::rc::Rc;

use gpui_kit::{
    base::input::{InputAccessibility, InputEvent, InputState},
    *,
};
use hermes_core::{MaskedKind, RowId};

use crate::cards::{
    PillAction, PillSpec, PillTone, SettledTone, card_input_box, card_row_wrap, card_shell,
    focus_ring_color, handle_tab_key, pill_button, settled_card,
};
use crate::form::field_editor_style;
use crate::icon::{Icon, icon};
use crate::tokens::px;
use crate::tokens::{self, Appearance};
use crate::transcript::AnswerHandler;

const SECRET_PLACEHOLDER: &str = "Enter secret value";
const SUDO_PLACEHOLDER: &str = "Enter password";
const SECRET_NOTICE: &str = "Sent directly to Hermes, never stored locally.";

#[derive(IntoElement)]
pub(crate) struct MaskedCard {
    pub row_id: RowId,
    pub prompt_id: String,
    pub kind: MaskedKind,
    pub label: String,
    pub detail: String,
    pub settled: bool,
    pub max_w: f32,
    pub appearance: Appearance,
    pub on_answer: Option<AnswerHandler>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MaskedAction {
    Cancel,
    Submit,
}

struct MaskedState {
    input: Entity<InputState>,
    revealed: bool,
    outcome: Option<MaskedAction>,
    reveal_handle: FocusHandle,
    cancel_handle: FocusHandle,
    submit_handle: FocusHandle,
    appearance: Appearance,
    _sub: Subscription,
}

impl MaskedState {
    fn new(
        kind: MaskedKind,
        appearance: Appearance,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let placeholder = match kind {
            MaskedKind::Secret => SECRET_PLACEHOLDER,
            MaskedKind::Sudo => SUDO_PLACEHOLDER,
        };
        let label = match kind {
            MaskedKind::Secret => "Secret value",
            MaskedKind::Sudo => "Password",
        };
        let input = cx.new(|cx| {
            let mut state = InputState::new(window, cx)
                .masked(true)
                .placeholder(placeholder);
            state.set_editor_style(field_editor_style(appearance));
            state.set_accessibility(
                InputAccessibility::new(Some(Role::PasswordInput))
                    .with_label(Some(label.into()))
                    .with_placeholder(Some(placeholder.into()))
                    .with_value_exposed(false),
            );
            state
        });
        let sub = cx.subscribe(&input, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        Self {
            input,
            revealed: false,
            outcome: None,
            reveal_handle: cx.focus_handle(),
            cancel_handle: cx.focus_handle(),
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
        self.input.update(cx, |state, cx| {
            state.set_editor_style(field_editor_style(appearance));
            cx.notify();
        });
    }

    fn toggle_reveal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.revealed = !self.revealed;
        let masked = !self.revealed;
        self.input.update(cx, |state, cx| {
            state.set_masked(masked, window, cx);
        });
        cx.notify();
    }

    fn finish(
        &mut self,
        action: MaskedAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> SharedString {
        self.outcome = Some(action);
        let value = match action {
            MaskedAction::Submit => self.input.read(cx).value(),
            MaskedAction::Cancel => "".into(),
        };
        self.revealed = false;
        self.input.update(cx, |state, cx| {
            state.set_value("", window, cx);
            state.set_masked(true, window, cx);
        });
        cx.notify();
        value
    }
}

impl RenderOnce for MaskedCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = tokens::palette(self.appearance);
        let kind = self.kind;
        let appearance = self.appearance;
        let state = window.use_keyed_state(
            SharedString::from(format!("card-masked-{:?}-{}", self.row_id, self.prompt_id)),
            cx,
            |window, cx| MaskedState::new(kind, appearance, window, cx),
        );
        state.update(cx, |s, cx| s.sync_appearance(appearance, cx));

        let title = masked_title(self.kind, &self.label);
        if self.settled {
            return render_settled_masked(
                self.kind,
                title,
                state.read(cx).outcome == Some(MaskedAction::Cancel),
                self.max_w,
                palette,
            );
        }

        let (input, revealed, reveal_handle, cancel_handle, submit_handle, has_value) = {
            let s = state.read(cx);
            (
                s.input.clone(),
                s.revealed,
                s.reveal_handle.clone(),
                s.cancel_handle.clone(),
                s.submit_handle.clone(),
                !s.input.read(cx).value().is_empty(),
            )
        };
        let reveal_btn = render_reveal_button(
            revealed,
            reveal_handle,
            state.clone(),
            self.appearance,
            window,
        );
        let cancel_action = masked_action(
            &state,
            &self.prompt_id,
            &self.on_answer,
            MaskedAction::Cancel,
        );
        let submit_action = masked_action(
            &state,
            &self.prompt_id,
            &self.on_answer,
            MaskedAction::Submit,
        );
        let cancel_btn = pill_button(
            PillSpec {
                id: "card-masked-cancel".into(),
                key: SharedString::from(format!("mask-cancel-{:?}", self.row_id)),
                label: "Skip".to_owned(),
                tone: PillTone::Secondary,
                enabled: true,
                selected: false,
                focus_handle: cancel_handle,
                tab_index: 2,
                appearance: self.appearance,
                palette,
            },
            Some(cancel_action.clone()),
            window,
            cx,
        );
        let submit_btn = pill_button(
            PillSpec {
                id: "card-masked-submit".into(),
                key: SharedString::from(format!("mask-submit-{:?}", self.row_id)),
                label: "Submit".to_owned(),
                tone: PillTone::Primary,
                enabled: has_value,
                selected: false,
                focus_handle: submit_handle,
                tab_index: 3,
                appearance: self.appearance,
                palette,
            },
            Some(submit_action.clone()),
            window,
            cx,
        );
        let input_focused = input.read(cx).focus_handle(cx).is_focused(window);
        let detail = render_masked_detail(self.kind, &self.detail, palette);

        card_row_wrap(
            card_shell("transcript-ask", title.clone(), self.max_w, palette)
                .on_key_down(move |event: &KeyDownEvent, window, cx| {
                    handle_masked_key(
                        event,
                        input_focused,
                        &cancel_action,
                        &submit_action,
                        window,
                        cx,
                    );
                })
                .child(
                    div()
                        .id("card-masked")
                        .test_support()
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap(px(tokens::CARD_GAP))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(tokens::CARD_SECTION_GAP))
                                .child(icon(
                                    Icon::Lock,
                                    tokens::CARD_BADGE_ICON_SIZE,
                                    tokens::CARD_BADGE_ICON_SIZE,
                                    rgba(palette.icon_secondary),
                                ))
                                .child(
                                    div()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(rgb(palette.text_primary))
                                        .child(title),
                                ),
                        )
                        .children(detail)
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(tokens::CARD_BUTTON_GAP))
                                .child(div().flex_1().min_w_0().child(card_input_box(
                                    "card-masked-input",
                                    &input,
                                    self.appearance,
                                    window,
                                    cx,
                                )))
                                .child(reveal_btn),
                        )
                        .child(
                            div()
                                .text_size(px(tokens::FONT_SIZE_XS))
                                .line_height(px(tokens::LINE_HEIGHT_XS))
                                .text_color(rgba(palette.text_tertiary))
                                .child(SECRET_NOTICE),
                        )
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_end()
                                .gap(px(tokens::CARD_BUTTON_GAP))
                                .child(cancel_btn)
                                .child(submit_btn),
                        ),
                ),
        )
    }
}

fn masked_title(kind: MaskedKind, label: &str) -> String {
    match kind {
        MaskedKind::Secret if !label.trim().is_empty() => label.to_owned(),
        MaskedKind::Secret => "Secret required".to_owned(),
        MaskedKind::Sudo => "Administrator password".to_owned(),
    }
}

fn render_settled_masked(
    kind: MaskedKind,
    title: String,
    skipped: bool,
    max_w: f32,
    palette: tokens::Palette,
) -> Div {
    let (status, tone) = if skipped {
        ("Skipped", SettledTone::Muted)
    } else {
        let label = match kind {
            MaskedKind::Secret => "Secret submitted",
            MaskedKind::Sudo => "Password submitted",
        };
        (label, SettledTone::Success)
    };
    settled_card(title, status.to_owned(), None, tone, max_w, palette)
}

fn render_masked_detail(
    kind: MaskedKind,
    detail: &str,
    palette: tokens::Palette,
) -> Option<AnyElement> {
    if detail.trim().is_empty() {
        return None;
    }
    let elem = match kind {
        MaskedKind::Sudo => div()
            .id("card-masked-detail")
            .test_support()
            .rounded(px(tokens::RADIUS_MD))
            .px(px(tokens::FOLD_ROW_PAD_X))
            .py(px(tokens::FOLD_ROW_PAD_Y))
            .bg(rgba(palette.bg_secondary))
            .font_family("Menlo")
            .text_size(px(tokens::FONT_SIZE_SM))
            .line_height(px(tokens::LINE_HEIGHT_SM))
            .text_color(rgb(palette.text_primary))
            .child(detail.to_owned())
            .into_any_element(),
        MaskedKind::Secret => div()
            .id("card-masked-detail")
            .test_support()
            .text_size(px(tokens::FONT_SIZE_SM))
            .line_height(px(tokens::LINE_HEIGHT_SM))
            .text_color(rgba(palette.text_secondary))
            .child(detail.to_owned())
            .into_any_element(),
    };
    Some(elem)
}

fn render_reveal_button(
    revealed: bool,
    reveal_handle: FocusHandle,
    state: Entity<MaskedState>,
    appearance: Appearance,
    window: &Window,
) -> AnyElement {
    let palette = tokens::palette(appearance);
    let focused = reveal_handle.is_focused(window);
    let focus = reveal_handle.tab_stop(true).tab_index(1);
    let (label, glyph) = if revealed {
        ("Hide value", Icon::EyeOff)
    } else {
        ("Show value", Icon::Eye)
    };
    div()
        .id("card-masked-reveal")
        .test_support()
        .role(Role::Button)
        .aria_label(label)
        .track_focus(&focus)
        .w(px(tokens::CARD_INPUT_HEIGHT))
        .h(px(tokens::CARD_INPUT_HEIGHT))
        .flex_shrink_0()
        .rounded(px(tokens::RADIUS_MD))
        .bg(rgba(palette.bg_secondary))
        .hover(|s| s.bg(rgba(palette.bg_secondary_hover)))
        .border(px(if focused {
            tokens::FOCUS_RING_WIDTH
        } else {
            tokens::BORDER_HAIRLINE
        }))
        .border_color(if focused {
            rgb(focus_ring_color(appearance))
        } else {
            rgba(palette.border_secondary)
        })
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .on_click(move |_, window, cx| {
            state.update(cx, |s, cx| s.toggle_reveal(window, cx));
        })
        .child(icon(
            glyph,
            tokens::CARD_ICON_SIZE,
            tokens::CARD_ICON_SIZE,
            rgba(palette.icon_secondary),
        ))
        .into_any_element()
}

fn masked_action(
    state: &Entity<MaskedState>,
    prompt_id: &str,
    on_answer: &Option<AnswerHandler>,
    action: MaskedAction,
) -> PillAction {
    let state = state.clone();
    let prompt_id = prompt_id.to_owned();
    let on_answer = on_answer.clone();
    Rc::new(move |window, cx| {
        let s = state.read(cx);
        if s.outcome.is_some()
            || (action == MaskedAction::Submit && s.input.read(cx).value().is_empty())
        {
            return;
        }
        let value = state.update(cx, |s, cx| s.finish(action, window, cx));
        if let Some(handler) = &on_answer {
            handler(&prompt_id, &value, window, cx);
        }
    })
}

fn handle_masked_key(
    event: &KeyDownEvent,
    input_focused: bool,
    on_cancel: &PillAction,
    on_submit: &PillAction,
    window: &mut Window,
    cx: &mut App,
) {
    if handle_tab_key(event, window, cx) {
        return;
    }
    if event.keystroke.key == "escape" {
        cx.stop_propagation();
        on_cancel(window, cx);
    } else if event.keystroke.key == "enter" && input_focused {
        cx.stop_propagation();
        on_submit(window, cx);
    }
}
