use std::rc::Rc;

use gpui_kit::{prelude::FluentBuilder as _, *};
use hermes_core::{Routine, RoutineExecution};

use crate::icon::{Icon, icon};
use crate::inspector::StringHandler;
use crate::sidebar::{ClickHandler, elevated_round_button};
use crate::tokens::px;
use crate::tokens::{self, Appearance, Palette};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoutineIntent {
    Pause,
    Resume,
    Run,
    Cancel,
    Delete,
    History,
}

impl RoutineIntent {
    pub(crate) fn toggle(enabled: bool) -> Self {
        if enabled { Self::Pause } else { Self::Resume }
    }
}

pub type RoutineActionHandler = Rc<dyn Fn(&str, &str, RoutineIntent, &mut Window, &mut App)>;
pub(crate) type RoutineAction = Rc<dyn Fn(&str, RoutineIntent, &mut Window, &mut App)>;

const PROMPT_TRUNCATE_CHARS: usize = 160;
const LOADING_RUNS: &str = "Loading recent runs...";
const NO_RUNS: &str = "No runs yet";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoutineRunItem {
    pub id: String,
    pub title: String,
    pub status: String,
    pub preview: String,
    pub started_at: Option<i64>,
}

pub(crate) struct RoutineDialogHandlers {
    pub action: RoutineAction,
    pub on_edit: StringHandler,
    pub on_close: ClickHandler,
}

pub(crate) struct RoutineDialog {
    routine: Routine,
    runs: Option<Vec<RoutineRunItem>>,
    history_error: Option<String>,
    refresh_history: bool,
    zone: hermes_blocks::TimeZone,
    appearance: Appearance,
    expanded_prompt: bool,
    confirm_delete: bool,
    focus_handle: FocusHandle,
    handlers: RoutineDialogHandlers,
}

impl RoutineDialog {
    pub(crate) fn new(
        routine: Routine,
        runs: Option<Vec<RoutineRunItem>>,
        appearance: Appearance,
        zone: hermes_blocks::TimeZone,
        handlers: RoutineDialogHandlers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        Self {
            routine,
            runs,
            zone,
            history_error: None,
            refresh_history: false,
            appearance,
            expanded_prompt: false,
            confirm_delete: false,
            focus_handle,
            handlers,
        }
    }

    pub(crate) fn job_id(&self) -> &str {
        &self.routine.id
    }

    pub(crate) fn set_routine(&mut self, routine: Routine, cx: &mut Context<Self>) {
        if self.routine == routine {
            return;
        }
        self.refresh_history |= self.routine.last_run != routine.last_run
            || (self.routine.execution != routine.execution
                && matches!(
                    routine.execution,
                    RoutineExecution::Finished(_) | RoutineExecution::Failed(_)
                ));
        self.routine = routine;
        cx.notify();
    }

    pub(crate) fn set_runs(&mut self, runs: Vec<RoutineRunItem>, cx: &mut Context<Self>) {
        self.history_error = None;
        self.runs = Some(runs);
        cx.notify();
    }

    pub(crate) fn history_failed(&mut self, error: String, cx: &mut Context<Self>) {
        self.history_error = Some(error);
        cx.notify();
    }

    pub(crate) fn set_appearance(&mut self, appearance: Appearance, cx: &mut Context<Self>) {
        if self.appearance == appearance {
            return;
        }
        self.appearance = appearance;
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        (self.handlers.on_close)(window, cx);
    }

    fn run_now(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let intent = match &self.routine.execution {
            RoutineExecution::Starting | RoutineExecution::Active { stopping: true, .. } => return,
            RoutineExecution::Active { .. } => RoutineIntent::Cancel,
            _ => RoutineIntent::Run,
        };
        (self.handlers.action)(&self.routine.id, intent, window, cx);
    }

    fn toggle_enabled(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let intent = RoutineIntent::toggle(self.routine.enabled);
        (self.handlers.action)(&self.routine.id, intent, window, cx);
    }

    fn edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        (self.handlers.on_edit)(&self.routine.id, window, cx);
    }

    fn confirm_and_delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        (self.handlers.action)(&self.routine.id, RoutineIntent::Delete, window, cx);
        self.confirm_delete = false;
        cx.notify();
    }
}

impl Render for RoutineDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.refresh_history) {
            (self.handlers.action)(&self.routine.id, RoutineIntent::History, window, cx);
        }
        let palette = tokens::palette(self.appearance);
        let entity = cx.entity();
        let on_close: ClickHandler = Rc::new({
            let entity = entity.clone();
            move |window, cx| entity.update(cx, |this, cx| this.close(window, cx))
        });
        let close_btn = elevated_round_button(
            "routine-dialog-close",
            "Close routine details",
            icon(
                Icon::Close,
                tokens::CLOSE_ICON_SIZE,
                tokens::CLOSE_ICON_SIZE,
                rgba(palette.icon_secondary),
            ),
            palette,
            on_close,
            window,
            cx,
        );

        let next_run_text = match (&self.routine.next_run, self.routine.enabled) {
            (Some(next), true) => hermes_blocks::scheduled_time(next, &self.zone),
            _ => self.routine.state.label().to_owned(),
        };
        let last_run_text = format_last_run(
            self.routine
                .last_run
                .as_deref()
                .map(|last| hermes_blocks::scheduled_time(last, &self.zone))
                .as_deref(),
            self.routine.last_status.as_deref(),
        );
        let prompt_len = self.routine.prompt_preview.chars().count();
        let long_prompt = prompt_len > PROMPT_TRUNCATE_CHARS;
        let prompt_display = if long_prompt && !self.expanded_prompt {
            let cut: String = self
                .routine
                .prompt_preview
                .chars()
                .take(PROMPT_TRUNCATE_CHARS)
                .collect();
            format!("{cut}...")
        } else if self.routine.prompt_preview.is_empty() {
            "No instructions preview available.".to_owned()
        } else {
            self.routine.prompt_preview.clone()
        };

        let footer = dialog_footer(&self.routine, self.confirm_delete, palette, entity.clone());

        div()
            .id("routine-dialog")
            .test_support()
            .role(Role::Dialog)
            .aria_label(self.routine.name.clone())
            .track_focus(&self.focus_handle)
            .absolute()
            .inset_0()
            .bg(rgba(palette.bg_scrim))
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| this.close(window, cx)),
            )
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    this.close(window, cx);
                }
            }))
            .child(
                div()
                    .id("routine-dialog-card")
                    .test_support()
                    .w(px(tokens::ROUTINE_DIALOG_WIDTH)
                        .min(window.viewport_size().width - px(32.0)))
                    .max_h(px(620.0).min(window.viewport_size().height - px(32.0)))
                    .p(px(tokens::ROUTINE_DIALOG_PAD))
                    .rounded(px(tokens::RADIUS_OVERLAY))
                    .bg(rgb(palette.bg_elevated))
                    .shadow(tokens::modal_shadows(palette))
                    .flex()
                    .flex_col()
                    .gap(px(tokens::ROUTINE_DIALOG_GAP))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_start()
                            .justify_between()
                            .gap(px(tokens::DIALOG_BUTTON_GAP))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .child(
                                        div()
                                            .id("routine-dialog-title")
                                            .test_support()
                                            .truncate()
                                            .text_size(px(tokens::FONT_SIZE_LG))
                                            .line_height(px(tokens::LINE_HEIGHT_LG))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(rgb(palette.text_primary))
                                            .child(self.routine.name.clone()),
                                    )
                                    .child(
                                        div()
                                            .id("routine-dialog-state")
                                            .test_support()
                                            .text_size(px(tokens::FONT_SIZE_SM))
                                            .line_height(px(tokens::LINE_HEIGHT_SM))
                                            .text_color(rgba(palette.text_secondary))
                                            .child(self.routine.state.label()),
                                    ),
                            )
                            .child(close_btn),
                    )
                    .child(
                        div()
                            .id("routine-dialog-body")
                            .min_h_0()
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .gap(px(tokens::ROUTINE_DIALOG_GAP))
                            .when_some(execution_text(&self.routine.execution), |d, text| {
                                d.child(field_block(
                                    "Run now",
                                    "routine-dialog-result",
                                    text,
                                    palette,
                                ))
                            })
                            .when_some(self.routine.notice.clone(), |d, text| {
                                d.child(field_block(
                                    "Notice",
                                    "routine-dialog-notice",
                                    text,
                                    palette,
                                ))
                            })
                            .child(field_block(
                                "Runs",
                                "routine-dialog-schedule",
                                self.routine.schedule.clone(),
                                palette,
                            ))
                            .child(field_block(
                                "Next run",
                                "routine-dialog-next-run",
                                next_run_text,
                                palette,
                            ))
                            .when_some(last_run_text, |d, text| {
                                d.child(field_block(
                                    "Last run",
                                    "routine-dialog-last-run",
                                    text,
                                    palette,
                                ))
                            })
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(4.0))
                                    .child(field_label("Instructions", palette))
                                    .child(
                                        div()
                                            .id("routine-dialog-prompt")
                                            .test_support()
                                            .text_size(px(tokens::FONT_SIZE_BASE))
                                            .line_height(px(tokens::LINE_HEIGHT_BASE))
                                            .text_color(rgb(palette.text_primary))
                                            .child(prompt_display),
                                    )
                                    .when(long_prompt, |d| {
                                        let expanded = self.expanded_prompt;
                                        d.child(
                                            div()
                                                .id("routine-dialog-prompt-toggle")
                                                .test_support()
                                                .role(Role::Button)
                                                .cursor_pointer()
                                                .text_size(px(tokens::FONT_SIZE_SM))
                                                .line_height(px(tokens::LINE_HEIGHT_SM))
                                                .text_color(rgba(palette.text_secondary))
                                                .hover(|s| s.text_color(rgb(palette.text_primary)))
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.expanded_prompt = !this.expanded_prompt;
                                                    cx.notify();
                                                }))
                                                .child(if expanded {
                                                    "Show less"
                                                } else {
                                                    "Show more"
                                                }),
                                        )
                                    }),
                            )
                            .child(runs_section(
                                self.runs.as_deref(),
                                self.history_error.as_deref(),
                                palette,
                                cx,
                            )),
                    )
                    .child(footer),
            )
    }
}

fn execution_text(run: &RoutineExecution) -> Option<String> {
    Some(match run {
        RoutineExecution::Idle => return None,
        RoutineExecution::Starting => "Starting…".into(),
        RoutineExecution::Active { stopping: true, .. } => "Stopping…".into(),
        RoutineExecution::Active { status, .. } => status.clone(),
        RoutineExecution::Finished(text) => text.clone(),
        RoutineExecution::Failed(error) => format!("Run failed: {error}"),
    })
}

fn field_label(label: &'static str, palette: Palette) -> impl IntoElement {
    div()
        .text_size(px(tokens::FONT_SIZE_XS))
        .line_height(px(tokens::LINE_HEIGHT_XS))
        .text_color(rgba(palette.text_tertiary))
        .child(label)
}

fn field_block(
    label: &'static str,
    id: &'static str,
    value: String,
    palette: Palette,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .child(field_label(label, palette))
        .child(
            div()
                .id(id)
                .test_support()
                .role(Role::Label)
                .aria_label(value.clone())
                .text_size(px(tokens::FONT_SIZE_BASE))
                .line_height(px(tokens::LINE_HEIGHT_BASE))
                .text_color(rgb(palette.text_primary))
                .child(value),
        )
}

fn runs_section(
    runs: Option<&[RoutineRunItem]>,
    error: Option<&str>,
    palette: Palette,
    cx: &mut Context<RoutineDialog>,
) -> impl IntoElement {
    let body = match runs {
        None if error.is_some() => div().into_any_element(),
        None => div()
            .id("routine-dialog-runs-loading")
            .test_support()
            .text_size(px(tokens::FONT_SIZE_SM))
            .line_height(px(tokens::LINE_HEIGHT_SM))
            .text_color(rgba(palette.text_tertiary))
            .child(LOADING_RUNS)
            .into_any_element(),
        Some([]) => div()
            .id("routine-dialog-no-runs")
            .test_support()
            .text_size(px(tokens::FONT_SIZE_SM))
            .line_height(px(tokens::LINE_HEIGHT_SM))
            .text_color(rgba(palette.text_quaternary))
            .child(NO_RUNS)
            .into_any_element(),
        Some(items) => div()
            .id("routine-dialog-runs-list")
            .max_h(px(140.0))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .children(items.iter().enumerate().map(|(index, run)| {
                let subtitle = if run.preview.is_empty() {
                    run.status.clone()
                } else {
                    format!("{} · {}", run.status, run.preview)
                };
                div()
                    .id(("routine-run-row", index))
                    .test_support()
                    .role(Role::ListItem)
                    .aria_label(format!("{}, {}", run.title, run.status))
                    .px(px(tokens::ROUTINE_ROW_PAD_X))
                    .py(px(tokens::ROUTINE_ROW_PAD_Y))
                    .rounded(px(tokens::RADIUS_MD))
                    .bg(rgba(palette.bg_secondary))
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(tokens::FONT_SIZE_SM))
                            .line_height(px(tokens::LINE_HEIGHT_SM))
                            .text_color(rgb(palette.text_primary))
                            .child(run.title.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(tokens::FONT_SIZE_XS))
                            .line_height(px(tokens::LINE_HEIGHT_XS))
                            .text_color(rgba(palette.text_secondary))
                            .child(subtitle),
                    )
            }))
            .into_any_element(),
    };

    div()
        .id("routine-dialog-runs")
        .test_support()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(field_label("Recent runs", palette))
                .child(
                    div()
                        .id("routine-dialog-refresh")
                        .test_support()
                        .role(Role::Button)
                        .aria_label("Refresh recent runs")
                        .cursor_pointer()
                        .text_size(px(tokens::FONT_SIZE_SM))
                        .text_color(rgb(palette.text_primary))
                        .child("Refresh")
                        .on_click(cx.listener(|this, _, window, cx| {
                            (this.handlers.action)(
                                &this.routine.id,
                                RoutineIntent::History,
                                window,
                                cx,
                            );
                            this.runs = None;
                            this.history_error = None;
                            cx.notify();
                        })),
                ),
        )
        .when_some(error, |d, error| {
            d.child(field_block(
                "History",
                "routine-history-error",
                error.to_owned(),
                palette,
            ))
        })
        .child(body)
}

fn dialog_footer(
    routine: &Routine,
    confirm_delete: bool,
    palette: Palette,
    entity: Entity<RoutineDialog>,
) -> impl IntoElement {
    let left = if confirm_delete {
        let confirm_entity = entity.clone();
        let cancel_entity = entity.clone();
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(tokens::DIALOG_BUTTON_GAP))
            .child(
                div()
                    .id("routine-dialog-delete-confirm")
                    .test_support()
                    .role(Role::Button)
                    .aria_label("Confirm delete routine")
                    .h(px(32.0))
                    .px(px(12.0))
                    .rounded_full()
                    .bg(rgb(palette.danger_primary))
                    .hover(|s| s.bg(rgb(palette.danger_primary_hover)))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .text_size(px(tokens::FONT_SIZE_SM))
                    .line_height(px(tokens::LINE_HEIGHT_SM))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(palette.text_on_primary))
                    .on_click(move |_, window, cx| {
                        confirm_entity.update(cx, |this, cx| this.confirm_and_delete(window, cx));
                    })
                    .child("Confirm delete"),
            )
            .child(
                div()
                    .id("routine-dialog-delete-cancel")
                    .test_support()
                    .role(Role::Button)
                    .aria_label("Cancel delete")
                    .h(px(32.0))
                    .px(px(10.0))
                    .rounded_full()
                    .bg(rgba(palette.bg_secondary))
                    .hover(|s| s.bg(rgba(palette.bg_secondary_hover)))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .text_size(px(tokens::FONT_SIZE_SM))
                    .line_height(px(tokens::LINE_HEIGHT_SM))
                    .text_color(rgb(palette.text_primary))
                    .on_click(move |_, _, cx| {
                        cancel_entity.update(cx, |this, cx| {
                            this.confirm_delete = false;
                            cx.notify();
                        });
                    })
                    .child("Cancel"),
            )
            .into_any_element()
    } else {
        let delete_entity = entity.clone();
        div()
            .id("routine-dialog-delete")
            .test_support()
            .role(Role::Button)
            .aria_label("Delete routine")
            .h(px(32.0))
            .px(px(10.0))
            .rounded_full()
            .hover(|s| s.bg(rgba(palette.danger_secondary)))
            .cursor_pointer()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.0))
            .text_size(px(tokens::FONT_SIZE_SM))
            .line_height(px(tokens::LINE_HEIGHT_SM))
            .text_color(rgb(palette.danger_text))
            .on_click(move |_, _, cx| {
                delete_entity.update(cx, |this, cx| {
                    this.confirm_delete = true;
                    cx.notify();
                });
            })
            .child(icon(
                Icon::Trash,
                tokens::ROUTINE_ICON_SIZE,
                tokens::ROUTINE_ICON_SIZE,
                rgb(palette.danger_text),
            ))
            .child("Delete")
            .into_any_element()
    };

    let run_entity = entity.clone();
    let toggle_entity = entity.clone();
    let edit_entity = entity;
    let enabled = routine.enabled;
    let toggle_label = if enabled { "Pause" } else { "Resume" };
    let (run_label, glyph) = match &routine.execution {
        RoutineExecution::Starting => ("Starting…", Icon::Play),
        RoutineExecution::Active { stopping: true, .. } => ("Stopping…", Icon::Close),
        RoutineExecution::Active { .. } => ("Stop", Icon::Close),
        _ => ("Run now", Icon::Play),
    };

    div()
        .pt(px(4.0))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(tokens::DIALOG_BUTTON_GAP))
        .child(left)
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(tokens::DIALOG_BUTTON_GAP))
                .child(pill_action_button(
                    "routine-dialog-run",
                    run_label,
                    glyph,
                    palette,
                    move |window, cx| {
                        run_entity.update(cx, |this, cx| this.run_now(window, cx));
                    },
                ))
                .child(pill_action_button(
                    "routine-dialog-toggle",
                    toggle_label,
                    if enabled { Icon::Pause } else { Icon::Play },
                    palette,
                    move |window, cx| {
                        toggle_entity.update(cx, |this, cx| this.toggle_enabled(window, cx));
                    },
                ))
                .child(pill_action_button(
                    "routine-dialog-edit",
                    "Edit",
                    Icon::Pencil,
                    palette,
                    move |window, cx| {
                        edit_entity.update(cx, |this, cx| this.edit(window, cx));
                    },
                )),
        )
}

fn pill_action_button(
    id: &'static str,
    label: &'static str,
    glyph: Icon,
    palette: Palette,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .test_support()
        .role(Role::Button)
        .aria_label(label)
        .h(px(32.0))
        .px(px(7.0))
        .rounded_full()
        .bg(rgba(palette.bg_secondary))
        .hover(|s| s.bg(rgba(palette.bg_secondary_hover)))
        .cursor_pointer()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(5.0))
        .text_size(px(tokens::FONT_SIZE_SM))
        .line_height(px(tokens::LINE_HEIGHT_SM))
        .text_color(rgb(palette.text_primary))
        .on_click(move |_, window, cx| on_click(window, cx))
        .child(icon(
            glyph,
            tokens::ROUTINE_ICON_SIZE,
            tokens::ROUTINE_ICON_SIZE,
            rgba(palette.icon_secondary),
        ))
        .child(label)
}

pub(crate) fn format_last_run(last_run: Option<&str>, last_status: Option<&str>) -> Option<String> {
    match (
        last_run.filter(|s| !s.is_empty()),
        last_status.filter(|s| !s.is_empty()),
    ) {
        (Some(run), Some(status)) => Some(format!("{run} ({status})")),
        (Some(run), None) => Some(run.to_owned()),
        (None, Some(status)) => Some(status.to_owned()),
        (None, None) => None,
    }
}
