use std::rc::Rc;

use gpui_kit::{
    base::{
        RoleOverride,
        input::{InputBase, InputEvent, InputState},
    },
    prelude::FluentBuilder as _,
    *,
};

use crate::form::{ButtonKind, CardButton, card, card_button, field_editor_style, text_field};
use crate::icon::{Icon, icon};
use crate::sidebar::ClickHandler;
use crate::tokens::px;
use crate::tokens::{self, Appearance, Palette};

pub(crate) type SubmenuToggleHandler = Rc<dyn Fn(Option<SharedString>, &mut Window, &mut App)>;
pub(crate) type NameSubmitHandler = Rc<dyn Fn(String, &mut Window, &mut App)>;
pub(crate) type SectionChoiceHandler = Rc<dyn Fn(Option<String>, &mut Window, &mut App)>;

#[derive(Clone)]
pub(crate) struct SubmenuEntry {
    pub id: SharedString,
    pub label: SharedString,
    pub icon: Option<Icon>,
    pub checked: bool,
    pub danger: bool,
    pub on_select: ClickHandler,
}

#[derive(Clone)]
pub(crate) enum MenuEntry {
    Action {
        id: SharedString,
        label: SharedString,
        icon: Icon,
        danger: bool,
        on_select: ClickHandler,
    },
    Submenu {
        id: SharedString,
        label: SharedString,
        icon: Icon,
        items: Vec<SubmenuEntry>,
    },
}

#[derive(Clone)]
pub(crate) struct MenuSection {
    pub items: Vec<MenuEntry>,
}

#[derive(Clone)]
pub(crate) struct ContextMenuState {
    pub position: Point<Pixels>,
    pub sections: Vec<MenuSection>,
    pub open_submenu: Option<SharedString>,
}

impl ContextMenuState {
    pub(crate) fn new(position: Point<Pixels>, sections: Vec<MenuSection>) -> Self {
        Self {
            position,
            sections,
            open_submenu: None,
        }
    }

    fn estimated_height(&self) -> f32 {
        let rows: usize = self.sections.iter().map(|s| s.items.len()).sum();
        let seps = self.sections.len().saturating_sub(1);
        tokens::MENU_PAD * 2.0
            + rows as f32 * tokens::MENU_ROW_HEIGHT
            + seps as f32 * (tokens::MENU_SEPARATOR_MARGIN_Y * 2.0 + 1.0)
    }

    fn active_submenu(&self) -> Option<(usize, &[SubmenuEntry])> {
        let target = self.open_submenu.as_ref()?;
        let mut row_index = 0usize;
        for section in &self.sections {
            for entry in &section.items {
                if let MenuEntry::Submenu { id, items, .. } = entry
                    && id == target
                {
                    return Some((row_index, items.as_slice()));
                }
                row_index += 1;
            }
        }
        None
    }
}

pub(crate) fn context_menu_overlay(
    menu: &ContextMenuState,
    viewport: Size<Pixels>,
    palette: Palette,
    on_dismiss: ClickHandler,
    on_submenu: SubmenuToggleHandler,
) -> impl IntoElement {
    let vp_w: f32 = viewport.width.into();
    let vp_h: f32 = viewport.height.into();
    let est_h = menu.estimated_height();
    let raw_x: f32 = menu.position.x.into();
    let raw_y: f32 = menu.position.y.into();
    let max_x = (vp_w - tokens::MENU_MIN_WIDTH - tokens::MENU_VIEWPORT_MARGIN)
        .max(tokens::MENU_VIEWPORT_MARGIN);
    let max_y = (vp_h - est_h - tokens::MENU_VIEWPORT_MARGIN).max(tokens::MENU_VIEWPORT_MARGIN);
    let left = raw_x.clamp(tokens::MENU_VIEWPORT_MARGIN, max_x);
    let top = raw_y.clamp(tokens::MENU_VIEWPORT_MARGIN, max_y);

    let panel = menu_panel(menu, palette, on_dismiss.clone(), on_submenu.clone());
    let submenu = menu.active_submenu().map(|(row_idx, items)| {
        submenu_panel(
            items,
            left,
            top + tokens::MENU_PAD + row_idx as f32 * tokens::MENU_ROW_HEIGHT,
            vp_w,
            vp_h,
            palette,
            on_dismiss.clone(),
        )
    });

    let dismiss_left = on_dismiss.clone();
    let dismiss_right = on_dismiss.clone();
    let dismiss_esc = on_dismiss;

    div()
        .id("context-menu-backdrop")
        .test_support()
        .absolute()
        .inset_0()
        .occlude()
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            dismiss_left(window, cx);
        })
        .on_mouse_down(MouseButton::Right, move |_, window, cx| {
            dismiss_right(window, cx);
        })
        .on_key_down(move |event: &KeyDownEvent, window, cx| {
            if event.keystroke.key == "escape" {
                dismiss_esc(window, cx);
            }
        })
        .child(
            div()
                .absolute()
                .left(px(left))
                .top(px(top))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                .child(panel),
        )
        .children(submenu)
}

fn menu_panel(
    menu: &ContextMenuState,
    palette: Palette,
    on_dismiss: ClickHandler,
    on_submenu: SubmenuToggleHandler,
) -> impl IntoElement {
    let mut children: Vec<AnyElement> = Vec::new();
    for (idx, section) in menu.sections.iter().enumerate() {
        if idx > 0 {
            children.push(menu_separator(palette).into_any_element());
        }
        for entry in &section.items {
            children.push(menu_entry_row(
                entry,
                menu.open_submenu.as_ref(),
                palette,
                on_dismiss.clone(),
                on_submenu.clone(),
            ));
        }
    }

    div()
        .id("context-menu")
        .test_support()
        .role(Role::Menu)
        .min_w(px(tokens::MENU_MIN_WIDTH))
        .p(px(tokens::MENU_PAD))
        .rounded(px(tokens::RADIUS_OVERLAY))
        .bg(rgb(palette.bg_elevated))
        .border(px(tokens::BORDER_HAIRLINE))
        .border_color(rgba(palette.border_secondary))
        .shadow(tokens::popover_shadows(palette))
        .flex()
        .flex_col()
        .children(children)
}

fn menu_entry_row(
    entry: &MenuEntry,
    open_submenu: Option<&SharedString>,
    palette: Palette,
    on_dismiss: ClickHandler,
    on_submenu: SubmenuToggleHandler,
) -> AnyElement {
    match entry {
        MenuEntry::Action {
            id,
            label,
            icon: glyph,
            danger,
            on_select,
        } => {
            let fg = if *danger {
                rgb(palette.danger_text)
            } else {
                rgb(palette.text_primary)
            };
            let icon_color = if *danger {
                rgb(palette.danger_text)
            } else {
                rgba(palette.icon_secondary)
            };
            let on_select = on_select.clone();
            let on_dismiss = on_dismiss.clone();
            let clear_sub = on_submenu;
            div()
                .id(id.clone())
                .test_support()
                .role(Role::MenuItem)
                .aria_label(label.clone())
                .h(px(tokens::MENU_ROW_HEIGHT))
                .px(px(tokens::MENU_ROW_PAD_X))
                .rounded(px(tokens::RADIUS_ROW))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(tokens::MENU_ROW_GAP))
                .cursor_pointer()
                .hover(|s| s.bg(rgba(palette.bg_hover)))
                .on_hover(move |&hovered, window, cx| {
                    if hovered {
                        clear_sub(None, window, cx);
                    }
                })
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    on_dismiss(window, cx);
                    on_select(window, cx);
                })
                .child(icon(
                    *glyph,
                    tokens::MENU_ICON_SIZE,
                    tokens::MENU_ICON_SIZE,
                    icon_color,
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(tokens::FONT_SIZE_BASE))
                        .line_height(px(tokens::LINE_HEIGHT_BASE))
                        .text_color(fg)
                        .child(label.clone()),
                )
                .into_any_element()
        }
        MenuEntry::Submenu {
            id,
            label,
            icon: glyph,
            ..
        } => {
            let is_open = open_submenu == Some(id);
            let hover_id = id.clone();
            let click_id = id.clone();
            let hover_cb = on_submenu.clone();
            let click_cb = on_submenu;
            div()
                .id(id.clone())
                .test_support()
                .role(Role::MenuItem)
                .aria_label(label.clone())
                .h(px(tokens::MENU_ROW_HEIGHT))
                .px(px(tokens::MENU_ROW_PAD_X))
                .rounded(px(tokens::RADIUS_ROW))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(tokens::MENU_ROW_GAP))
                .cursor_pointer()
                .when(is_open, |d| d.bg(rgba(palette.bg_hover)))
                .when(!is_open, |d| d.hover(|s| s.bg(rgba(palette.bg_hover))))
                .on_hover(move |&hovered, window, cx| {
                    if hovered {
                        hover_cb(Some(hover_id.clone()), window, cx);
                    }
                })
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    click_cb(Some(click_id.clone()), window, cx);
                })
                .child(icon(
                    *glyph,
                    tokens::MENU_ICON_SIZE,
                    tokens::MENU_ICON_SIZE,
                    rgba(palette.icon_secondary),
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(tokens::FONT_SIZE_BASE))
                        .line_height(px(tokens::LINE_HEIGHT_BASE))
                        .text_color(rgb(palette.text_primary))
                        .child(label.clone()),
                )
                .child(icon(
                    Icon::ChevronRight,
                    tokens::SECTION_CHEVRON_SIZE,
                    tokens::SECTION_CHEVRON_SIZE,
                    rgba(palette.icon_tertiary),
                ))
                .into_any_element()
        }
    }
}

fn submenu_panel(
    items: &[SubmenuEntry],
    parent_left: f32,
    anchor_top: f32,
    vp_w: f32,
    vp_h: f32,
    palette: Palette,
    on_dismiss: ClickHandler,
) -> impl IntoElement {
    let est_h = tokens::MENU_PAD * 2.0 + items.len() as f32 * tokens::MENU_ROW_HEIGHT;
    let right_x = parent_left + tokens::MENU_MIN_WIDTH + 4.0;
    let left = if right_x + tokens::MENU_SUBMENU_MIN_WIDTH + tokens::MENU_VIEWPORT_MARGIN <= vp_w {
        right_x
    } else {
        (parent_left - tokens::MENU_SUBMENU_MIN_WIDTH - 4.0).max(tokens::MENU_VIEWPORT_MARGIN)
    };
    let max_y = (vp_h - est_h - tokens::MENU_VIEWPORT_MARGIN).max(tokens::MENU_VIEWPORT_MARGIN);
    let top = anchor_top.clamp(tokens::MENU_VIEWPORT_MARGIN, max_y);

    let rows = items.iter().map(|item| {
        let on_select = item.on_select.clone();
        let on_dismiss = on_dismiss.clone();
        let fg = if item.danger {
            rgb(palette.danger_text)
        } else {
            rgb(palette.text_primary)
        };
        let glyph = item.icon.or(item.checked.then_some(Icon::Check));
        let glyph_color = if item.danger {
            rgb(palette.danger_text)
        } else if item.checked {
            rgb(palette.accent_primary)
        } else {
            rgba(palette.icon_secondary)
        };
        div()
            .id(item.id.clone())
            .test_support()
            .role(Role::MenuItem)
            .aria_label(item.label.clone())
            .h(px(tokens::MENU_ROW_HEIGHT))
            .px(px(tokens::MENU_ROW_PAD_X))
            .rounded(px(tokens::RADIUS_ROW))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(tokens::MENU_ROW_GAP))
            .cursor_pointer()
            .hover(|s| s.bg(rgba(palette.bg_hover)))
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                on_dismiss(window, cx);
                on_select(window, cx);
            })
            .child(
                div()
                    .w(px(tokens::MENU_ICON_SIZE))
                    .h(px(tokens::MENU_ICON_SIZE))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .when_some(glyph, |d, g| {
                        d.child(icon(
                            g,
                            tokens::MENU_ICON_SIZE,
                            tokens::MENU_ICON_SIZE,
                            glyph_color,
                        ))
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(tokens::FONT_SIZE_BASE))
                    .line_height(px(tokens::LINE_HEIGHT_BASE))
                    .text_color(fg)
                    .child(item.label.clone()),
            )
    });

    div()
        .id("context-submenu")
        .test_support()
        .role(Role::Menu)
        .absolute()
        .left(px(left))
        .top(px(top))
        .min_w(px(tokens::MENU_SUBMENU_MIN_WIDTH))
        .p(px(tokens::MENU_PAD))
        .rounded(px(tokens::RADIUS_OVERLAY))
        .bg(rgb(palette.bg_elevated))
        .border(px(tokens::BORDER_HAIRLINE))
        .border_color(rgba(palette.border_secondary))
        .shadow(tokens::popover_shadows(palette))
        .flex()
        .flex_col()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .children(rows)
}

fn menu_separator(palette: Palette) -> impl IntoElement {
    div()
        .w_full()
        .h(px(tokens::BORDER_HAIRLINE))
        .my(px(tokens::MENU_SEPARATOR_MARGIN_Y))
        .bg(rgba(palette.border_tertiary))
}

#[derive(Clone)]
pub(crate) struct ConfirmSpec {
    pub title: SharedString,
    pub body: SharedString,
    pub confirm_label: SharedString,
    pub danger: bool,
    pub on_confirm: ClickHandler,
}

pub(crate) fn confirm_dialog(
    spec: &ConfirmSpec,
    palette: Palette,
    on_close: ClickHandler,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let dismiss = on_close.clone();
    let escape = on_close.clone();
    let cancel_cb = on_close.clone();
    let confirm_cb = spec.on_confirm.clone();
    let close_after = on_close;

    let cancel_btn = card_button(
        CardButton {
            id: "confirm-cancel",
            label: "Cancel",
            kind: ButtonKind::Quiet,
            enabled: true,
            palette,
            on_click: cancel_cb,
        },
        window,
        cx,
    );

    let accept_btn = if spec.danger {
        danger_button(
            "confirm-accept",
            spec.confirm_label.clone(),
            palette,
            Rc::new(move |window, cx| {
                close_after(window, cx);
                confirm_cb(window, cx);
            }),
        )
        .into_any_element()
    } else {
        card_button(
            CardButton {
                id: "confirm-accept",
                label: "Confirm",
                kind: ButtonKind::Primary,
                enabled: true,
                palette,
                on_click: Rc::new(move |window, cx| {
                    close_after(window, cx);
                    confirm_cb(window, cx);
                }),
            },
            window,
            cx,
        )
    };

    div()
        .id("confirm-dialog")
        .test_support()
        .role(Role::Dialog)
        .aria_label(spec.title.clone())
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
            card(palette)
                .id("confirm-card")
                .test_support()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .text_size(px(tokens::FONT_SIZE_LG))
                        .line_height(px(tokens::LINE_HEIGHT_LG))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(palette.text_primary))
                        .child(spec.title.clone()),
                )
                .child(
                    div()
                        .text_size(px(tokens::FONT_SIZE_BASE))
                        .line_height(px(tokens::LINE_HEIGHT_BASE))
                        .text_color(rgba(palette.text_secondary))
                        .child(spec.body.clone()),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(tokens::DIALOG_BUTTON_GAP))
                        .child(cancel_btn)
                        .child(accept_btn),
                ),
        )
}

fn danger_button(
    id: &'static str,
    label: SharedString,
    palette: Palette,
    on_click: ClickHandler,
) -> impl IntoElement {
    div()
        .id(id)
        .test_support()
        .role(Role::Button)
        .aria_label(label.clone())
        .flex_1()
        .h(px(tokens::CONNECT_BUTTON_HEIGHT))
        .rounded_full()
        .bg(rgb(palette.danger_primary))
        .hover(|s| s.bg(rgb(palette.danger_primary_hover)))
        .text_color(rgb(palette.text_on_primary))
        .text_size(px(tokens::FONT_SIZE_BASE))
        .line_height(px(tokens::LINE_HEIGHT_BASE))
        .font_weight(FontWeight::MEDIUM)
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .on_click(move |_, window, cx| on_click(window, cx))
        .child(label)
}

pub(crate) struct NamePrompt {
    title: SharedString,
    input: Entity<InputState>,
    appearance: Appearance,
    on_submit: NameSubmitHandler,
    on_close: ClickHandler,
    _sub: Subscription,
}

pub(crate) struct NamePromptConfig<'a> {
    pub title: &'static str,
    pub placeholder: &'static str,
    pub initial: &'a str,
    pub appearance: Appearance,
    pub on_submit: NameSubmitHandler,
    pub on_close: ClickHandler,
}

impl NamePrompt {
    pub(crate) fn new(
        config: NamePromptConfig<'_>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let NamePromptConfig {
            title,
            placeholder,
            initial,
            appearance,
            on_submit,
            on_close,
        } = config;
        let input = text_field("Name", placeholder, appearance, window, cx);
        if !initial.is_empty() {
            let initial = initial.to_owned();
            input.update(cx, |state, cx| {
                state.set_value(initial, window, cx);
                state.select_all(window, cx);
            });
        }
        let sub =
            cx.subscribe_in(
                &input,
                window,
                |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { .. } => this.submit(window, cx),
                    InputEvent::Change => cx.notify(),
                    _ => {}
                },
            );
        let focus = input.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        Self {
            title: title.into(),
            input,
            appearance,
            on_submit,
            on_close,
            _sub: sub,
        }
    }

    pub(crate) fn set_appearance(&mut self, appearance: Appearance, cx: &mut Context<Self>) {
        self.appearance = appearance;
        self.input.update(cx, |state, cx| {
            state.set_editor_style(field_editor_style(appearance));
            cx.notify();
        });
        cx.notify();
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let value = self.input.read(cx).value().trim().to_owned();
        if value.is_empty() {
            return;
        }
        let on_submit = self.on_submit.clone();
        let on_close = self.on_close.clone();
        on_close(window, cx);
        on_submit(value, window, cx);
    }
}

impl Render for NamePrompt {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = tokens::palette(self.appearance);
        let value = self.input.read(cx).value().trim().to_owned();
        let focused = self.input.read(cx).focus_handle(cx).is_focused(window);
        let entity = cx.entity();
        let on_save: ClickHandler = Rc::new(move |window, cx| {
            entity.update(cx, |this, cx| this.submit(window, cx));
        });
        let dismiss = self.on_close.clone();
        let escape = self.on_close.clone();
        let cancel_btn = card_button(
            CardButton {
                id: "name-prompt-cancel",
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
                id: "name-prompt-save",
                label: "Save",
                kind: ButtonKind::Primary,
                enabled: !value.is_empty(),
                palette,
                on_click: on_save,
            },
            window,
            cx,
        );
        let input_focus = self.input.clone();

        div()
            .id("name-prompt")
            .test_support()
            .role(Role::Dialog)
            .aria_label(self.title.clone())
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
                card(palette)
                    .id("name-prompt-card")
                    .test_support()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .text_size(px(tokens::FONT_SIZE_LG))
                            .line_height(px(tokens::LINE_HEIGHT_LG))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(palette.text_primary))
                            .child(self.title.clone()),
                    )
                    .child(
                        InputBase::new("name-prompt-input")
                            .semantic_owner(self.input.entity_id())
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
                                let handle = input_focus.read(cx).focus_handle(cx);
                                window.focus(&handle, cx);
                            })
                            .child(self.input.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(tokens::DIALOG_BUTTON_GAP))
                            .child(cancel_btn)
                            .child(save_btn),
                    ),
            )
    }
}

pub(crate) struct BotMenuCallbacks {
    pub on_pin_toggle: ClickHandler,
    pub on_move_to_section: SectionChoiceHandler,
    pub on_new_section: ClickHandler,
    pub on_unread_toggle: ClickHandler,
    pub on_rename: ClickHandler,
    pub on_edit_avatar: ClickHandler,
    pub on_hide_toggle: ClickHandler,
    pub on_delete: ClickHandler,
}

pub(crate) fn build_bot_menu(
    bot: &hermes_core::BotSummary,
    sections: &[String],
    position: Point<Pixels>,
    cb: BotMenuCallbacks,
) -> ContextMenuState {
    let is_unread = bot.attention == hermes_core::Attention::Unread;
    let (pin_label, pin_icon) = if bot.pinned {
        ("Unpin", Icon::PinOff)
    } else {
        ("Pin", Icon::Pin)
    };
    let unread_label = if is_unread {
        "Mark as read"
    } else {
        "Mark as unread"
    };
    let (hide_label, hide_icon) = if bot.hidden {
        ("Show in sidebar", Icon::Eye)
    } else {
        ("Hide", Icon::EyeOff)
    };

    let mut sec1 = Vec::new();
    if !bot.hidden {
        sec1.push(action_item(
            "ctx-bot-pin",
            pin_label,
            pin_icon,
            false,
            cb.on_pin_toggle,
        ));
    }
    if !bot.pinned && !bot.hidden {
        sec1.push(move_to_section_entry(
            bot.section.as_deref(),
            sections,
            cb.on_move_to_section,
            cb.on_new_section,
        ));
    }
    sec1.push(action_item(
        "ctx-bot-unread",
        unread_label,
        Icon::Bell,
        false,
        cb.on_unread_toggle,
    ));

    let sec2 = vec![
        action_item(
            "ctx-bot-rename",
            "Rename",
            Icon::Pencil,
            false,
            cb.on_rename,
        ),
        action_item(
            "ctx-bot-edit-avatar",
            "Edit avatar",
            Icon::Smile,
            false,
            cb.on_edit_avatar,
        ),
    ];

    let mut sec3 = vec![action_item(
        "ctx-bot-hide",
        hide_label,
        hide_icon,
        false,
        cb.on_hide_toggle,
    )];
    if !bot.is_default {
        sec3.push(action_item(
            "ctx-bot-delete",
            "Delete bot",
            Icon::Trash,
            true,
            cb.on_delete,
        ));
    }

    ContextMenuState::new(
        position,
        vec![
            MenuSection { items: sec1 },
            MenuSection { items: sec2 },
            MenuSection { items: sec3 },
        ],
    )
}

fn action_item(
    id: &'static str,
    label: &'static str,
    icon: Icon,
    danger: bool,
    on_select: ClickHandler,
) -> MenuEntry {
    MenuEntry::Action {
        id: id.into(),
        label: label.into(),
        icon,
        danger,
        on_select,
    }
}

fn move_to_section_entry(
    current: Option<&str>,
    sections: &[String],
    on_move: SectionChoiceHandler,
    on_new: ClickHandler,
) -> MenuEntry {
    let mut items: Vec<SubmenuEntry> = sections
        .iter()
        .map(|name| {
            let target = name.clone();
            let on_move = on_move.clone();
            SubmenuEntry {
                id: SharedString::from(format!("ctx-section-opt-{name}")),
                label: name.clone().into(),
                icon: None,
                checked: current == Some(name.as_str()),
                danger: false,
                on_select: Rc::new(move |window, cx| on_move(Some(target.clone()), window, cx)),
            }
        })
        .collect();
    items.push(SubmenuEntry {
        id: "ctx-section-new".into(),
        label: "New section".into(),
        icon: Some(Icon::Plus),
        checked: false,
        danger: false,
        on_select: on_new,
    });
    if current.is_some() {
        items.push(SubmenuEntry {
            id: "ctx-section-remove".into(),
            label: "Remove from section".into(),
            icon: Some(Icon::Close),
            checked: false,
            danger: false,
            on_select: Rc::new(move |window, cx| on_move(None, window, cx)),
        });
    }
    MenuEntry::Submenu {
        id: "ctx-bot-move-section".into(),
        label: "Move to section".into(),
        icon: Icon::Folder,
        items,
    }
}

pub(crate) struct ChatMenuCallbacks {
    pub on_rename: ClickHandler,
    pub on_pin_toggle: ClickHandler,
    pub on_unread_toggle: ClickHandler,
    pub on_delete: ClickHandler,
}

pub(crate) fn build_chat_menu(
    chat: &hermes_core::ChatSummary,
    position: Point<Pixels>,
    cb: ChatMenuCallbacks,
) -> ContextMenuState {
    let sec1 = vec![
        MenuEntry::Action {
            id: "ctx-chat-rename".into(),
            label: "Rename".into(),
            icon: Icon::Pencil,
            danger: false,
            on_select: cb.on_rename,
        },
        MenuEntry::Action {
            id: "ctx-chat-pin".into(),
            label: if chat.pinned { "Unpin" } else { "Pin" }.into(),
            icon: if chat.pinned { Icon::PinOff } else { Icon::Pin },
            danger: false,
            on_select: cb.on_pin_toggle,
        },
        MenuEntry::Action {
            id: "ctx-chat-unread".into(),
            label: if chat.unread {
                "Mark as read"
            } else {
                "Mark as unread"
            }
            .into(),
            icon: Icon::Bell,
            danger: false,
            on_select: cb.on_unread_toggle,
        },
    ];
    let mut sections = vec![MenuSection { items: sec1 }];
    if !chat.is_bot_chat {
        sections.push(MenuSection {
            items: vec![MenuEntry::Action {
                id: "ctx-chat-delete".into(),
                label: "Delete".into(),
                icon: Icon::Trash,
                danger: true,
                on_select: cb.on_delete,
            }],
        });
    }
    ContextMenuState::new(position, sections)
}

pub(crate) fn build_section_menu(
    position: Point<Pixels>,
    on_rename: ClickHandler,
    on_delete: ClickHandler,
) -> ContextMenuState {
    ContextMenuState::new(
        position,
        vec![MenuSection {
            items: vec![
                MenuEntry::Action {
                    id: "ctx-section-rename".into(),
                    label: "Rename section".into(),
                    icon: Icon::Pencil,
                    danger: false,
                    on_select: on_rename,
                },
                MenuEntry::Action {
                    id: "ctx-section-delete".into(),
                    label: "Delete section".into(),
                    icon: Icon::Trash,
                    danger: true,
                    on_select: on_delete,
                },
            ],
        }],
    )
}
