use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::{prelude::FluentBuilder as _, *};
use hermes_avatar::{AvatarRig, Color, Identity, Look, Poke, Shape, Theme, still};
use hermes_core::BotSummary;

use crate::avatar::Avatar;
use crate::form::{ButtonKind, CardButton, card_button};
use crate::icon::{Icon, icon};
use crate::sidebar::{ClickHandler, SaveLookHandler};
use crate::tokens::px;
use crate::tokens::{self, Appearance, Palette};

pub(crate) type PickShapeHandler = Rc<dyn Fn(Shape, &mut Window, &mut App)>;
pub(crate) type PickColorHandler = Rc<dyn Fn(Color, &mut Window, &mut App)>;

const SHAPE_ROWS: [std::ops::Range<usize>; 3] = [0..5, 5..10, 10..13];
const COLOR_ROWS: [std::ops::Range<usize>; 2] = [0..6, 6..12];
const POKES: [Poke; 3] = [Poke::Bounce, Poke::Spin, Poke::Nod];

pub(crate) fn bot_look(bot: &BotSummary) -> Look {
    let fallback = Look::from_id(&bot.profile);
    let shape = Shape::parse(&bot.look_shape).unwrap_or(fallback.shape);
    let color = Color::parse(&bot.look_color).unwrap_or(fallback.color);
    Look { shape, color }
}

pub(crate) fn bot_identity(bot: &BotSummary) -> Identity {
    bot_look(bot).into_identity(&bot.profile)
}

pub(crate) fn shape_picker_grid(
    id_prefix: &'static str,
    selected: Look,
    appearance: Appearance,
    palette: Palette,
    on_pick: PickShapeHandler,
) -> impl IntoElement {
    let rows = SHAPE_ROWS.iter().map(|range| {
        let cells = Shape::PICKER[range.clone()].iter().map(|&shape| {
            let active = shape == selected.shape;
            let on_pick = on_pick.clone();
            let id = Identity {
                shape,
                color: selected.color,
                seed: 0,
            };
            div()
                .id(SharedString::from(format!(
                    "{id_prefix}-shape-{}",
                    shape.as_str()
                )))
                .test_support()
                .role(Role::Button)
                .aria_label(shape.as_str())
                .aria_selected(active)
                .w(px(tokens::PICKER_SHAPE_CELL))
                .h(px(tokens::PICKER_SHAPE_CELL))
                .rounded(px(tokens::RADIUS_ROW))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .when(active, |d| {
                    d.border(px(tokens::PICKER_RING_WIDTH))
                        .border_color(rgba(palette.border_primary))
                        .bg(rgba(palette.bg_active))
                })
                .when(!active, |d| d.hover(|s| s.bg(rgba(palette.bg_hover))))
                .on_click(move |_, window, cx| on_pick(shape, window, cx))
                .child(Avatar::themed(
                    still(id),
                    px(tokens::PICKER_SHAPE_AVATAR),
                    appearance,
                ))
        });
        div()
            .flex()
            .flex_row()
            .justify_center()
            .gap(px(tokens::PICKER_SHAPE_GAP))
            .children(cells)
    });

    div()
        .id(SharedString::from(format!("{id_prefix}-shapes")))
        .test_support()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(tokens::PICKER_SHAPE_GAP))
        .children(rows)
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
    let rows = COLOR_ROWS.iter().map(|range| {
        let cells = Color::ALL[range.clone()].iter().map(|&color| {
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
                .w(px(tokens::PICKER_COLOR_SWATCH))
                .h(px(tokens::PICKER_COLOR_SWATCH))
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
                        .w(px(tokens::PICKER_COLOR_INNER))
                        .h(px(tokens::PICKER_COLOR_INNER))
                        .rounded_full()
                        .bg(rgb(hex)),
                )
        });
        div()
            .flex()
            .flex_row()
            .justify_center()
            .gap(px(tokens::PICKER_COLOR_GAP))
            .children(cells)
    });

    div()
        .id(SharedString::from(format!("{id_prefix}-colors")))
        .test_support()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(tokens::PICKER_COLOR_GAP))
        .children(rows)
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
        let rig = Rc::new(RefCell::new(AvatarRig::new(
            initial.into_identity(&profile),
        )));
        let preview = Avatar::animated(
            rig.clone(),
            px(tokens::AVATAR_EDITOR_PREVIEW_SIZE),
            appearance,
            cx,
        );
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

    fn rebuild_preview(&mut self, cx: &mut Context<Self>) {
        self.preview = Avatar::animated(
            self.rig.clone(),
            px(tokens::AVATAR_EDITOR_PREVIEW_SIZE),
            self.appearance,
            cx,
        );
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let on_save = self.on_save.clone();
        let on_close = self.on_close.clone();
        let profile = self.profile.clone();
        let look = self.selected.into();
        on_save(&profile, look, window, cx);
        on_close(window, cx);
    }
}

impl Render for AvatarEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = tokens::palette(self.appearance);
        let dismiss = self.on_close.clone();
        let escape = self.on_close.clone();
        let close_x = self.on_close.clone();

        let entity = cx.entity();
        let on_shape: PickShapeHandler = Rc::new({
            let entity = entity.clone();
            move |shape, _, cx| entity.update(cx, |this, cx| this.pick_shape(shape, cx))
        });
        let on_color: PickColorHandler = Rc::new({
            let entity = entity.clone();
            move |color, _, cx| entity.update(cx, |this, cx| this.pick_color(color, cx))
        });
        let on_poke = {
            let entity = entity.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                entity.update(cx, |this, cx| this.poke(cx));
            }
        };
        let on_reset = {
            let entity = entity.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                entity.update(cx, |this, cx| this.reset_look(cx));
            }
        };
        let on_save: ClickHandler = Rc::new(move |window, cx| {
            entity.update(cx, |this, cx| this.save(window, cx));
        });

        let cancel_btn = card_button(
            CardButton {
                id: "avatar-editor-cancel",
                label: "Cancel",
                kind: ButtonKind::Quiet,
                enabled: true,
                palette,
                on_click: self.on_close.clone(),
            },
            window,
            cx,
        );
        let save_btn = card_button(
            CardButton {
                id: "avatar-editor-save",
                label: "Save",
                kind: ButtonKind::Primary,
                enabled: true,
                palette,
                on_click: on_save,
            },
            window,
            cx,
        );

        let header = div()
            .h(px(tokens::DIALOG_HEADER_HEIGHT))
            .px(px(tokens::DIALOG_PAD_X))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .border_b(px(tokens::BORDER_HAIRLINE))
            .border_color(rgba(palette.border_tertiary))
            .child(
                div()
                    .text_size(px(tokens::FONT_SIZE_BASE))
                    .line_height(px(tokens::LINE_HEIGHT_BASE))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(palette.text_primary))
                    .child("Edit avatar"),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(tokens::DIALOG_BUTTON_GAP))
                    .child(
                        div()
                            .id("avatar-editor-reset")
                            .test_support()
                            .role(Role::Button)
                            .aria_label("Reset")
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(tokens::RADIUS_SM))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgba(palette.bg_hover)))
                            .text_size(px(tokens::FONT_SIZE_XS))
                            .line_height(px(tokens::LINE_HEIGHT_XS))
                            .text_color(rgba(palette.text_secondary))
                            .on_click(on_reset)
                            .child("Reset"),
                    )
                    .child(
                        div()
                            .id("avatar-editor-close")
                            .test_support()
                            .role(Role::Button)
                            .aria_label("Close")
                            .w(px(tokens::DIALOG_CLOSE_SIZE))
                            .h(px(tokens::DIALOG_CLOSE_SIZE))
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
                    ),
            );

        div()
            .id("avatar-editor")
            .test_support()
            .role(Role::Dialog)
            .aria_label("Edit avatar")
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(palette.bg_scrim))
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    escape(window, cx);
                }
            })
            .on_mouse_down(MouseButton::Left, move |_, window, cx| dismiss(window, cx))
            .child(
                div()
                    .id("avatar-editor-card")
                    .test_support()
                    .w(px(tokens::CONNECT_CARD_WIDTH))
                    .rounded(px(tokens::RADIUS_OVERLAY))
                    .bg(rgb(palette.bg_elevated))
                    .border(px(tokens::BORDER_HAIRLINE))
                    .border_color(rgba(palette.border_secondary))
                    .shadow(tokens::modal_shadows(palette))
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(header)
                    .child(
                        div()
                            .px(px(tokens::DIALOG_PAD_X))
                            .py(px(tokens::DIALOG_PAD_Y))
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(tokens::CONNECT_CARD_GAP))
                            .child(
                                div()
                                    .id("avatar-editor-preview")
                                    .test_support()
                                    .role(Role::Button)
                                    .aria_label("Poke avatar")
                                    .w(px(tokens::AVATAR_EDITOR_PREVIEW_SIZE))
                                    .h(px(tokens::AVATAR_EDITOR_PREVIEW_SIZE))
                                    .cursor_pointer()
                                    .on_click(on_poke)
                                    .child(self.preview.clone()),
                            )
                            .child(shape_picker_grid(
                                "avatar-editor",
                                self.selected,
                                self.appearance,
                                palette,
                                on_shape,
                            ))
                            .child(color_picker_grid(
                                "avatar-editor",
                                self.selected.color,
                                self.appearance,
                                palette,
                                on_color,
                            )),
                    )
                    .child(
                        div()
                            .px(px(tokens::DIALOG_PAD_X))
                            .py(px(tokens::DIALOG_PAD_Y))
                            .border_t(px(tokens::BORDER_HAIRLINE))
                            .border_color(rgba(palette.border_tertiary))
                            .flex()
                            .flex_row()
                            .gap(px(tokens::DIALOG_BUTTON_GAP))
                            .child(cancel_btn)
                            .child(save_btn),
                    ),
            )
    }
}
