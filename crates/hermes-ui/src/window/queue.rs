use std::rc::Rc;

use gpui_kit::{prelude::FluentBuilder as _, *};
use hermes_core::{QueueAction, QueueItem, QueueOp};

use super::{BotWindow, ConfirmSpec, Palette, px, tokens};
use crate::sidebar::ClickHandler;

const HEIGHT: f32 = 40.0;
type QueueHandler = Rc<dyn Fn(QueueAction, &mut Window, &mut App)>;

fn action_label(op: &QueueOp) -> (&'static str, &'static str) {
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

fn button(
    id: &'static str,
    label: String,
    palette: Palette,
    click: ClickHandler,
) -> impl IntoElement {
    div()
        .id(id)
        .test_support()
        .role(Role::Button)
        .aria_label(label.clone())
        .flex_shrink_0()
        .px(px(7.0))
        .h(px(26.0))
        .flex()
        .items_center()
        .rounded_full()
        .cursor_pointer()
        .hover(move |s| s.bg(rgba(palette.bg_secondary_hover)))
        .on_click(move |_, window, cx| click(window, cx))
        .child(label)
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
        self.queue.index = self
            .queue
            .items
            .get(self.queue.index)
            .filter(|current| !current.id.is_empty())
            .and_then(|current| items.iter().position(|item| item.id == current.id))
            .unwrap_or(0);
        self.queue.items = items;
        cx.notify();
    }

    pub(super) fn queue_bar(&self, palette: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let count = self.queue.items.len();
        let item = self.queue.items.get(self.queue.index)?;
        let height = px(self.queue.height());
        let mut bar = div()
            .id("prompt-queue")
            .test_support()
            .w_full()
            .max_w(px(tokens::CHAT_COLUMN_MAX_WIDTH))
            .flex()
            .items_center()
            .gap(px(2.0))
            .pl(px(14.0))
            .pr(px(5.0))
            .h(height - px(6.0))
            .rounded(px(14.0))
            .bg(rgb(palette.bg_elevated))
            .text_color(rgb(palette.text_primary))
            .text_size(px(tokens::FONT_SIZE_SM))
            .when(!item.id.is_empty(), |d| {
                d.child(
                    div()
                        .flex_shrink_0()
                        .mr(px(6.0))
                        .text_color(rgba(palette.text_secondary))
                        .child(item.status.clone()),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .id("queue-feedback")
                    .test_support()
                    .when(item.id.is_empty(), |d| {
                        d.max_h(height - px(6.0)).overflow_y_scroll()
                    })
                    .when(!item.id.is_empty(), |d| d.truncate())
                    .child(if item.id.is_empty() {
                        item.status.clone()
                    } else {
                        item.text.replace(['\r', '\n'], " ")
                    }),
            );
        for action in &item.actions {
            let (id, label) = action_label(&action.op);
            let action = action.clone();
            let on_click = Self::handler(cx, move |this, window, cx| {
                this.queue_click(action.clone(), window, cx)
            });
            bar = bar.child(button(id, label.into(), palette, on_click));
        }
        if count > 1 {
            let on_click = Self::handler(cx, |this, _, cx| {
                let count = this.queue.items.len();
                if count > 0 {
                    this.queue.index = (this.queue.index + 1) % count;
                    cx.notify();
                }
            });
            bar = bar.child(button(
                "queue-next",
                format!("{}/{} ›", self.queue.index + 1, count),
                palette,
                on_click,
            ));
        }
        Some(
            div()
                .w_full()
                .px(px(tokens::CHAT_COLUMN_MARGIN))
                .h(height)
                .flex()
                .justify_center()
                .child(bar)
                .into_any_element(),
        )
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
