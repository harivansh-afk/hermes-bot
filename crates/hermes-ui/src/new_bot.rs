use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::{
    base::{
        RoleOverride,
        input::{InputAccessibility, InputBase, InputEvent, InputState},
        motion::{MotionStatus, Transition, TransitionState},
    },
    prelude::FluentBuilder as _,
    *,
};
use hermes_avatar::{AvatarRig, Color, Look, Poke, Shape, State};
use hermes_core::Creation;

use crate::avatar::Avatar;
use crate::avatar_editor::{
    PickColorHandler, PickShapeHandler, color_picker_grid, shape_picker_grid,
};
use crate::form::{ButtonKind, CardButton, card_button, card_error, field_editor_style};
use crate::icon::{Icon, icon};
use crate::sidebar::{BotLook, ClickHandler};
use crate::tokens::px;
use crate::tokens::{self, Appearance, Palette};

pub type CreateBotHandler = Rc<dyn Fn(&str, &str, &mut Window, &mut App)>;
pub type CreateBotWithLookHandler = Rc<dyn Fn(&str, &str, BotLook, &mut Window, &mut App)>;

const NAME_PLACEHOLDER: &str = "Name your Bot";
const DEFAULT_SEED_NAME: &str = "new-bot";

struct Refusal {
    name: String,
    message: String,
}

pub(crate) struct NewBot {
    name: Entity<InputState>,
    look: Look,
    custom_shape: bool,
    custom_color: bool,
    rig: Rc<RefCell<AvatarRig>>,
    preview: AnyView,
    refusal: Option<Refusal>,
    pending: bool,
    open: bool,
    motion: TransitionState<f32>,
    appearance: Appearance,
    on_create: Option<CreateBotHandler>,
    on_create_with_look: Option<CreateBotWithLookHandler>,
    on_close: ClickHandler,
    on_exited: ClickHandler,
    _subscription: Subscription,
}

pub(crate) struct NewBotConfig {
    pub pending: bool,
    pub appearance: Appearance,
    pub on_create: Option<CreateBotHandler>,
    pub on_create_with_look: Option<CreateBotWithLookHandler>,
    pub on_close: ClickHandler,
    pub on_exited: ClickHandler,
}

impl NewBot {
    pub(crate) fn new(config: NewBotConfig, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let NewBotConfig {
            pending,
            appearance,
            on_create,
            on_create_with_look,
            on_close,
            on_exited,
        } = config;
        let name = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_editor_style(field_editor_style(appearance));
            state.set_accessibility(
                InputAccessibility::new(Some(Role::TextInput))
                    .with_label(Some("Name".into()))
                    .with_placeholder(Some(NAME_PLACEHOLDER.into()))
                    .with_value_exposed(true),
            );
            state
        });
        let name_events = cx.subscribe_in(&name, window, Self::on_input_event);
        let focus = name.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        let motion = TransitionState::default();
        let _ = motion.sample(0.0, Transition::new(std::time::Duration::ZERO), window, cx);
        let look = Look::from_id(DEFAULT_SEED_NAME);
        let rig = Rc::new(RefCell::new(AvatarRig::new(
            look.into_identity(DEFAULT_SEED_NAME),
        )));
        let preview = Avatar::animated(
            rig.clone(),
            px(tokens::NEW_BOT_PREVIEW_SIZE),
            appearance,
            cx,
        );
        Self {
            name,
            look,
            custom_shape: false,
            custom_color: false,
            rig,
            preview,
            refusal: None,
            pending,
            open: true,
            motion,
            appearance,
            on_create,
            on_create_with_look,
            on_close,
            on_exited,
            _subscription: name_events,
        }
    }

    pub(crate) fn begin_close(&mut self, cx: &mut Context<Self>) {
        if !self.open {
            return;
        }
        self.open = false;
        cx.notify();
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
        self.name.update(cx, |state, cx| {
            state.set_editor_style(field_editor_style(appearance));
            cx.notify();
        });
        self.rebuild_preview(cx);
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
            InputEvent::Change => {
                self.react_to_typing(cx);
                cx.notify();
            }
            _ => {}
        }
    }

    fn react_to_typing(&mut self, cx: &mut Context<Self>) {
        let name = self.typed_name(cx);
        let seed = if name.is_empty() {
            DEFAULT_SEED_NAME
        } else {
            name.as_str()
        };
        let derived = Look::from_id(seed);
        if !self.custom_shape {
            self.look.shape = derived.shape;
        }
        if !self.custom_color {
            self.look.color = derived.color;
        }
        {
            let mut rig = self.rig.borrow_mut();
            rig.set_identity(self.look.into_identity(seed));
            rig.set_state(if name.is_empty() {
                State::Idle
            } else {
                State::Listening
            });
            rig.trigger_poke(Poke::Nod);
        }
        self.rebuild_preview(cx);
    }

    fn pick_shape(&mut self, shape: Shape, cx: &mut Context<Self>) {
        self.look.shape = shape;
        self.custom_shape = true;
        self.sync_preview(Poke::Bounce, cx);
    }

    fn pick_color(&mut self, color: Color, cx: &mut Context<Self>) {
        self.look.color = color;
        self.custom_color = true;
        self.sync_preview(Poke::Nod, cx);
    }

    fn poke_preview(&mut self, cx: &mut Context<Self>) {
        self.sync_preview(Poke::Spin, cx);
    }

    fn sync_preview(&mut self, poke: Poke, cx: &mut Context<Self>) {
        let name = self.typed_name(cx);
        let seed = if name.is_empty() {
            DEFAULT_SEED_NAME
        } else {
            name.as_str()
        };
        {
            let mut rig = self.rig.borrow_mut();
            rig.set_identity(self.look.into_identity(seed));
            rig.trigger_poke(poke);
        }
        self.rebuild_preview(cx);
        cx.notify();
    }

    fn rebuild_preview(&mut self, cx: &mut Context<Self>) {
        self.preview = Avatar::animated(
            self.rig.clone(),
            px(tokens::NEW_BOT_PREVIEW_SIZE),
            self.appearance,
            cx,
        );
    }

    fn typed_name(&self, cx: &App) -> String {
        self.name.read(cx).value().trim().to_owned()
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.typed_name(cx);
        if name.is_empty() || self.pending || !self.open {
            return;
        }
        if let Some(handler) = self.on_create_with_look.clone() {
            handler(&name, "", self.look.into(), window, cx);
        } else if let Some(handler) = self.on_create.clone() {
            handler(&name, "", window, cx);
        }
    }
}

impl Render for NewBot {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let policy = if self.open {
            Transition::new(tokens::DURATION_DIALOG_IN).easing(tokens::EASE_DECEL)
        } else {
            Transition::new(tokens::DURATION_DIALOG_OUT).easing(tokens::EASE_EXIT)
        };
        let target = if self.open { 1.0 } else { 0.0 };
        let sample = self.motion.sample(target, policy, window, cx);
        let progress = sample.value.clamp(0.0, 1.0);
        if !self.open && sample.status == MotionStatus::Finished {
            let on_exited = self.on_exited.clone();
            window.defer(cx, move |window, cx| on_exited(window, cx));
            return div().into_any_element();
        }
        let scale = if cx.reduce_motion() {
            1.0
        } else {
            tokens::DIALOG_CLOSED_SCALE + (1.0 - tokens::DIALOG_CLOSED_SCALE) * progress
        };
        let palette = tokens::palette(self.appearance);
        let name = self.typed_name(cx);
        let refusal = self
            .refusal
            .as_ref()
            .filter(|refusal| refusal.name == name)
            .map(|refusal| refusal.message.clone());

        let entity = cx.entity();
        let submit = Rc::new({
            let entity = entity.clone();
            move |window: &mut Window, cx: &mut App| {
                entity.update(cx, |this, cx| this.submit(window, cx));
            }
        });
        let on_shape: PickShapeHandler = Rc::new({
            let entity = entity.clone();
            move |shape, _, cx| entity.update(cx, |this, cx| this.pick_shape(shape, cx))
        });
        let on_color: PickColorHandler = Rc::new({
            let entity = entity.clone();
            move |color, _, cx| entity.update(cx, |this, cx| this.pick_color(color, cx))
        });
        let on_poke = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            entity.update(cx, |this, cx| this.poke_preview(cx));
        };

        let close = self.on_close.clone();
        let close_x = self.on_close.clone();
        let dismiss = self.on_close.clone();
        let escape = self.on_close.clone();
        let cancel_btn = card_button(
            CardButton {
                id: "new-bot-cancel",
                label: "Cancel",
                kind: ButtonKind::Quiet,
                enabled: true,
                palette,
                on_click: close,
            },
            window,
            cx,
        );
        let create_btn = card_button(
            CardButton {
                id: "new-bot-create",
                label: if self.pending { "Creating" } else { "Create" },
                kind: ButtonKind::Primary,
                enabled: !name.is_empty() && !self.pending,
                palette,
                on_click: submit,
            },
            window,
            cx,
        );

        let header = div()
            .h(px(tokens::DIALOG_HEADER_HEIGHT))
            .pl(px(tokens::DIALOG_PAD_X))
            .pr(px(tokens::NEW_BOT_CLOSE_INSET))
            .flex_shrink_0()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_size(px(tokens::FONT_SIZE_LG))
                    .line_height(px(tokens::LINE_HEIGHT_LG))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(palette.text_primary))
                    .child("Create new Bot"),
            )
            .child(
                div()
                    .id("new-bot-close")
                    .test_support()
                    .role(Role::Button)
                    .aria_label("Close")
                    .size(px(tokens::DIALOG_CLOSE_SIZE))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(rgba(palette.bg_hover)))
                    .on_click(move |_, window, cx| close_x(window, cx))
                    .child(icon(
                        Icon::Close,
                        tokens::CLOSE_ICON_SIZE,
                        tokens::CLOSE_ICON_SIZE,
                        rgba(palette.icon_secondary),
                    )),
            );

        let body = div()
            .id("new-bot-body")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .border_t(px(tokens::BORDER_CONTROL))
            .border_b(px(tokens::BORDER_CONTROL))
            .border_color(rgba(palette.border_tertiary))
            .pt(px(tokens::NEW_BOT_BODY_PAD_TOP))
            .pb(px(tokens::NEW_BOT_BODY_PAD_BOTTOM))
            .px(px(tokens::DIALOG_PAD_X))
            .flex()
            .flex_col()
            .items_center()
            .child(
                div()
                    .id("new-bot-preview")
                    .test_support()
                    .role(Role::Button)
                    .aria_label("Bot avatar preview")
                    .size(px(tokens::NEW_BOT_PREVIEW_SIZE))
                    .flex_shrink_0()
                    .cursor_pointer()
                    .on_click(on_poke)
                    .child(self.preview.clone()),
            )
            .child(
                div()
                    .relative()
                    .w_full()
                    .mt(px(tokens::NEW_BOT_FIELD_GAP))
                    .child(dialog_input(
                        "new-bot-name",
                        &self.name,
                        palette,
                        window,
                        cx,
                    ))
                    .when(name.is_empty(), |d| {
                        d.child(
                            div()
                                .absolute()
                                .inset_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(tokens::FONT_SIZE_BASE))
                                .line_height(px(tokens::LINE_HEIGHT_BASE))
                                .text_color(rgba(palette.text_tertiary))
                                .child(NAME_PLACEHOLDER),
                        )
                    }),
            )
            .child(shape_picker_grid(
                "new-bot",
                self.look,
                self.appearance,
                palette,
                on_shape,
            ))
            .child(
                div()
                    .w_full()
                    .mt(px(tokens::NEW_BOT_COLORS_GAP))
                    .child(color_picker_grid(
                        "new-bot",
                        self.look.color,
                        self.appearance,
                        palette,
                        on_color,
                    )),
            )
            .when_some(refusal, |d, message| {
                d.child(
                    div()
                        .w_full()
                        .mt(px(tokens::NEW_BOT_ERROR_GAP))
                        .child(card_error("new-bot-error", message, palette)),
                )
            });

        let footer = div()
            .h(px(tokens::NEW_BOT_FOOTER_HEIGHT))
            .px(px(tokens::NEW_BOT_FOOTER_PAD_X))
            .flex_shrink_0()
            .flex()
            .flex_row()
            .items_center()
            .justify_end()
            .gap(px(tokens::DIALOG_BUTTON_GAP))
            .child(
                div()
                    .w(px(tokens::NEW_BOT_CANCEL_WIDTH))
                    .flex()
                    .child(cancel_btn),
            )
            .child(
                div()
                    .w(px(tokens::NEW_BOT_CREATE_WIDTH))
                    .flex()
                    .child(create_btn),
            );

        let max_h: f32 =
            tokens::unzoom(window.viewport_size().height) - 2.0 * tokens::NEW_BOT_MARGIN;
        div()
            .id("new-bot")
            .test_support()
            .role(Role::Dialog)
            .aria_label("Create new Bot")
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(palette.bg_scrim))
            .opacity(progress)
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    escape(window, cx);
                }
            })
            .on_mouse_down(MouseButton::Left, move |_, window, cx| dismiss(window, cx))
            .child(
                div()
                    .id("new-bot-card")
                    .test_support()
                    .w(px(tokens::NEW_BOT_WIDTH * scale))
                    .max_h(px(max_h))
                    .rounded(px(tokens::NEW_BOT_RADIUS))
                    .bg(rgb(palette.bg_elevated))
                    .shadow(tokens::modal_shadows(palette))
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(header)
                    .child(body)
                    .child(footer),
            )
            .into_any_element()
    }
}

fn dialog_input(
    id: &'static str,
    state: &Entity<InputState>,
    palette: Palette,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    let focused = state.read(cx).focus_handle(cx).is_focused(window);
    let input_entity = state.clone();
    InputBase::new(id)
        .semantic_owner(state.entity_id())
        .role(RoleOverride::Presentational)
        .focused(focused)
        .flex()
        .items_center()
        .w_full()
        .h(px(tokens::CONNECT_FIELD_HEIGHT))
        .px(px(tokens::CONNECT_FIELD_PAD_X))
        .rounded(px(tokens::RADIUS_MD))
        .bg(rgba(palette.bg_secondary))
        .border(px(tokens::BORDER_HAIRLINE))
        .border_color(rgba(if focused {
            palette.border_primary
        } else {
            palette.border_secondary
        }))
        .text_size(px(tokens::FONT_SIZE_BASE))
        .line_height(px(tokens::LINE_HEIGHT_BASE))
        .text_color(rgb(palette.text_primary))
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            let handle = input_entity.read(cx).focus_handle(cx);
            window.focus(&handle, cx);
        })
        .child(state.clone())
}
