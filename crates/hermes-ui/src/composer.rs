use std::rc::Rc;

use gpui_kit::{
    base::{
        RoleOverride,
        input::{InputAccessibility, InputBase, InputEditorStyle, InputEvent, TextareaState},
    },
    *,
};

use crate::sidebar::plus_glyph;
use crate::tokens::{self, Appearance, Palette};

pub type SendHandler = Box<dyn Fn(String, &mut Window, &mut App)>;
pub type InterruptHandler = Rc<dyn Fn(&mut Window, &mut App)>;

const ARROW_CENTER_X: f32 = 0.5;
const ARROW_SHAFT_TOP: f32 = 0.24;
const ARROW_SHAFT_BOTTOM: f32 = 0.78;
const ARROW_HEAD_Y: f32 = 0.48;
const ARROW_HEAD_LEFT: f32 = 0.26;
const ARROW_HEAD_RIGHT: f32 = 0.74;

pub struct Composer {
    input: Entity<TextareaState>,
    appearance: Appearance,
    running: bool,
    on_send: SendHandler,
    on_interrupt: Option<InterruptHandler>,
    _subscription: Subscription,
}

impl Composer {
    pub fn new(
        placeholder: impl Into<SharedString>,
        appearance: Appearance,
        on_send: impl Fn(String, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let placeholder = placeholder.into();
        let input = cx.new(|cx| {
            let mut state = TextareaState::new(window, cx)
                .placeholder(placeholder.clone())
                .auto_grow(tokens::COMPOSER_MIN_ROWS, tokens::COMPOSER_MAX_ROWS)
                .submit_on_enter(true);
            state.set_editor_style(editor_style(appearance));
            state.set_accessibility(
                InputAccessibility::new(Some(Role::TextInput))
                    .with_placeholder(Some(placeholder))
                    .with_value_exposed(true),
            );
            state
        });
        let subscription = cx.subscribe_in(
            &input,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { shift: false, .. } => this.submit(window, cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            },
        );
        Self {
            input,
            appearance,
            running: false,
            on_send: Box::new(on_send),
            on_interrupt: None,
            _subscription: subscription,
        }
    }

    pub fn set_appearance(&mut self, appearance: Appearance, cx: &mut Context<Self>) {
        if self.appearance == appearance {
            return;
        }
        self.appearance = appearance;
        self.input.update(cx, |state, cx| {
            state.set_editor_style(editor_style(appearance));
            cx.notify();
        });
        cx.notify();
    }

    pub fn set_running(&mut self, running: bool, cx: &mut Context<Self>) {
        if self.running == running {
            return;
        }
        self.running = running;
        cx.notify();
    }

    pub fn set_on_interrupt(&mut self, handler: InterruptHandler) {
        self.on_interrupt = Some(handler);
    }

    pub fn set_placeholder(
        &mut self,
        placeholder: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let placeholder = placeholder.into();
        self.input.update(cx, |state, cx| {
            state.set_placeholder(placeholder, window, cx);
        });
    }

    pub fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value().to_string();
        if text.trim().is_empty() {
            return;
        }
        self.input.update(cx, |state, cx| state.clean(window, cx));
        (self.on_send)(text, window, cx);
    }

    fn interrupt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(handler) = self.on_interrupt.clone() {
            handler(window, cx);
        }
    }
}

impl Render for Composer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = tokens::palette(self.appearance);
        let focus_handle = self.input.read(cx).focus_handle(cx);
        let focused = focus_handle.is_focused(window);
        let has_text = !self.input.read(cx).value().trim().is_empty();
        let show_stop = self.running && !has_text;
        let input_entity = self.input.clone();

        div()
            .w_full()
            .flex_shrink_0()
            .px(px(tokens::COMPOSER_INSET_X))
            .pt(px(tokens::COMPOSER_TOP_OFFSET))
            .pb(px(tokens::COMPOSER_BOTTOM_OFFSET))
            .child(
                div()
                    .id("composer")
                    .test_support()
                    .w_full()
                    .min_h(px(tokens::COMPOSER_MIN_HEIGHT))
                    .rounded(px(tokens::COMPOSER_RADIUS))
                    .px(px(tokens::COMPOSER_PAD_X))
                    .py(px(tokens::COMPOSER_PAD_Y))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(tokens::COMPOSER_GAP))
                    .bg(rgb(palette.composer_bg))
                    .border(px(tokens::SUBTLE_BORDER))
                    .border_color(rgba(palette.ink_10))
                    .shadow(tokens::composer_shadows())
                    .child(
                        div()
                            .id("composer-attach")
                            .test_support()
                            .w(px(tokens::COMPOSER_BUTTON_SIZE))
                            .h(px(tokens::COMPOSER_BUTTON_SIZE))
                            .rounded_full()
                            .flex_shrink_0()
                            .bg(rgba(palette.control_fill))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(plus_glyph(
                                px(tokens::COMPOSER_PLUS_SIZE),
                                rgba(palette.ink_60),
                            )),
                    )
                    .child(
                        InputBase::new("composer-input")
                            .semantic_owner(self.input.entity_id())
                            .role(RoleOverride::Presentational)
                            .focused(focused)
                            .flex_1()
                            .min_w_0()
                            .text_size(px(tokens::FONT_SIZE_BODY))
                            .line_height(px(tokens::LINE_HEIGHT_BODY))
                            .text_color(rgb(palette.ink))
                            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                                let handle = input_entity.read(cx).focus_handle(cx);
                                window.focus(&handle, cx);
                            })
                            .child(self.input.clone()),
                    )
                    .child(action_button(show_stop, palette, cx)),
            )
    }
}

fn action_button(show_stop: bool, palette: Palette, cx: &mut Context<Composer>) -> AnyElement {
    if show_stop {
        return div()
            .id("composer-stop")
            .test_support()
            .role(Role::Button)
            .aria_label("Stop")
            .w(px(tokens::COMPOSER_BUTTON_SIZE))
            .h(px(tokens::COMPOSER_BUTTON_SIZE))
            .rounded_full()
            .flex_shrink_0()
            .cursor_pointer()
            .bg(rgb(palette.ink_solid))
            .flex()
            .items_center()
            .justify_center()
            .on_click(cx.listener(|this, _, window, cx| this.interrupt(window, cx)))
            .child(
                div()
                    .w(px(tokens::COMPOSER_STOP_ICON_SIZE))
                    .h(px(tokens::COMPOSER_STOP_ICON_SIZE))
                    .rounded(px(tokens::COMPOSER_STOP_ICON_RADIUS))
                    .bg(rgb(palette.on_ink)),
            )
            .into_any_element();
    }

    div()
        .id("composer-send")
        .test_support()
        .role(Role::Button)
        .aria_label("Send message")
        .w(px(tokens::COMPOSER_BUTTON_SIZE))
        .h(px(tokens::COMPOSER_BUTTON_SIZE))
        .rounded_full()
        .flex_shrink_0()
        .cursor_pointer()
        .bg(rgb(palette.ink_solid))
        .flex()
        .items_center()
        .justify_center()
        .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx)))
        .child(send_arrow_glyph(
            px(tokens::COMPOSER_SEND_ICON_SIZE),
            rgb(palette.on_ink),
        ))
        .into_any_element()
}

fn editor_style(appearance: Appearance) -> InputEditorStyle {
    let palette = tokens::palette(appearance);
    InputEditorStyle {
        foreground: rgb(palette.ink).into(),
        muted_foreground: rgba(palette.ink_40).into(),
        background: rgb(palette.composer_bg).into(),
        border: rgba(palette.ink_10).into(),
        selection: rgba(palette.selection_bg).into(),
        caret: rgb(palette.ink).into(),
        ..Default::default()
    }
}

fn send_arrow_glyph(size: Pixels, color: Rgba) -> impl IntoElement {
    canvas(
        move |bounds, _, _| {
            let mut builder = PathBuilder::stroke(px(tokens::ICON_STROKE));
            let ox = bounds.origin.x;
            let oy = bounds.origin.y;
            let w: f32 = bounds.size.width.into();
            let h: f32 = bounds.size.height.into();
            let cx = ox + px(w * ARROW_CENTER_X);
            builder.move_to(point(cx, oy + px(h * ARROW_SHAFT_BOTTOM)));
            builder.line_to(point(cx, oy + px(h * ARROW_SHAFT_TOP)));
            builder.move_to(point(
                ox + px(w * ARROW_HEAD_LEFT),
                oy + px(h * ARROW_HEAD_Y),
            ));
            builder.line_to(point(cx, oy + px(h * ARROW_SHAFT_TOP)));
            builder.line_to(point(
                ox + px(w * ARROW_HEAD_RIGHT),
                oy + px(h * ARROW_HEAD_Y),
            ));
            builder.build().ok()
        },
        move |_, path, window, _| {
            if let Some(path) = path {
                window.paint_path(path, color);
            }
        },
    )
    .w(size)
    .h(size)
    .flex_shrink_0()
}
