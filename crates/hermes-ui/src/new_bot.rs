use std::cell::RefCell;
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use gpui_kit::{
    base::{
        RoleOverride,
        input::{InputBase, InputEvent, InputState},
        motion::{MotionStatus, Transition, TransitionState},
    },
    *,
};
use hermes_avatar::{AvatarRig, Color, Extras, Look, Poke, Shape, State};
use hermes_core::Creation;

use crate::avatar::Avatar;
use crate::avatar_editor::{
    DialogButton, LookDialog, PickColorHandler, PickExtrasHandler, PickShapeHandler, look_dialog,
};
use crate::form::{card_error, field_editor_style, text_field};
use crate::sidebar::{BotLook, ClickHandler};
use crate::tokens::px;
use crate::tokens::{self, Appearance, Palette};

pub type CreateBotHandler = Rc<dyn Fn(&str, BotLook, &mut Window, &mut App)>;

const NAME_PLACEHOLDER: &str = "Name your Bot";
const PREVIEW_SEED: &str = "new-bot";

pub(crate) struct NewBot {
    name: Entity<InputState>,
    look: Look,
    rig: Rc<RefCell<AvatarRig>>,
    preview: AnyView,
    preview_zoom: f32,
    creation: Creation,
    open: bool,
    motion: TransitionState<f32>,
    appearance: Appearance,
    on_create: Option<CreateBotHandler>,
    on_close: ClickHandler,
    on_exited: ClickHandler,
    _subscription: Subscription,
}

pub(crate) struct NewBotConfig {
    pub creation: Creation,
    pub appearance: Appearance,
    pub on_create: Option<CreateBotHandler>,
    pub on_close: ClickHandler,
    pub on_exited: ClickHandler,
}

fn random_look() -> Look {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or_default();
    Look::from_id(&nanos.to_string())
}

impl NewBot {
    pub(crate) fn new(config: NewBotConfig, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let NewBotConfig {
            creation,
            appearance,
            on_create,
            on_close,
            on_exited,
        } = config;
        let name = text_field("Name", NAME_PLACEHOLDER, appearance, window, cx);
        let subscription = cx.subscribe_in(&name, window, Self::on_input_event);
        let focus = name.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        let motion = TransitionState::default();
        let _ = motion.sample(0.0, Transition::new(std::time::Duration::ZERO), window, cx);
        let look = random_look();
        let mut rig = AvatarRig::new(look.into_identity(PREVIEW_SEED));
        rig.set_attending(true);
        let rig = Rc::new(RefCell::new(rig));
        let preview =
            Avatar::animated(rig.clone(), px(tokens::DIALOG_PREVIEW_SIZE), appearance, cx);
        Self {
            name,
            look,
            rig,
            preview,
            preview_zoom: tokens::zoom(),
            creation,
            open: true,
            motion,
            appearance,
            on_create,
            on_close,
            on_exited,
            _subscription: subscription,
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
        self.creation.clone_from(creation);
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
                let state = if self.typed_name(cx).is_empty() {
                    State::Idle
                } else {
                    State::Listening
                };
                self.rig.borrow_mut().set_state(state);
                self.rebuild_preview(cx);
                cx.notify();
            }
            _ => {}
        }
    }

    fn pick_shape(&mut self, shape: Shape, cx: &mut Context<Self>) {
        self.look.shape = shape;
        self.sync_preview(Poke::Bounce, cx);
    }

    fn pick_color(&mut self, color: Color, cx: &mut Context<Self>) {
        self.look.color = color;
        self.sync_preview(Poke::Nod, cx);
    }

    fn pick_extras(&mut self, extras: Extras, cx: &mut Context<Self>) {
        self.look.extras = extras;
        self.sync_preview(Poke::Nod, cx);
    }

    fn sync_preview(&mut self, poke: Poke, cx: &mut Context<Self>) {
        {
            let mut rig = self.rig.borrow_mut();
            rig.set_identity(self.look.into_identity(PREVIEW_SEED));
            rig.trigger_poke(poke);
        }
        self.rebuild_preview(cx);
        cx.notify();
    }

    pub(crate) fn preview_attending(&self) -> bool {
        self.rig.borrow().attending()
    }

    fn rebuild_preview(&mut self, cx: &mut Context<Self>) {
        self.preview_zoom = tokens::zoom();
        self.preview = Avatar::animated(
            self.rig.clone(),
            px(tokens::DIALOG_PREVIEW_SIZE),
            self.appearance,
            cx,
        );
    }

    fn typed_name(&self, cx: &App) -> String {
        self.name.read(cx).value().trim().to_owned()
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.typed_name(cx);
        if name.is_empty() || matches!(self.creation, Creation::Pending { .. }) || !self.open {
            return;
        }
        if let Some(handler) = self.on_create.clone() {
            handler(&name, crate::sidebar::saved_look(self.look), window, cx);
        }
    }
}

impl Render for NewBot {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.preview_zoom != tokens::zoom() {
            self.rebuild_preview(cx);
        }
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
        let pending = matches!(self.creation, Creation::Pending { .. });
        let error = match &self.creation {
            Creation::Failed {
                name: failed,
                message,
            } if failed == &name => {
                Some(card_error("new-bot-error", message.clone(), palette).into_any_element())
            }
            _ => None,
        };

        let entity = cx.entity();
        let submit: ClickHandler = Rc::new({
            let entity = entity.clone();
            move |window, cx| entity.update(cx, |this, cx| this.submit(window, cx))
        });
        let on_shape: PickShapeHandler = Rc::new({
            let entity = entity.clone();
            move |shape, _, cx| entity.update(cx, |this, cx| this.pick_shape(shape, cx))
        });
        let on_color: PickColorHandler = Rc::new({
            let entity = entity.clone();
            move |color, _, cx| entity.update(cx, |this, cx| this.pick_color(color, cx))
        });
        let on_extras: PickExtrasHandler = Rc::new({
            let entity = entity.clone();
            move |extras, _, cx| entity.update(cx, |this, cx| this.pick_extras(extras, cx))
        });
        let on_poke: ClickHandler = Rc::new(move |_, cx| {
            entity.update(cx, |this, cx| this.sync_preview(Poke::Spin, cx));
        });

        look_dialog(
            LookDialog {
                id: "new-bot",
                title: "Create new Bot",
                look: self.look,
                appearance: self.appearance,
                preview: self.preview.clone(),
                field: Some(name_field(&self.name, palette, window, cx).into_any_element()),
                error,
                on_poke,
                on_reset: None,
                on_shape,
                on_color,
                on_extras,
                on_close: self.on_close.clone(),
                buttons: [
                    DialogButton {
                        id: "new-bot-cancel",
                        label: "Cancel",
                        primary: false,
                        enabled: true,
                        on_click: self.on_close.clone(),
                    },
                    DialogButton {
                        id: "new-bot-create",
                        label: if pending { "Creating" } else { "Create" },
                        primary: true,
                        enabled: !name.is_empty() && !pending,
                        on_click: submit,
                    },
                ],
                scale,
                opacity: progress,
            },
            window,
        )
        .into_any_element()
    }
}

fn name_field(
    state: &Entity<InputState>,
    palette: Palette,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    let focused = state.read(cx).focus_handle(cx).is_focused(window);
    let input_entity = state.clone();
    InputBase::new("new-bot-name")
        .semantic_owner(state.entity_id())
        .role(RoleOverride::Presentational)
        .focused(focused)
        .flex()
        .items_center()
        .w_full()
        .h(px(tokens::DIALOG_FIELD_HEIGHT))
        .px(px(tokens::DIALOG_FIELD_PAD_X))
        .rounded(px(tokens::RADIUS_DIALOG_FIELD))
        .bg(rgb(palette.bg_elevated))
        .border(px(tokens::BORDER_CONTROL))
        .border_color(rgba(palette.border_primary))
        .text_size(px(tokens::FONT_SIZE_BASE))
        .line_height(px(tokens::LINE_HEIGHT_BASE))
        .text_color(rgb(palette.text_primary))
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            let handle = input_entity.read(cx).focus_handle(cx);
            window.focus(&handle, cx);
        })
        .child(state.clone())
}
