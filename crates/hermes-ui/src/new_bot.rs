use std::rc::Rc;

use gpui_kit::{
    base::input::{InputEvent, InputState},
    prelude::FluentBuilder as _,
    *,
};
use hermes_avatar::{Identity, still};
use hermes_core::Creation;

use crate::form::{
    ButtonKind, card, card_button, card_error, card_header, field_editor_style, labeled_field,
    text_field,
};
use crate::sidebar::ClickHandler;
use crate::tokens::{self, Appearance};

pub type CreateBotHandler = Rc<dyn Fn(&str, &str, &mut Window, &mut App)>;

const NAME_PLACEHOLDER: &str = "research";
const DESCRIPTION_PLACEHOLDER: &str = "What this Bot does";

struct Refusal {
    name: String,
    message: String,
}

pub(crate) struct NewBot {
    name: Entity<InputState>,
    description: Entity<InputState>,
    refusal: Option<Refusal>,
    pending: bool,
    appearance: Appearance,
    on_create: CreateBotHandler,
    on_close: ClickHandler,
    _subscriptions: [Subscription; 2],
}

impl NewBot {
    pub(crate) fn new(
        pending: bool,
        appearance: Appearance,
        on_create: CreateBotHandler,
        on_close: ClickHandler,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = text_field("Name", NAME_PLACEHOLDER, appearance, window, cx);
        let description = text_field(
            "Description",
            DESCRIPTION_PLACEHOLDER,
            appearance,
            window,
            cx,
        );
        let name_events = cx.subscribe_in(&name, window, Self::on_input_event);
        let description_events = cx.subscribe_in(&description, window, Self::on_input_event);
        let focus = name.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        Self {
            name,
            description,
            refusal: None,
            pending,
            appearance,
            on_create,
            on_close,
            _subscriptions: [name_events, description_events],
        }
    }

    pub(crate) fn set_creation(&mut self, creation: &Creation, cx: &mut Context<Self>) {
        self.pending = matches!(creation, Creation::Pending { .. });
        if let Creation::Failed { name, message } = creation {
            self.refusal = Some(Refusal {
                name: name.clone(),
                message: message.clone(),
            });
        }
        cx.notify();
    }

    pub(crate) fn set_appearance(&mut self, appearance: Appearance, cx: &mut Context<Self>) {
        self.appearance = appearance;
        for field in [&self.name, &self.description] {
            field.update(cx, |state, cx| {
                state.set_editor_style(field_editor_style(appearance));
                cx.notify();
            });
        }
        cx.notify();
    }

    fn on_input_event(
        &mut self,
        _: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::PressEnter { .. } => self.submit(window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        }
    }

    fn typed_name(&self, cx: &App) -> String {
        self.name.read(cx).value().trim().to_owned()
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.typed_name(cx);
        if name.is_empty() || self.pending {
            return;
        }
        let description = self.description.read(cx).value().trim().to_owned();
        (self.on_create)(&name, &description, window, cx);
    }
}

impl Render for NewBot {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = tokens::palette(self.appearance);
        let name = self.typed_name(cx);
        let refusal = self
            .refusal
            .as_ref()
            .filter(|refusal| refusal.name == name)
            .map(|refusal| refusal.message.clone());
        let entity = cx.entity();
        let submit = Rc::new(move |window: &mut Window, cx: &mut App| {
            entity.update(cx, |this, cx| this.submit(window, cx));
        });
        let close = self.on_close.clone();
        let dismiss = self.on_close.clone();
        let escape = self.on_close.clone();

        div()
            .id("new-bot")
            .test_support()
            .role(Role::Dialog)
            .aria_label("Create New Bot")
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(tokens::DIALOG_SCRIM))
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    escape(window, cx);
                }
            })
            .on_mouse_down(MouseButton::Left, move |_, window, cx| dismiss(window, cx))
            .child(
                card(palette)
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(card_header(
                        still(Identity::from_name(&name)),
                        "Create New Bot",
                        "Give it a name and a job.",
                        palette,
                    ))
                    .child(labeled_field(
                        "Name",
                        "new-bot-name",
                        &self.name,
                        palette,
                        window,
                        cx,
                    ))
                    .child(labeled_field(
                        "Description",
                        "new-bot-description",
                        &self.description,
                        palette,
                        window,
                        cx,
                    ))
                    .when_some(refusal, |d, message| {
                        d.child(card_error("new-bot-error", message, palette))
                    })
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(tokens::DIALOG_BUTTON_GAP))
                            .child(card_button(
                                "new-bot-cancel",
                                "Cancel",
                                ButtonKind::Quiet,
                                true,
                                palette,
                                close,
                            ))
                            .child(card_button(
                                "new-bot-create",
                                if self.pending { "Creating" } else { "Create" },
                                ButtonKind::Primary,
                                !name.is_empty() && !self.pending,
                                palette,
                                submit,
                            )),
                    ),
            )
    }
}
