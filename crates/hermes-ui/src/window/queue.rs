use std::rc::Rc;

use gpui_kit::{prelude::FluentBuilder as _, *};
use hermes_core::{QueueAction, QueueItem, QueueOp};

use super::{BotWindow, ConfirmSpec, Palette, px, tokens};
use crate::form::{ButtonKind, CardButton, card_button};

const HEIGHT: f32 = 38.0;
type QueueHandler = Rc<dyn Fn(QueueAction, &mut Window, &mut App)>;

fn button(op: &QueueOp) -> (&'static str, &'static str) {
    match op {
        QueueOp::Dismiss => ("queue-dismiss", "Dismiss"),
        QueueOp::Check => ("queue-check", "Check"),
        QueueOp::Retry => ("queue-retry", "Retry"),
        QueueOp::Replace(_) => ("queue-edit", "Edit"),
        QueueOp::Steer => ("queue-steer", "Steer"),
        QueueOp::CancelEvenIfStarted => ("queue-cancel", "Cancel…"),
        QueueOp::Resume => ("queue-resume", "Resume"),
    }
}

#[derive(Default)]
pub(super) struct QueueBar {
    items: Vec<QueueItem>,
    index: usize,
    send: Option<QueueHandler>,
}

impl QueueBar {
    pub(super) fn height(&self) -> f32 {
        let Some(item) = self.items.get(self.index) else {
            return 0.0;
        };
        if item.id.is_empty() && (item.status.contains('\n') || item.status.len() > 80) {
            return HEIGHT * 4.0;
        }
        HEIGHT
    }
}

impl BotWindow {
    pub fn set_on_queue(&mut self, send: QueueHandler) {
        self.queue.send = Some(send);
    }

    pub fn set_queue(&mut self, items: Vec<QueueItem>, cx: &mut Context<Self>) {
        if self.queue.items == items {
            return;
        }
        self.queue.index = 0;
        self.queue.items = items;
        cx.notify();
    }

    pub(super) fn queue_bar(
        &self,
        palette: Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let count = self.queue.items.len();
        let item = self.queue.items.get(self.queue.index)?;
        let height = px(self.queue.height());
        let mut bar = div()
            .id("prompt-queue")
            .flex()
            .items_center()
            .gap(px(4.0))
            .px(px(12.0))
            .h(height)
            .bg(rgb(palette.bg_pane))
            .text_color(rgb(palette.text_primary))
            .text_size(px(tokens::FONT_SIZE_XS))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .id("queue-feedback")
                    .when(item.id.is_empty(), |d| d.max_h(height).overflow_y_scroll())
                    .when(!item.id.is_empty(), |d| d.truncate())
                    .child(format!("{}  {}", item.status, item.text)),
            );
        for action in &item.actions {
            let (id, label) = button(&action.op);
            let action = action.clone();
            let on_click = Self::handler(cx, move |this, window, cx| {
                this.queue_click(action.clone(), window, cx)
            });
            bar = bar.child(card_button(
                CardButton {
                    id,
                    label,
                    palette,
                    enabled: true,
                    kind: ButtonKind::Quiet,
                    on_click,
                },
                window,
                cx,
            ));
        }
        if count > 1 {
            let on_click = Self::handler(cx, |this, _, cx| {
                let count = this.queue.items.len();
                if count > 0 {
                    this.queue.index = (this.queue.index + 1) % count;
                    cx.notify();
                }
            });
            bar = bar
                .child(format!("{}/{}", self.queue.index + 1, count))
                .child(card_button(
                    CardButton {
                        id: "queue-next",
                        label: "Next",
                        palette,
                        enabled: true,
                        kind: ButtonKind::Quiet,
                        on_click,
                    },
                    window,
                    cx,
                ));
        }
        Some(bar.into_any_element())
    }

    fn queue_click(&mut self, action: QueueAction, window: &mut Window, cx: &mut Context<Self>) {
        let Some(send) = self.queue.send.clone() else {
            return;
        };
        match &action.op {
            QueueOp::CancelEvenIfStarted => {
                self.confirm = Some(ConfirmSpec {
                    title: "Cancel this message?".into(),
                    body: "If the bot starts this message before Hermes receives your request, this will interrupt that turn.".into(),
                    confirm_label: "Cancel or interrupt",
                    danger: true,
                    on_confirm: Rc::new(move |window, cx| send(action.clone(), window, cx)),
                });
                cx.notify();
            }
            QueueOp::Replace(text) => {
                let target = action.clone();
                self.open_name_prompt(
                    "Edit and move to back of queue",
                    "Message",
                    text,
                    Rc::new(move |text, window, cx| {
                        send(
                            QueueAction {
                                op: QueueOp::Replace(text),
                                ..target.clone()
                            },
                            window,
                            cx,
                        );
                    }),
                    window,
                    cx,
                );
            }
            _ => send(action, window, cx),
        }
    }
}
