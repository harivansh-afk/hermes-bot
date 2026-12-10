use gpui_kit::{
    base::{
        RoleOverride,
        input::{InputAccessibility, InputBase, InputEditorStyle, InputEvent, InputState},
    },
    prelude::FluentBuilder as _,
    *,
};
use hermes_avatar::{Identity, still};

use crate::avatar::Avatar;
use crate::tokens::{self, Appearance, Palette};

pub type ConnectHandler = Box<dyn Fn(String, String, &mut Window, &mut App)>;

const URL_PLACEHOLDER: &str = "ws://127.0.0.1:8642";
const TOKEN_PLACEHOLDER: &str = "Session token";

pub struct ConnectView {
    url: Entity<InputState>,
    token: Entity<InputState>,
    error: Option<String>,
    appearance: Appearance,
    on_connect: ConnectHandler,
    _subscriptions: [Subscription; 2],
}

impl ConnectView {
    pub fn new(
        error: Option<String>,
        on_connect: impl Fn(String, String, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let appearance = Appearance::Light;
        let url = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder(URL_PLACEHOLDER);
            state.set_editor_style(field_editor_style(appearance));
            state.set_accessibility(
                InputAccessibility::new(Some(Role::TextInput))
                    .with_label(Some("Server URL".into()))
                    .with_placeholder(Some(URL_PLACEHOLDER.into()))
                    .with_value_exposed(true),
            );
            state
        });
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

        Self {
            url,
            token,
            error,
            appearance,
            on_connect: Box::new(on_connect),
            _subscriptions: [url_sub, token_sub],
        }
    }

    pub fn set_error(&mut self, error: Option<String>, cx: &mut Context<Self>) {
        if self.error == error {
            return;
        }
        self.error = error;
        cx.notify();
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
        (self.on_connect)(url, token, window, cx);
    }
}

impl Render for ConnectView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = tokens::palette(self.appearance);
        let ready = self.can_submit(cx);
        let pose = still(Identity::from_name("hermes"));

        div()
            .id("connect-view")
            .test_support()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(palette.panel))
            .text_color(rgb(palette.ink))
            .child(
                div()
                    .w(px(tokens::CONNECT_CARD_WIDTH))
                    .p(px(tokens::CONNECT_CARD_PAD))
                    .rounded(px(tokens::WINDOW_RADIUS))
                    .bg(rgb(palette.sidebar))
                    .border(px(tokens::SUBTLE_BORDER))
                    .border_color(rgba(palette.ink_15))
                    .flex()
                    .flex_col()
                    .gap(px(tokens::CONNECT_CARD_GAP))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(tokens::CONNECT_HEADER_GAP))
                            .child(Avatar::new(pose, px(tokens::CONNECT_AVATAR_SIZE)))
                            .child(
                                div()
                                    .text_size(px(tokens::FONT_SIZE_TITLE))
                                    .line_height(px(tokens::LINE_HEIGHT_TITLE))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(palette.ink))
                                    .child("Connect to Hermes"),
                            )
                            .child(
                                div()
                                    .text_size(px(tokens::FONT_SIZE_SUB))
                                    .line_height(px(tokens::LINE_HEIGHT_SUB))
                                    .text_color(rgba(palette.ink_60))
                                    .child("Enter your server URL and session token."),
                            ),
                    )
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
                        d.child(
                            div()
                                .id("connect-error")
                                .test_support()
                                .role(Role::Status)
                                .aria_label(message.clone())
                                .text_size(px(tokens::FONT_SIZE_SUB))
                                .line_height(px(tokens::LINE_HEIGHT_SUB))
                                .text_color(rgb(palette.danger))
                                .child(message),
                        )
                    })
                    .child(
                        div()
                            .id("connect-submit")
                            .test_support()
                            .role(Role::Button)
                            .aria_label("Connect")
                            .w_full()
                            .h(px(tokens::CONNECT_BUTTON_HEIGHT))
                            .rounded(px(tokens::SEARCH_RADIUS))
                            .bg(rgb(palette.ink_solid))
                            .text_color(rgb(palette.on_ink))
                            .text_size(px(tokens::FONT_SIZE_BODY))
                            .line_height(px(tokens::LINE_HEIGHT_BODY))
                            .font_weight(FontWeight::MEDIUM)
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(ready, |d| d.cursor_pointer())
                            .when(!ready, |d| d.opacity(tokens::DISABLED_OPACITY))
                            .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx)))
                            .child("Connect"),
                    ),
            )
    }
}

fn labeled_field(
    label: &str,
    id: &'static str,
    state: &Entity<InputState>,
    palette: Palette,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    let focused = state.read(cx).focus_handle(cx).is_focused(window);
    let input_entity = state.clone();

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(tokens::CONNECT_FIELD_GAP))
        .child(
            div()
                .text_size(px(tokens::FONT_SIZE_META))
                .line_height(px(tokens::LINE_HEIGHT_META))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgba(palette.ink_60))
                .child(label.to_owned()),
        )
        .child(
            InputBase::new(id)
                .semantic_owner(state.entity_id())
                .role(RoleOverride::Presentational)
                .focused(focused)
                .flex()
                .items_center()
                .w_full()
                .h(px(tokens::CONNECT_FIELD_HEIGHT))
                .px(px(tokens::CONNECT_FIELD_PAD_X))
                .rounded(px(tokens::SEARCH_RADIUS))
                .bg(rgba(palette.control_fill))
                .border(px(tokens::SUBTLE_BORDER))
                .border_color(rgba(palette.ink_10))
                .text_size(px(tokens::FONT_SIZE_BODY))
                .line_height(px(tokens::LINE_HEIGHT_BODY))
                .text_color(rgb(palette.ink))
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    let handle = input_entity.read(cx).focus_handle(cx);
                    window.focus(&handle, cx);
                })
                .child(state.clone()),
        )
}

fn field_editor_style(appearance: Appearance) -> InputEditorStyle {
    let palette = tokens::palette(appearance);
    InputEditorStyle {
        foreground: rgb(palette.ink).into(),
        muted_foreground: rgba(palette.ink_40).into(),
        background: rgba(palette.control_fill).into(),
        border: rgba(palette.ink_10).into(),
        selection: rgba(palette.selection_bg).into(),
        caret: rgb(palette.ink).into(),
        ..Default::default()
    }
}
