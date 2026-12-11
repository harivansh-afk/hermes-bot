use std::rc::Rc;

use gpui_kit::{
    base::{
        RoleOverride,
        input::{InputAccessibility, InputBase, InputEditorStyle, InputEvent, TextareaState},
        motion::{Transition, TransitionState},
    },
    prelude::FluentBuilder as _,
    *,
};
use hermes_avatar::Color;

use crate::icon::{Icon, icon};
use crate::motion::{RoundButton, round_button};
use crate::tokens::{self, Appearance, BotAccent, Palette};

pub type SendHandler = Box<dyn Fn(String, &mut Window, &mut App)>;
pub type InterruptHandler = Rc<dyn Fn(&mut Window, &mut App)>;

pub struct Composer {
    input: Entity<TextareaState>,
    appearance: Appearance,
    bot_color: Color,
    model: String,
    running: bool,
    hovered: bool,
    height_motion: TransitionState<f32>,
    radius_motion: TransitionState<f32>,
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
            bot_color: Color::Blue,
            model: String::new(),
            running: false,
            hovered: false,
            height_motion: TransitionState::default(),
            radius_motion: TransitionState::default(),
            on_send: Box::new(on_send),
            on_interrupt: None,
            _subscription: subscription,
        }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        let handle = self.input.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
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

    pub fn set_bot_color(&mut self, color: Color, cx: &mut Context<Self>) {
        if self.bot_color == color {
            return;
        }
        self.bot_color = color;
        cx.notify();
    }

    pub fn set_model(&mut self, model: String, cx: &mut Context<Self>) {
        if self.model == model {
            return;
        }
        self.model = model;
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
            state.set_accessibility(
                InputAccessibility::new(Some(Role::TextInput))
                    .with_placeholder(Some(placeholder.clone()))
                    .with_value_exposed(true),
            );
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
        let accent = tokens::bot_accent(self.bot_color, self.appearance);
        let focus_handle = self.input.read(cx).focus_handle(cx);
        let focused = focus_handle.is_focused(window);
        let raw_value = self.input.read(cx).value().to_string();
        let expanded = !raw_value.is_empty();
        let has_text = !raw_value.trim().is_empty();
        let show_stop = self.running && !has_text;

        let target_height = if expanded {
            let lines = raw_value
                .split('\n')
                .count()
                .clamp(tokens::COMPOSER_MIN_ROWS, tokens::COMPOSER_MAX_ROWS);
            let text_h =
                (lines as f32 * tokens::LINE_HEIGHT_BASE).min(tokens::COMPOSER_MAX_TEXT_HEIGHT);
            tokens::COMPOSER_TEXT_TOP_PAD + text_h + tokens::COMPOSER_CONTROLS_HEIGHT
        } else {
            tokens::COMPOSER_COLLAPSED_HEIGHT
        };
        let target_radius = if expanded {
            tokens::RADIUS_BUBBLE
        } else {
            tokens::RADIUS_COMPOSER_COLLAPSED
        };

        let policy =
            Transition::new(tokens::DURATION_COMPOSER).easing(tokens::composer_spring_easing());
        let height_sample = self
            .height_motion
            .sample(target_height, policy.clone(), window, cx);
        let animated_height = height_sample.value;
        let animating_height = matches!(
            height_sample.status,
            gpui_kit::base::motion::MotionStatus::Delayed
                | gpui_kit::base::motion::MotionStatus::Running
        );
        let animated_radius = self
            .radius_motion
            .sample(target_radius, policy, window, cx)
            .value;

        let border_color = if focused || self.hovered {
            palette.border_primary
        } else {
            palette.border_secondary
        };

        let attach_btn = round_button(
            RoundButton {
                id: "composer-attach",
                label: "Attach".into(),
                size: tokens::COMPOSER_BUTTON_SIZE,
                bg: rgba(palette.bg_secondary).into(),
                hover_bg: rgba(palette.bg_secondary_hover).into(),
                border: None,
                shadows: Vec::new(),
                enabled: true,
            },
            icon(
                Icon::Plus,
                tokens::COMPOSER_PLUS_SIZE,
                tokens::COMPOSER_PLUS_SIZE,
                rgba(palette.icon_secondary),
            ),
            None,
            window,
            cx,
        );

        let entity = cx.entity();
        let trailing_btn = action_button(
            show_stop,
            has_text,
            palette,
            accent,
            entity.clone(),
            window,
            cx,
        );
        let model_label = short_model(&self.model);
        let input_entity = self.input.clone();
        let input_field = InputBase::new("composer-input")
            .semantic_owner(self.input.entity_id())
            .role(RoleOverride::Presentational)
            .focused(focused)
            .flex_1()
            .min_w_0()
            .max_h(px(tokens::COMPOSER_MAX_TEXT_HEIGHT))
            .text_size(px(tokens::FONT_SIZE_BASE))
            .line_height(px(tokens::LINE_HEIGHT_BASE))
            .text_color(rgb(palette.text_primary))
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                let handle = input_entity.read(cx).focus_handle(cx);
                window.focus(&handle, cx);
            })
            .child(self.input.clone());

        let trailing_controls = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(tokens::COMPOSER_GAP))
            .flex_shrink_0()
            .when(!model_label.is_empty(), |d| {
                d.child(
                    div()
                        .id("composer-model")
                        .test_support()
                        .role(Role::Label)
                        .aria_label(model_label.to_owned())
                        .whitespace_nowrap()
                        .text_size(px(tokens::FONT_SIZE_XS))
                        .line_height(px(tokens::LINE_HEIGHT_XS))
                        .text_color(rgba(palette.text_tertiary))
                        .child(model_label.to_owned()),
                )
            })
            .child(trailing_btn);

        let frame = div()
            .id("composer")
            .test_support()
            .w_full()
            .max_w(px(tokens::COMPOSER_MAX_WIDTH))
            .min_h(px(animated_height))
            .rounded(px(animated_radius))
            .bg(rgb(palette.bg_elevated))
            .border(px(tokens::BORDER_HAIRLINE))
            .border_color(rgba(border_color))
            .shadow(tokens::composer_shadows(palette))
            .on_hover(cx.listener(|this, &hovered, _, cx| {
                this.hovered = hovered;
                cx.notify();
            }));

        let frame = if expanded {
            frame
                .when(animating_height, |d| {
                    d.h(px(animated_height)).overflow_hidden()
                })
                .flex()
                .flex_col()
                .justify_between()
                .child(
                    div()
                        .id("composer-input-row")
                        .test_support()
                        .w_full()
                        .pt(px(tokens::COMPOSER_TEXT_TOP_PAD))
                        .px(px(tokens::COMPOSER_TEXT_PAD_X))
                        .flex()
                        .child(input_field),
                )
                .child(
                    div()
                        .id("composer-controls-row")
                        .test_support()
                        .w_full()
                        .h(px(tokens::COMPOSER_CONTROLS_HEIGHT))
                        .px(px(tokens::COMPOSER_PAD_X))
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(attach_btn)
                        .child(trailing_controls),
                )
        } else {
            frame
                .h(px(animated_height))
                .px(px(tokens::COMPOSER_PAD_X))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(tokens::COMPOSER_GAP))
                .child(attach_btn)
                .child(input_field)
                .child(trailing_controls)
        };

        div()
            .w_full()
            .flex_shrink_0()
            .px(px(tokens::COMPOSER_GUTTER))
            .pb(px(tokens::COMPOSER_BOTTOM_INSET))
            .flex()
            .flex_row()
            .justify_center()
            .child(frame)
    }
}

fn action_button(
    show_stop: bool,
    has_text: bool,
    palette: Palette,
    accent: BotAccent,
    entity: Entity<Composer>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    if show_stop {
        return round_button(
            RoundButton {
                id: "composer-stop",
                label: "Stop".into(),
                size: tokens::COMPOSER_BUTTON_SIZE,
                bg: rgb(palette.danger_primary).into(),
                hover_bg: rgb(palette.danger_primary_hover).into(),
                border: None,
                shadows: Vec::new(),
                enabled: true,
            },
            div()
                .w(px(tokens::COMPOSER_STOP_ICON_SIZE))
                .h(px(tokens::COMPOSER_STOP_ICON_SIZE))
                .rounded(px(tokens::COMPOSER_STOP_ICON_RADIUS))
                .bg(rgb(palette.text_on_primary)),
            Some(Box::new(move |window, cx| {
                entity.update(cx, |this, cx| this.interrupt(window, cx));
            })),
            window,
            cx,
        );
    }

    let (bg, hover_bg, glyph_color) = if has_text {
        (
            Hsla::from(rgb(accent.cta_bg)),
            Hsla::from(rgb(accent.cta_bg_hover)),
            rgb(palette.text_on_primary),
        )
    } else {
        (
            Hsla::from(rgba(accent.cta_bg_disabled)),
            Hsla::from(rgba(accent.cta_bg_disabled)),
            rgb(palette.text_on_primary),
        )
    };

    round_button(
        RoundButton {
            id: "composer-send",
            label: "Send message".into(),
            size: tokens::COMPOSER_BUTTON_SIZE,
            bg,
            hover_bg,
            border: None,
            shadows: Vec::new(),
            enabled: has_text,
        },
        icon(
            Icon::ArrowUp,
            tokens::COMPOSER_SEND_ICON_SIZE,
            tokens::COMPOSER_SEND_ICON_SIZE,
            glyph_color,
        ),
        Some(Box::new(move |window, cx| {
            entity.update(cx, |this, cx| this.submit(window, cx));
        })),
        window,
        cx,
    )
}

pub(crate) fn short_model(model: &str) -> &str {
    model
        .trim()
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or("")
        .trim()
}

fn editor_style(appearance: Appearance) -> InputEditorStyle {
    let palette = tokens::palette(appearance);
    InputEditorStyle {
        foreground: rgb(palette.text_primary).into(),
        muted_foreground: rgba(palette.text_quaternary).into(),
        background: transparent_black(),
        border: transparent_black(),
        selection: rgba(palette.accent_selection).into(),
        caret: rgb(palette.text_primary).into(),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::short_model;

    #[test]
    fn short_model_takes_last_path_segment() {
        assert_eq!(short_model("anthropic/claude-sonnet-4"), "claude-sonnet-4");
        assert_eq!(short_model("openrouter/openai/gpt-5"), "gpt-5");
        assert_eq!(short_model("fake-model"), "fake-model");
        assert_eq!(short_model("provider/model/"), "model");
        assert_eq!(short_model("  "), "");
    }
}
