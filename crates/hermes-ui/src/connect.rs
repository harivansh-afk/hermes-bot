use std::rc::Rc;

use gpui_kit::{
    base::input::{InputAccessibility, InputEvent, InputState},
    prelude::FluentBuilder as _,
    *,
};
use hermes_avatar::{Identity, still};

use crate::form::{
    ButtonKind, CardButton, card, card_button, card_error, card_header, field_editor_style,
    labeled_field, text_field,
};
use crate::tokens::{self, Appearance};
use crate::window::titlebar_drag;

pub type ConnectHandler = Box<dyn Fn(&str, &str, &mut Window, &mut App) -> Result<(), String>>;

const URL_PLACEHOLDER: &str = "ws://127.0.0.1:8642";
const TOKEN_PLACEHOLDER: &str = "Session token";

pub struct ConnectView {
    url: Entity<InputState>,
    token: Entity<InputState>,
    error: Option<String>,
    appearance: Appearance,
    on_connect: ConnectHandler,
    _subscriptions: [Subscription; 3],
}

impl ConnectView {
    pub fn new(
        on_connect: impl Fn(&str, &str, &mut Window, &mut App) -> Result<(), String> + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let appearance = Appearance::from(window.appearance());
        let url = text_field("Server URL", URL_PLACEHOLDER, appearance, window, cx);
        let url_focus = url.read(cx).focus_handle(cx);
        window.focus(&url_focus, cx);
        let token = cx.new(|cx| {
            let mut state = InputState::new(window, cx)
                .masked(true)
                .placeholder(TOKEN_PLACEHOLDER);
            state.set_editor_style(field_editor_style(appearance));
            state.set_accessibility(
                InputAccessibility::new(Some(Role::PasswordInput))
                    .with_label(Some("Session token".into()))
                    .with_placeholder(Some(TOKEN_PLACEHOLDER.into()))
                    .with_value_exposed(false),
            );
            state
        });
        let url_sub = cx.subscribe_in(&url, window, Self::on_input_event);
        let token_sub = cx.subscribe_in(&token, window, Self::on_input_event);
        let appearance_sub = cx.observe_window_appearance(window, |this, window, cx| {
            this.set_appearance(window.appearance().into(), cx);
        });

        Self {
            url,
            token,
            error: None,
            appearance,
            on_connect: Box::new(on_connect),
            _subscriptions: [url_sub, token_sub, appearance_sub],
        }
    }

    pub fn set_appearance(&mut self, appearance: Appearance, cx: &mut Context<Self>) {
        if self.appearance == appearance {
            return;
        }
        self.appearance = appearance;
        let style = field_editor_style(appearance);
        self.url.update(cx, |state, cx| {
            state.set_editor_style(style.clone());
            cx.notify();
        });
        self.token.update(cx, |state, cx| {
            state.set_editor_style(style);
            cx.notify();
        });
        cx.notify();
    }

    fn on_input_event(
        &mut self,
        source: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::PressEnter { .. }
                if *source == self.url && self.token.read(cx).value().trim().is_empty() =>
            {
                let handle = self.token.read(cx).focus_handle(cx);
                window.focus(&handle, cx);
            }
            InputEvent::PressEnter { .. } => self.submit(window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        }
    }

    fn can_submit(&self, cx: &App) -> bool {
        !self.url.read(cx).value().trim().is_empty()
            && !self.token.read(cx).value().trim().is_empty()
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let url = self.url.read(cx).value().trim().to_owned();
        let token = self.token.read(cx).value().trim().to_owned();
        if url.is_empty() || token.is_empty() {
            return;
        }
        self.error = (self.on_connect)(&url, &token, window, cx).err();
        cx.notify();
    }
}

impl Render for ConnectView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = tokens::palette(self.appearance);
        let entity = cx.entity();
        let submit = Rc::new(move |window: &mut Window, cx: &mut App| {
            entity.update(cx, |this, cx| this.submit(window, cx));
        });
        let can_submit = self.can_submit(cx);
        let connect_btn = card_button(
            CardButton {
                id: "connect-submit",
                label: "Connect",
                kind: ButtonKind::Primary,
                enabled: can_submit,
                palette,
                on_click: submit,
            },
            window,
            cx,
        );

        titlebar_drag(div().id("connect-view"), window, cx)
            .test_support()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(palette.bg_pane))
            .text_color(rgb(palette.text_primary))
            .child(
                card(palette)
                    .child(card_header(
                        still(Identity::from_name("hermes")),
                        "Connect to Hermes",
                        "Enter your server URL and session token.",
                        palette,
                    ))
                    .child(labeled_field(
                        "Server URL",
                        "connect-url",
                        &self.url,
                        palette,
                        window,
                        cx,
                    ))
                    .child(labeled_field(
                        "Session token",
                        "connect-token",
                        &self.token,
                        palette,
                        window,
                        cx,
                    ))
                    .when_some(self.error.clone(), |d, message| {
                        d.child(card_error("connect-error", message, palette))
                    })
                    .child(div().flex().child(connect_btn)),
            )
    }
}
