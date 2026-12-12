use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::{prelude::FluentBuilder as _, *};
use hermes_avatar::{
    AvatarRig, Color, Extras, Identity, Look, Poke, Pose, Shape, Theme, Vec2, still,
};
use hermes_core::BotSummary;

use crate::avatar::Avatar;
use crate::icon::{Icon, icon};
use crate::sidebar::{ClickHandler, SaveLookHandler};
use crate::tokens::px;
use crate::tokens::{self, Appearance, Palette};

pub(crate) type PickShapeHandler = Rc<dyn Fn(Shape, &mut Window, &mut App)>;
pub(crate) type PickColorHandler = Rc<dyn Fn(Color, &mut Window, &mut App)>;
pub(crate) type PickExtrasHandler = Rc<dyn Fn(Extras, &mut Window, &mut App)>;

const POKES: [Poke; 3] = [Poke::Bounce, Poke::Spin, Poke::Nod];

pub(crate) fn bot_look(bot: &BotSummary) -> Look {
    let fallback = Look::from_id(&bot.profile);
    let shape = Shape::parse(&bot.look_shape).unwrap_or(fallback.shape);
    let color = Color::parse(&bot.look_color).unwrap_or(fallback.color);
    let extras = Extras::from_names(bot.look_extras.iter().map(String::as_str));
    Look {
        shape,
        color,
        extras,
    }
}

pub(crate) fn bot_identity(bot: &BotSummary) -> Identity {
    bot_look(bot).into_identity(&bot.profile)
}

fn halo_path(pose: &Pose, bounds: Bounds<Pixels>) -> Option<Path> {
    let w: f32 = bounds.size.width.into();
    let h: f32 = bounds.size.height.into();
    let scale = Avatar::BLEED * tokens::PICKER_HALO_SCALE;
    let map = |v: Vec2| {
        let x = 0.5 + (v.x - 0.5) * scale;
        let y = 0.5 + (v.y - 0.5) * scale;
        point(
            bounds.origin.x + gpui_kit::px(x * w),
            bounds.origin.y + gpui_kit::px(y * h),
        )
    };
    let mut builder = PathBuilder::stroke(px(tokens::PICKER_RING_WIDTH));
    builder.move_to(map(pose.body.start));
    for seg in &pose.body.segments {
        builder.cubic_bezier_to(map(seg.to), map(seg.c1), map(seg.c2));
    }
    builder.close();
    builder.build().ok()
}

fn shape_halo(pose: Pose, color: u32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let avatar = Bounds::centered_at(
                bounds.center(),
                size(
                    px(tokens::PICKER_SHAPE_AVATAR),
                    px(tokens::PICKER_SHAPE_AVATAR),
                ),
            );
            if let Some(path) = halo_path(&pose, avatar) {
                window.paint_path(path, rgba(color));
            }
        },
    )
    .absolute()
    .size_full()
}

pub(crate) fn shape_picker_grid(
    id_prefix: &'static str,
    selected: Look,
    appearance: Appearance,
    palette: Palette,
    on_pick: PickShapeHandler,
) -> impl IntoElement {
    let cells = Shape::PICKER.iter().map(|&shape| {
        let active = shape == selected.shape;
        let on_pick = on_pick.clone();
        let pose = still(Identity {
            shape,
            color: selected.color,
            extras: Extras::default(),
            seed: 0,
        });
        div()
            .id(SharedString::from(format!(
                "{id_prefix}-shape-{}",
                shape.as_str()
            )))
            .test_support()
            .role(Role::Button)
            .aria_label(shape.as_str())
            .aria_selected(active)
            .relative()
            .w(px(tokens::PICKER_SHAPE_CELL))
            .h(px(tokens::PICKER_SHAPE_CELL))
            .rounded(px(tokens::RADIUS_SIDEBAR_ROW))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .when(!active, |d| d.hover(|s| s.bg(rgba(palette.bg_hover))))
            .on_click(move |_, window, cx| on_pick(shape, window, cx))
            .child(Avatar::themed(
                pose.clone(),
                px(tokens::PICKER_SHAPE_AVATAR),
                appearance,
            ))
            .when(active, |d| {
                d.child(shape_halo(pose, palette.border_primary))
            })
    });

    div()
        .flex()
        .flex_wrap()
        .justify_center()
        .gap_x(px(tokens::PICKER_SHAPE_GAP))
        .gap_y(px(tokens::DIALOG_SHAPE_ROW_GAP))
        .children(cells)
        .id(SharedString::from(format!("{id_prefix}-shapes")))
        .test_support()
}

pub(crate) fn color_picker_grid(
    id_prefix: &'static str,
    selected_color: Color,
    appearance: Appearance,
    palette: Palette,
    on_pick: PickColorHandler,
) -> impl IntoElement {
    let theme = match appearance {
        Appearance::Light => Theme::Light,
        Appearance::Dark => Theme::Dark,
    };
    let cells = Color::ALL.iter().map(|&color| {
        let active = color == selected_color;
        let on_pick = on_pick.clone();
        let [r, g, b] = color.palette(theme).ink;
        let hex = (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b);
        div()
            .id(SharedString::from(format!(
                "{id_prefix}-color-{}",
                color.as_str()
            )))
            .test_support()
            .role(Role::Button)
            .aria_label(color.as_str())
            .aria_selected(active)
            .w(px(tokens::PICKER_COLOR_CELL))
            .h(px(tokens::PICKER_COLOR_CELL))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .when(active, |d| {
                d.border(px(tokens::PICKER_RING_WIDTH))
                    .border_color(rgba(palette.border_primary))
            })
            .when(!active, |d| d.hover(|s| s.bg(rgba(palette.bg_hover))))
            .on_click(move |_, window, cx| on_pick(color, window, cx))
            .child(
                div()
                    .id("swatch")
                    .test_support()
                    .w(px(tokens::PICKER_COLOR_SWATCH))
                    .h(px(tokens::PICKER_COLOR_SWATCH))
                    .rounded_full()
                    .bg(rgb(hex)),
            )
    });

    div()
        .flex()
        .flex_row()
        .flex_wrap()
        .justify_center()
        .gap(px(tokens::PICKER_COLOR_GAP))
        .children(cells)
        .id(SharedString::from(format!("{id_prefix}-colors")))
        .test_support()
}

pub(crate) fn extras_picker_row(
    id_prefix: &'static str,
    selected: Extras,
    palette: Palette,
    on_pick: PickExtrasHandler,
) -> impl IntoElement {
    let chips = Extras::NAMES.iter().map(|&name| {
        let active = selected.has(name);
        let next = selected.toggled(name);
        let on_pick = on_pick.clone();
        let (fill, ink) = if active {
            (rgb(palette.bg_primary), rgb(palette.text_inverted))
        } else {
            (rgba(palette.bg_secondary), rgb(palette.text_primary))
        };
        div()
            .id(SharedString::from(format!("{id_prefix}-extra-{name}")))
            .test_support()
            .role(Role::Button)
            .aria_label(name)
            .aria_selected(active)
            .h(px(tokens::EXTRA_CHIP_HEIGHT))
            .px(px(tokens::EXTRA_CHIP_PAD_X))
            .rounded_full()
            .flex()
            .items_center()
            .cursor_pointer()
            .bg(fill)
            .text_color(ink)
            .text_size(px(tokens::FONT_SIZE_SM))
            .line_height(px(tokens::LINE_HEIGHT_BASE))
            .when(!active, |d| {
                d.hover(|s| s.bg(rgba(palette.bg_secondary_hover)))
            })
            .on_click(move |_, window, cx| on_pick(next, window, cx))
            .child(SharedString::from(format!(
                "{}{}",
                name[..1].to_uppercase(),
                &name[1..]
            )))
    });
    div()
        .id(SharedString::from(format!("{id_prefix}-extras")))
        .test_support()
        .flex()
        .flex_row()
        .flex_wrap()
        .justify_center()
        .gap(px(tokens::EXTRA_CHIP_GAP))
        .children(chips)
}

pub(crate) struct DialogButton {
    pub id: &'static str,
    pub label: &'static str,
    pub primary: bool,
    pub enabled: bool,
    pub on_click: ClickHandler,
}

fn dialog_button(spec: DialogButton, palette: Palette) -> impl IntoElement {
    let (fill, hover, ink) = if spec.primary {
        (
            rgb(palette.bg_primary),
            rgb(palette.bg_primary_hover),
            rgb(palette.text_inverted),
        )
    } else {
        (
            rgba(palette.bg_secondary),
            rgba(palette.bg_secondary_hover),
            rgb(palette.text_primary),
        )
    };
    let on_click = spec.on_click;
    div()
        .id(spec.id)
        .test_support()
        .role(Role::Button)
        .aria_label(spec.label)
        .w(px(tokens::DIALOG_BUTTON_WIDTH))
        .h(px(tokens::DIALOG_BUTTON_HEIGHT))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(fill)
        .text_color(ink)
        .text_size(px(tokens::FONT_SIZE_BASE))
        .line_height(px(tokens::LINE_HEIGHT_BASE))
        .font_weight(FontWeight::MEDIUM)
        .when(spec.enabled, |d| {
            d.cursor_pointer()
                .hover(move |s| s.bg(hover))
                .on_click(move |_, window, cx| on_click(window, cx))
        })
        .when(!spec.enabled, |d| d.opacity(tokens::DISABLED_OPACITY))
        .child(spec.label)
}

fn header_link(
    id: SharedString,
    label: &'static str,
    palette: Palette,
    on_click: ClickHandler,
) -> impl IntoElement {
    div()
        .id(id)
        .test_support()
        .role(Role::Button)
        .aria_label(label)
        .px(px(tokens::MENU_ROW_PAD_X))
        .rounded_full()
        .cursor_pointer()
        .hover(|s| s.bg(rgba(palette.bg_hover)))
        .text_size(px(tokens::FONT_SIZE_SM))
        .line_height(px(tokens::LINE_HEIGHT_BASE))
        .text_color(rgba(palette.text_secondary))
        .on_click(move |_, window, cx| on_click(window, cx))
        .child(label)
}

fn field_label(label: &'static str, palette: Palette) -> impl IntoElement {
    div()
        .pl(px(tokens::DIALOG_LABEL_INSET))
        .text_size(px(tokens::FONT_SIZE_SM))
        .line_height(px(tokens::LINE_HEIGHT_SM))
        .text_color(rgba(palette.text_secondary))
        .child(label)
}

pub(crate) struct LookDialog {
    pub id: &'static str,
    pub title: &'static str,
    pub look: Look,
    pub appearance: Appearance,
    pub preview: AnyView,
    pub field: Option<AnyElement>,
    pub error: Option<AnyElement>,
    pub on_poke: ClickHandler,
    pub on_reset: Option<ClickHandler>,
    pub on_shape: PickShapeHandler,
    pub on_color: PickColorHandler,
    pub on_extras: PickExtrasHandler,
    pub on_close: ClickHandler,
    pub buttons: [DialogButton; 2],
    pub scale: f32,
    pub opacity: f32,
}

fn dialog_header(
    id: &'static str,
    title: &'static str,
    on_reset: Option<ClickHandler>,
    on_close: ClickHandler,
    palette: Palette,
) -> impl IntoElement {
    div()
        .relative()
        .h(px(tokens::DIALOG_TITLE_HEIGHT))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .id(SharedString::from(format!("{id}-title")))
                .test_support()
                .text_size(px(tokens::DIALOG_TITLE_SIZE))
                .line_height(px(tokens::DIALOG_TITLE_HEIGHT))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(palette.text_primary))
                .child(title),
        )
        .when_some(on_reset, |d, on_reset| {
            d.child(div().absolute().left_0().top_0().child(header_link(
                SharedString::from(format!("{id}-reset")),
                "Reset",
                palette,
                on_reset,
            )))
        })
        .child(
            div()
                .id(SharedString::from(format!("{id}-close")))
                .test_support()
                .role(Role::Button)
                .aria_label("Close")
                .absolute()
                .top(px(tokens::DIALOG_CLOSE_TOP))
                .right_0()
                .w(px(tokens::DIALOG_CLOSE_SIZE))
                .h(px(tokens::DIALOG_CLOSE_SIZE))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(rgba(palette.bg_hover)))
                .on_click(move |_, window, cx| on_close(window, cx))
                .child(icon(
                    Icon::Close,
                    tokens::CLOSE_ICON_SIZE,
                    tokens::CLOSE_ICON_SIZE,
                    rgba(palette.icon_secondary),
                )),
        )
}

fn avatar_card(
    id: &'static str,
    look: Look,
    appearance: Appearance,
    on_shape: PickShapeHandler,
    on_color: PickColorHandler,
) -> impl IntoElement {
    let palette = tokens::palette(appearance);
    div()
        .id(SharedString::from(format!("{id}-avatar-card")))
        .test_support()
        .w_full()
        .pb(px(tokens::DIALOG_AVATAR_CARD_PAD_TOP))
        .px(px(tokens::DIALOG_AVATAR_CARD_PAD_X - tokens::BORDER_CONTROL))
        .pt(px(
            tokens::DIALOG_AVATAR_CARD_PAD_TOP - tokens::BORDER_CONTROL
        ))
        .rounded(px(tokens::RADIUS_DIALOG_FIELD))
        .bg(rgb(palette.bg_elevated))
        .border(px(tokens::BORDER_CONTROL))
        .border_color(rgba(palette.border_secondary))
        .flex()
        .flex_col()
        .child(shape_picker_grid(id, look, appearance, palette, on_shape))
        .child(
            div()
                .id(SharedString::from(format!("{id}-hairline")))
                .test_support()
                .mt(px(tokens::DIALOG_HAIRLINE_GAP_ABOVE))
                .mb(px(tokens::DIALOG_HAIRLINE_GAP_BELOW))
                .h(px(tokens::BORDER_CONTROL))
                .bg(rgba(palette.border_secondary)),
        )
        .child(color_picker_grid(
            id, look.color, appearance, palette, on_color,
        ))
}

pub(crate) fn look_dialog(spec: LookDialog, window: &Window) -> impl IntoElement {
    let LookDialog {
        id,
        title,
        look,
        appearance,
        preview,
        field,
        error,
        on_poke,
        on_reset,
        on_shape,
        on_color,
        on_extras,
        on_close,
        buttons,
        scale,
        opacity,
    } = spec;
    let palette = tokens::palette(appearance);
    let dismiss = on_close.clone();
    let escape = on_close.clone();
    let [cancel, confirm] = buttons;
    let mut name = field.map(|field| {
        div()
            .flex()
            .flex_col()
            .child(field_label("Name", palette))
            .child(div().mt(px(tokens::DIALOG_LABEL_GAP)).child(field))
            .child(div().h(px(tokens::DIALOG_FIELD_GAP)))
            .when_some(error, |d, error| {
                d.child(div().mb(px(tokens::DIALOG_FIELD_GAP)).child(error))
            })
    });
    let compact = window.viewport_size().height < px(336.0);

    div()
        .id(id)
        .test_support()
        .role(Role::Dialog)
        .aria_label(title)
        .absolute()
        .inset_0()
        .p(px(tokens::MENU_VIEWPORT_MARGIN))
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .bg(rgba(palette.bg_scrim))
        .opacity(opacity)
        .on_key_down(move |event: &KeyDownEvent, window, cx| {
            if event.keystroke.key == "escape" {
                escape(window, cx);
            }
        })
        .on_mouse_down(MouseButton::Left, move |_, window, cx| dismiss(window, cx))
        .child(
            div()
                .id(SharedString::from(format!("{id}-card")))
                .test_support()
                .w(px(tokens::DIALOG_WIDTH * scale))
                .max_w_full()
                .max_h_full()
                .px(px(tokens::DIALOG_PAD_X - tokens::BORDER_CONTROL))
                .pt(px(tokens::DIALOG_PAD_TOP - tokens::BORDER_CONTROL))
                .pb(px(tokens::DIALOG_PAD_BOTTOM - tokens::BORDER_CONTROL))
                .rounded(px(tokens::RADIUS_DIALOG))
                .bg(rgb(palette.bg_pane))
                .border(px(tokens::BORDER_CONTROL))
                .border_color(rgba(palette.border_secondary))
                .shadow(tokens::modal_shadows(palette))
                .flex()
                .flex_col()
                .overflow_hidden()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(dialog_header(id, title, on_reset, on_close, palette))
                .child(
                    div()
                        .id(SharedString::from(format!("{id}-scroll")))
                        .min_h_0()
                        .overflow_y_scroll()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .when(compact, |d| d.children(name.take()))
                                .child(
                                    div()
                                        .id(SharedString::from(format!("{id}-preview")))
                                        .test_support()
                                        .role(Role::Button)
                                        .aria_label("Poke avatar")
                                        .mt(px(tokens::DIALOG_PREVIEW_GAP))
                                        .self_center()
                                        .w(px(tokens::DIALOG_PREVIEW_SIZE))
                                        .h(px(tokens::DIALOG_PREVIEW_SIZE))
                                        .cursor_pointer()
                                        .on_click(move |_, window, cx| on_poke(window, cx))
                                        .child(preview),
                                )
                                .children(name)
                                .child(field_label("Avatar", palette))
                                .child(
                                    div().mt(px(tokens::DIALOG_AVATAR_LABEL_GAP)).child(
                                        avatar_card(id, look, appearance, on_shape, on_color),
                                    ),
                                )
                                .child(
                                    div().mt(px(tokens::DIALOG_EXTRAS_GAP)).child(
                                        extras_picker_row(id, look.extras, palette, on_extras),
                                    ),
                                ),
                        ),
                )
                .child(
                    div()
                        .id(SharedString::from(format!("{id}-footer")))
                        .flex_shrink_0()
                        .test_support()
                        .mt(px(tokens::DIALOG_FOOTER_GAP))
                        .flex()
                        .flex_row()
                        .gap(px(tokens::DIALOG_BUTTON_GAP))
                        .child(dialog_button(cancel, palette))
                        .child(dialog_button(confirm, palette)),
                ),
        )
}

pub(crate) struct AvatarEditor {
    profile: String,
    selected: Look,
    rig: Rc<RefCell<AvatarRig>>,
    preview: AnyView,
    poke_index: usize,
    appearance: Appearance,
    on_save: SaveLookHandler,
    on_close: ClickHandler,
}

impl AvatarEditor {
    pub(crate) fn new(
        profile: String,
        initial: Look,
        appearance: Appearance,
        on_save: SaveLookHandler,
        on_close: ClickHandler,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut rig = AvatarRig::new(initial.into_identity(&profile));
        rig.set_attending(true);
        let rig = Rc::new(RefCell::new(rig));
        let preview =
            Avatar::animated(rig.clone(), px(tokens::DIALOG_PREVIEW_SIZE), appearance, cx);
        Self {
            profile,
            selected: initial,
            rig,
            preview,
            poke_index: 0,
            appearance,
            on_save,
            on_close,
        }
    }

    pub(crate) fn set_appearance(&mut self, appearance: Appearance, cx: &mut Context<Self>) {
        if self.appearance == appearance {
            return;
        }
        self.appearance = appearance;
        self.rebuild_preview(cx);
        cx.notify();
    }

    fn pick_shape(&mut self, shape: Shape, cx: &mut Context<Self>) {
        self.selected.shape = shape;
        self.sync_look(Poke::Bounce, cx);
    }

    fn pick_color(&mut self, color: Color, cx: &mut Context<Self>) {
        self.selected.color = color;
        self.sync_look(Poke::Nod, cx);
    }

    fn pick_extras(&mut self, extras: Extras, cx: &mut Context<Self>) {
        self.selected.extras = extras;
        self.sync_look(Poke::Nod, cx);
    }

    fn reset_look(&mut self, cx: &mut Context<Self>) {
        self.selected = Look::from_id(&self.profile);
        self.sync_look(Poke::Bounce, cx);
    }

    fn poke(&mut self, cx: &mut Context<Self>) {
        let kind = POKES[self.poke_index % POKES.len()];
        self.poke_index = self.poke_index.wrapping_add(1);
        self.rig.borrow_mut().trigger_poke(kind);
        self.rebuild_preview(cx);
        cx.notify();
    }

    fn sync_look(&mut self, poke: Poke, cx: &mut Context<Self>) {
        {
            let mut rig = self.rig.borrow_mut();
            rig.set_identity(self.selected.into_identity(&self.profile));
            rig.trigger_poke(poke);
        }
        self.rebuild_preview(cx);
        cx.notify();
    }

    pub(crate) fn preview_attending(&self) -> bool {
        self.rig.borrow().attending()
    }

    fn rebuild_preview(&mut self, cx: &mut Context<Self>) {
        self.preview = Avatar::animated(
            self.rig.clone(),
            px(tokens::DIALOG_PREVIEW_SIZE),
            self.appearance,
            cx,
        );
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let on_save = self.on_save.clone();
        let on_close = self.on_close.clone();
        let profile = self.profile.clone();
        let look = crate::sidebar::saved_look(self.selected);
        on_save(&profile, look, window, cx);
        on_close(window, cx);
    }
}

impl Render for AvatarEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let entity = cx.entity();
        let act = |f: fn(&mut Self, &mut Window, &mut Context<Self>)| -> ClickHandler {
            let entity = entity.clone();
            Rc::new(move |window, cx| entity.update(cx, |this, cx| f(this, window, cx)))
        };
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

        look_dialog(
            LookDialog {
                id: "avatar-editor",
                title: "Edit avatar",
                look: self.selected,
                appearance: self.appearance,
                preview: self.preview.clone(),
                field: None,
                error: None,
                on_poke: act(|this, _, cx| this.poke(cx)),
                on_reset: Some(act(|this, _, cx| this.reset_look(cx))),
                on_shape,
                on_color,
                on_extras,
                on_close: self.on_close.clone(),
                buttons: [
                    DialogButton {
                        id: "avatar-editor-cancel",
                        label: "Cancel",
                        primary: false,
                        enabled: true,
                        on_click: self.on_close.clone(),
                    },
                    DialogButton {
                        id: "avatar-editor-save",
                        label: "Save",
                        primary: true,
                        enabled: true,
                        on_click: act(Self::save),
                    },
                ],
                scale: 1.0,
                opacity: 1.0,
            },
            window,
        )
    }
}
