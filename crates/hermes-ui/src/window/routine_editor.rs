use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use gpui_kit::{
    base::{
        RoleOverride,
        input::{InputAccessibility, InputBase, InputState, TextareaState},
    },
    prelude::FluentBuilder as _,
    *,
};
use hermes_core::{
    RoutineDetail, RoutineDraft, RoutineEdit, RoutineEditRequest, RoutineEditResult,
};

use super::BotWindow;
use crate::form::{
    ButtonKind, CardButton, card, card_button, card_error, field_editor_style, labeled_field,
    text_field,
};
use crate::tokens::{self, Appearance, Palette, px};

static NEXT_TICKET: AtomicU64 = AtomicU64::new(1);

enum Target {
    New,
    Loading,
    Existing(Box<RoutineDetail>),
}

pub(super) struct Editor {
    profile: String,
    target: Target,
    name: Entity<InputState>,
    schedule: Entity<InputState>,
    prompt: Entity<TextareaState>,
    pending: Option<u64>,
    error: Option<&'static str>,
}

impl Editor {
    pub(super) fn set_appearance(&self, appearance: Appearance, cx: &mut App) {
        for field in [&self.name, &self.schedule] {
            field.update(cx, |state, cx| {
                state.set_editor_style(field_editor_style(appearance));
                cx.notify();
            });
        }
        self.prompt.update(cx, |state, cx| {
            state.set_editor_style(field_editor_style(appearance));
            cx.notify();
        });
    }

    fn loaded(&mut self, detail: RoutineDetail, window: &mut Window, cx: &mut App) {
        self.name
            .update(cx, |s, cx| s.set_value(detail.name.clone(), window, cx));
        self.schedule.update(cx, |s, cx| {
            s.set_value(detail.schedule_display.clone(), window, cx)
        });
        self.prompt
            .update(cx, |s, cx| s.set_value(detail.prompt.clone(), window, cx));
        self.target = Target::Existing(Box::new(detail));
        window.focus(&self.name.read(cx).focus_handle(cx), cx);
    }

    fn fields(&self, palette: Palette, window: &Window, cx: &App) -> Div {
        let input = self.prompt.clone();
        div()
            .flex()
            .flex_col()
            .gap(px(tokens::CONNECT_CARD_GAP))
            .child(labeled_field(
                "Name",
                "routine-name",
                &self.name,
                palette,
                window,
                cx,
            ))
            .child(labeled_field(
                "Schedule",
                "routine-schedule",
                &self.schedule,
                palette,
                window,
                cx,
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(tokens::CONNECT_FIELD_GAP))
                    .text_size(px(tokens::FONT_SIZE_XS))
                    .text_color(rgba(palette.text_secondary))
                    .child("Instructions")
                    .child(
                        InputBase::new("routine-prompt")
                            .semantic_owner(input.entity_id())
                            .role(RoleOverride::Presentational)
                            .focused(input.read(cx).focus_handle(cx).is_focused(window))
                            .w_full()
                            .p(px(10.0))
                            .rounded(px(tokens::RADIUS_MD))
                            .bg(rgba(palette.bg_secondary))
                            .text_size(px(tokens::FONT_SIZE_BASE))
                            .line_height(px(tokens::LINE_HEIGHT_BASE))
                            .text_color(rgb(palette.text_primary))
                            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                                window.focus(&input.read(cx).focus_handle(cx), cx);
                            })
                            .child(self.prompt.clone()),
                    ),
            )
    }
}

impl BotWindow {
    pub fn set_on_edit_routine(&mut self, handler: Rc<dyn Fn(RoutineEditRequest) -> bool>) {
        self.on_edit_routine = Some(handler);
    }

    pub(super) fn open_routine_editor(
        &mut self,
        job: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(profile) = self.selected.clone() else {
            return;
        };
        self.routine_dialog = None;
        let name = text_field("Name", "Morning brief", self.appearance, window, cx);
        let schedule = text_field(
            "Schedule",
            "0 9 * * * or every 2h",
            self.appearance,
            window,
            cx,
        );
        let prompt = cx.new(|cx| {
            let mut input = TextareaState::new(window, cx)
                .placeholder("What should the bot do?")
                .auto_grow(3, 6)
                .submit_on_enter(false);
            input.set_editor_style(field_editor_style(self.appearance));
            input.set_accessibility(
                InputAccessibility::new(Some(Role::TextInput))
                    .with_label(Some("Instructions".into()))
                    .with_value_exposed(true),
            );
            input
        });
        self.routine_editor = Some(Editor {
            profile,
            name,
            schedule,
            prompt,
            target: Target::New,
            pending: None,
            error: None,
        });
        if let Some(job) = job {
            self.restore_focus(window, cx);
            self.send_edit(RoutineEdit::Load(job.to_owned()), cx);
        } else if let Some(editor) = &self.routine_editor {
            window.focus(&editor.name.read(cx).focus_handle(cx), cx);
        }
        cx.notify();
    }

    fn send_edit(&mut self, edit: RoutineEdit, cx: &mut Context<Self>) {
        let Some(editor) = &mut self.routine_editor else {
            return;
        };
        if editor.pending.is_some() {
            return;
        }
        if matches!(edit, RoutineEdit::Load(_)) {
            editor.target = Target::Loading;
        }
        let ticket = NEXT_TICKET.fetch_add(1, Ordering::Relaxed);
        let request = RoutineEditRequest {
            ticket,
            profile: editor.profile.clone(),
            edit,
        };
        if self
            .on_edit_routine
            .as_ref()
            .is_some_and(|send| send(request))
        {
            editor.pending = Some(ticket);
            editor.error = None;
        } else {
            editor.error = Some("Hermes is unavailable. Try again.");
        }
        cx.notify();
    }

    fn save_routine(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = &mut self.routine_editor else {
            return;
        };
        if editor.pending.is_some() {
            return;
        }
        let original = match &editor.target {
            Target::Loading => return,
            Target::Existing(old) => Some(old.clone()),
            Target::New => None,
        };
        let draft = RoutineDraft {
            name: editor.name.read(cx).value().trim().into(),
            schedule: editor.schedule.read(cx).value().trim().into(),
            prompt: editor.prompt.read(cx).value().to_string(),
        };
        if draft.name.is_empty() || draft.schedule.is_empty() || draft.prompt.trim().is_empty() {
            editor.error = Some("Enter a name, schedule and instructions.");
            cx.notify();
            return;
        }
        self.restore_focus(window, cx);
        self.send_edit(RoutineEdit::Save { original, draft }, cx);
    }

    pub fn routine_edited(
        &mut self,
        reply: RoutineEditResult,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = &mut self.routine_editor else {
            return;
        };
        if editor.pending != Some(reply.ticket) {
            return;
        }
        editor.pending = None;
        match reply.result {
            Ok(Some(detail)) => editor.loaded(detail, window, cx),
            Ok(None) => self.close_routine_editor(window, cx),
            Err(message) => editor.error = Some(message),
        }
        cx.notify();
    }

    pub(super) fn close_routine_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .routine_editor
            .as_ref()
            .is_some_and(|e| e.pending.is_some() && !matches!(e.target, Target::Loading))
        {
            return;
        }
        self.routine_editor = None;
        self.restore_focus(window, cx);
        cx.notify();
    }

    pub(super) fn routine_editor_view(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let editor = self.routine_editor.as_ref()?;
        let palette = tokens::palette(self.appearance);
        let loading = matches!(editor.target, Target::Loading);
        let creating = matches!(editor.target, Target::New);
        let saving = !loading && editor.pending.is_some();
        let title = if creating {
            "New routine"
        } else {
            "Edit routine"
        };
        let mut form = card(palette)
            .max_h(window.viewport_size().height - px(32.0))
            .max_w(window.viewport_size().width - px(32.0))
            .text_color(rgb(palette.text_primary))
            .child(div().text_size(px(tokens::FONT_SIZE_LG)).child(title));
        if !loading {
            form = form.child(
                div()
                    .id("routine-fields")
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(editor.fields(palette, window, cx).when(saving, |fields| {
                        fields
                            .relative()
                            .opacity(0.65)
                            .child(div().absolute().inset_0().occlude())
                    })),
            );
        } else if editor.pending.is_some() {
            form = form.child("Loading…");
        }
        let buttons = div()
            .flex()
            .gap(px(tokens::DIALOG_BUTTON_GAP))
            .child(card_button(
                CardButton {
                    id: "routine-editor-cancel",
                    label: "Cancel",
                    kind: ButtonKind::Quiet,
                    enabled: !saving,
                    palette,
                    on_click: Self::handler(cx, Self::close_routine_editor),
                },
                window,
                cx,
            ))
            .when(!loading, |d| {
                d.child(card_button(
                    CardButton {
                        id: "routine-editor-save",
                        label: if saving {
                            "Saving…"
                        } else if creating {
                            "Create"
                        } else {
                            "Save"
                        },
                        kind: ButtonKind::Primary,
                        enabled: !saving,
                        palette,
                        on_click: Self::handler(cx, Self::save_routine),
                    },
                    window,
                    cx,
                ))
            });
        Some(
            div()
                .id("routine-editor")
                .test_support()
                .role(Role::Dialog)
                .aria_label(title)
                .absolute()
                .inset_0()
                .bg(rgba(palette.bg_scrim))
                .flex()
                .items_center()
                .justify_center()
                .occlude()
                .child(
                    form.when_some(editor.error, |d, error| {
                        d.child(card_error("routine-editor-error", error.into(), palette))
                    })
                    .child(buttons),
                )
                .into_any_element(),
        )
    }
}
