use gpui_kit::{
    base::motion::{Easing, Transition, transition},
    prelude::FluentBuilder as _,
    *,
};

use crate::tokens;
use crate::tokens::px;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowPrefs {
    pub sidebar_width: f32,
    pub sidebar_compact: bool,
    pub details_width: f32,
}

impl Default for WindowPrefs {
    fn default() -> Self {
        Self {
            sidebar_width: tokens::SIDEBAR_DEFAULT_WIDTH,
            sidebar_compact: false,
            details_width: tokens::DETAILS_DEFAULT_WIDTH,
        }
    }
}

impl WindowPrefs {
    pub fn clamped(mut self) -> Self {
        self.sidebar_width = self
            .sidebar_width
            .clamp(tokens::SIDEBAR_MIN_WIDTH, tokens::SIDEBAR_MAX_WIDTH);
        self.details_width = self.details_width.max(tokens::DETAILS_MIN_WIDTH);
        self
    }
}

#[derive(Default, Clone, Copy)]
struct ButtonState {
    hovered: bool,
    pressed: bool,
}

pub(crate) struct RoundButton {
    pub id: &'static str,
    pub label: SharedString,
    pub size: f32,
    pub bg: Hsla,
    pub hover_bg: Hsla,
    pub border: Option<Hsla>,
    pub shadows: Vec<BoxShadow>,
    pub enabled: bool,
}

pub(crate) type ButtonClick = Box<dyn Fn(&mut Window, &mut App)>;

pub(crate) fn round_button(
    spec: RoundButton,
    child: impl IntoElement + 'static,
    on_click: Option<ButtonClick>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let state = window.use_keyed_state(
        SharedString::from(format!("{}-btn-state", spec.id)),
        cx,
        |_, _| ButtonState::default(),
    );
    let snap = *state.read(cx);
    let target_bg = if spec.enabled && snap.hovered {
        spec.hover_bg
    } else {
        spec.bg
    };
    let bg_key = SharedString::from(format!("{}-bg-{:.3}-{:.3}", spec.id, spec.bg.l, spec.bg.h));
    let bg = transition(
        bg_key,
        target_bg,
        Transition::new(tokens::DURATION_BUTTON_COLOR).easing(Easing::EaseOut),
        window,
        cx,
    );
    let scale = if spec.enabled && snap.pressed && !cx.reduce_motion() {
        tokens::BUTTON_PRESS_SCALE
    } else {
        1.0
    };
    let inner_size = spec.size * scale;

    let hover_state = state.clone();
    let down_state = state.clone();
    let up_state = state.clone();
    let out_state = state.clone();
    let move_state = state;

    div()
        .id(spec.id)
        .test_support()
        .role(Role::Button)
        .aria_label(spec.label)
        .w(px(spec.size))
        .h(px(spec.size))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .when(spec.enabled, |d| {
            d.cursor_pointer()
                .on_hover(move |&hovered, _, cx| {
                    hover_state.update(cx, |s, cx| {
                        s.hovered = hovered;
                        if !hovered {
                            s.pressed = false;
                        }
                        cx.notify();
                    });
                })
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    window.prevent_default();
                    down_state.update(cx, |s, cx| {
                        s.pressed = true;
                        cx.notify();
                    });
                })
                .on_mouse_up(MouseButton::Left, move |_, _, cx| {
                    up_state.update(cx, |s, cx| {
                        s.pressed = false;
                        cx.notify();
                    });
                })
                .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
                    out_state.update(cx, |s, cx| {
                        s.pressed = false;
                        cx.notify();
                    });
                })
                .on_mouse_move(move |event: &MouseMoveEvent, _, cx| {
                    if event.pressed_button.is_none() && move_state.read(cx).pressed {
                        move_state.update(cx, |s, cx| {
                            s.pressed = false;
                            cx.notify();
                        });
                    }
                })
        })
        .when_some(on_click.filter(|_| spec.enabled), |d, handler| {
            d.on_click(move |_, window, cx| handler(window, cx))
        })
        .child(
            div()
                .id(SharedString::from(format!("{}-surface", spec.id)))
                .test_support()
                .w(px(inner_size))
                .h(px(inner_size))
                .rounded_full()
                .bg(bg)
                .when_some(spec.border, |d, color| {
                    d.border(px(tokens::BORDER_CONTROL)).border_color(color)
                })
                .when(!spec.shadows.is_empty(), |d| d.shadow(spec.shadows))
                .flex()
                .items_center()
                .justify_center()
                .child(child),
        )
        .into_any_element()
}
