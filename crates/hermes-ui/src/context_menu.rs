use std::rc::Rc;

use gpui_kit::{
    base::{
        RoleOverride,
        input::{InputBase, InputEvent, InputState},
    },
    prelude::FluentBuilder as _,
    *,
};
use hermes_core::{Attention, BotSummary};

use crate::form::{ButtonKind, CardButton, card, card_button, field_editor_style, text_field};
use crate::icon::{Icon, icon};
use crate::sidebar::ClickHandler;
use crate::surface::PopoverSurface as _;
use crate::tokens::px;
use crate::tokens::{self, Appearance, Palette};

pub(crate) type SubmenuToggleHandler = Rc<dyn Fn(Option<SharedString>, &mut Window, &mut App)>;
pub(crate) type NameSubmitHandler = Rc<dyn Fn(String, &mut Window, &mut App)>;

#[derive(Clone)]
pub(crate) struct SubmenuEntry {
    pub id: SharedString,
    pub label: SharedString,
    pub icon: Option<Icon>,
    pub checked: bool,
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
    Choice(SubmenuEntry),
}

#[derive(Clone)]
pub(crate) struct MenuSection {
    pub items: Vec<MenuEntry>,
}

#[derive(Clone)]
pub(crate) struct ContextMenuState {
    pub position: Point<Pixels>,
    pub width: f32,
    pub sections: Vec<MenuSection>,
    pub open_submenu: Option<SharedString>,
}

fn stack_height(rows: usize, separators: usize) -> f32 {
    (tokens::MENU_PAD + tokens::BORDER_HAIRLINE) * 2.0
        + rows as f32 * tokens::MENU_ROW_HEIGHT
        + separators as f32 * tokens::MENU_SEPARATOR_HEIGHT
        + (rows + separators).saturating_sub(1) as f32 * tokens::MENU_ITEM_GAP
}

impl ContextMenuState {
    pub(crate) fn at_pointer(
        pointer: Point<Pixels>,
        width: f32,
        sections: Vec<MenuSection>,
    ) -> Self {
        Self {
            position: point(
                pointer.x + px(tokens::MENU_POINTER_OFFSET_X),
                pointer.y + px(tokens::MENU_POINTER_OFFSET_Y),
            ),
            width,
            sections,
            open_submenu: None,
        }
    }

    pub(crate) fn above(anchor: Bounds<Pixels>, width: f32, sections: Vec<MenuSection>) -> Self {
        let mut menu = Self::at_pointer(anchor.origin, width, sections);
        menu.position = point(
            anchor.origin.x,
            anchor.origin.y - px(tokens::MENU_ANCHOR_GAP + menu.height()),
        );
        menu
    }

    pub(crate) fn below(anchor: Bounds<Pixels>, width: f32, sections: Vec<MenuSection>) -> Self {
        let mut menu = Self::at_pointer(anchor.origin, width, sections);
        menu.position = point(
            anchor.right() - px(width),
            anchor.bottom() + px(tokens::MENU_ANCHOR_GAP),
        );
        menu
    }

    pub(crate) fn height(&self) -> f32 {
        let rows = self.sections.iter().map(|s| s.items.len()).sum();
        stack_height(rows, self.sections.len().saturating_sub(1))
    }

    fn active_submenu(&self) -> Option<(f32, &[SubmenuEntry])> {
        let target = self.open_submenu.as_ref()?;
        let mut rows = 0usize;
        for (index, section) in self.sections.iter().enumerate() {
            for entry in &section.items {
                if let MenuEntry::Submenu { id, items, .. } = entry
                    && id == target
                {
                    let offset =
                        stack_height(rows, index) - tokens::MENU_PAD - tokens::BORDER_HAIRLINE;
                    let gap = if rows + index > 0 {
                        tokens::MENU_ITEM_GAP
                    } else {
                        0.0
                    };
                    return Some((offset + gap, items.as_slice()));
                }
                rows += 1;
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
    let raw_x: f32 = menu.position.x.into();
    let raw_y: f32 = menu.position.y.into();
    let max_x =
        (vp_w - menu.width - tokens::MENU_VIEWPORT_MARGIN).max(tokens::MENU_VIEWPORT_MARGIN);
    let max_y =
        (vp_h - menu.height() - tokens::MENU_VIEWPORT_MARGIN).max(tokens::MENU_VIEWPORT_MARGIN);
    let left = raw_x.clamp(tokens::MENU_VIEWPORT_MARGIN, max_x);
    let top = raw_y.clamp(tokens::MENU_VIEWPORT_MARGIN, max_y);

    let panel = menu_panel(menu, palette, on_dismiss.clone(), on_submenu.clone());
    let submenu = menu.active_submenu().map(|(offset, items)| {
        submenu_panel(
            items,
            (left, menu.width),
            top + offset,
            size(vp_w, vp_h),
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

fn menu_surface(
    id: &'static str,
    width: f32,
    palette: Palette,
) -> gpui_kit::base::ObservedElement<Stateful<Div>> {
    div()
        .id(id)
        .test_support()
        .role(Role::Menu)
        .w(px(width))
        .p(px(tokens::MENU_PAD))
        .rounded(px(tokens::RADIUS_MENU))
        .popover_surface(palette)
        .flex()
        .flex_col()
        .gap(px(tokens::MENU_ITEM_GAP))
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
    menu_surface("context-menu", menu.width, palette)
        .children(children)
        .popover_enter("context-enter")
}

fn menu_row(
    id: SharedString,
    label: SharedString,
    palette: Palette,
) -> gpui_kit::base::ObservedElement<Stateful<Div>> {
    div()
        .id(id)
        .test_support()
        .role(Role::MenuItem)
        .aria_label(label)
        .flex_shrink_0()
        .h(px(tokens::MENU_ROW_HEIGHT))
        .px(px(tokens::MENU_ROW_PAD_X))
        .rounded(px(tokens::RADIUS_MENU_ITEM))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(tokens::MENU_ROW_GAP))
        .cursor_pointer()
        .hover(|s| s.bg(rgba(palette.bg_hover)))
}

fn menu_label(label: SharedString, color: Rgba) -> impl IntoElement {
    div()
        .flex_1()
        .min_w_0()
        .truncate()
        .text_size(px(tokens::FONT_SIZE_BASE))
        .line_height(px(tokens::LINE_HEIGHT_BASE))
        .text_color(color)
        .child(label)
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
            let (fg, icon_color) = if *danger {
                (rgb(palette.danger_text), rgb(palette.danger_text))
            } else {
                (rgb(palette.text_primary), rgba(palette.icon_secondary))
            };
            let on_select = on_select.clone();
            menu_row(id.clone(), label.clone(), palette)
                .on_hover(move |&hovered, window, cx| {
                    if hovered {
                        on_submenu(None, window, cx);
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
                .child(menu_label(label.clone(), fg))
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
            menu_row(id.clone(), label.clone(), palette)
                .when(is_open, |d| d.bg(rgba(palette.bg_hover)))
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
                .child(menu_label(label.clone(), rgb(palette.text_primary)))
                .child(icon(
                    Icon::ChevronRight,
                    tokens::SECTION_CHEVRON_SIZE,
                    tokens::SECTION_CHEVRON_SIZE,
                    rgba(palette.icon_tertiary),
                ))
                .into_any_element()
        }
        MenuEntry::Choice(item) => choice_row(item, palette, on_dismiss).into_any_element(),
    }
}

fn choice_row(
    item: &SubmenuEntry,
    palette: Palette,
    on_dismiss: ClickHandler,
) -> gpui_kit::base::ObservedElement<Stateful<Div>> {
    let on_select = item.on_select.clone();
    let glyph = item.icon.or(item.checked.then_some(Icon::Check));
    let glyph_color = if item.checked {
        rgb(palette.accent_primary)
    } else {
        rgba(palette.icon_secondary)
    };
    menu_row(item.id.clone(), item.label.clone(), palette)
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
                .when_some(glyph, |d, g| {
                    d.child(icon(
                        g,
                        tokens::MENU_ICON_SIZE,
                        tokens::MENU_ICON_SIZE,
                        glyph_color,
                    ))
                }),
        )
        .child(menu_label(item.label.clone(), rgb(palette.text_primary)))
}

fn submenu_panel(
    items: &[SubmenuEntry],
    parent: (f32, f32),
    anchor_top: f32,
    viewport: Size<f32>,
    palette: Palette,
    on_dismiss: ClickHandler,
) -> impl IntoElement {
    let height = stack_height(items.len(), 0);
    let (parent_left, parent_width) = parent;
    let right_of = parent_left + parent_width;
    let left =
        if right_of + tokens::MENU_SUBMENU_WIDTH + tokens::MENU_VIEWPORT_MARGIN <= viewport.width {
            right_of
        } else {
            (parent_left - tokens::MENU_SUBMENU_WIDTH).max(tokens::MENU_VIEWPORT_MARGIN)
        };
    let max_y =
        (viewport.height - height - tokens::MENU_VIEWPORT_MARGIN).max(tokens::MENU_VIEWPORT_MARGIN);
    let top = (anchor_top - tokens::MENU_PAD - tokens::BORDER_HAIRLINE)
        .clamp(tokens::MENU_VIEWPORT_MARGIN, max_y);

    let rows = items
        .iter()
        .map(|item| choice_row(item, palette, on_dismiss.clone()));

    menu_surface("context-submenu", tokens::MENU_SUBMENU_WIDTH, palette)
        .absolute()
        .left(px(left))
        .top(px(top))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .children(rows)
        .popover_enter("submenu-enter")
}

fn menu_separator(palette: Palette) -> impl IntoElement {
    div()
        .flex_shrink_0()
        .h(px(tokens::MENU_SEPARATOR_HEIGHT))
        .pt(px(tokens::MENU_SEPARATOR_LINE_TOP))
        .child(
            div()
                .w_full()
                .h(px(tokens::BORDER_CONTROL))
                .bg(rgba(palette.border_secondary)),
        )
}
#[derive(Clone)]
pub(crate) struct ConfirmSpec {
    pub title: SharedString,
    pub body: SharedString,
    pub confirm_label: &'static str,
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
            spec.confirm_label.into(),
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
                label: spec.confirm_label,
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

#[derive(Clone)]
pub(crate) enum BotAction {
    NewChat,
    Pin,
    Unpin,
    ToggleUnread,
    Rename,
    Hide,
    Show,
    CopyConversationId,
    Delete,
    MoveToSection(Option<String>),
    NewSection,
}

pub(crate) type BotActionHandler = Rc<dyn Fn(BotAction, &mut Window, &mut App)>;

enum BotItemKind {
    Action(BotAction),
    MoveToSection,
}

struct BotItem {
    section: usize,
    id: &'static str,
    label: &'static str,
    icon: Icon,
    danger: bool,
    kind: BotItemKind,
    shown: fn(&BotSummary) -> bool,
}

static BOT_ITEMS: [BotItem; 11] = [
    BotItem {
        section: 0,
        id: "ctx-bot-new-chat",
        label: "New chat",
        icon: Icon::Plus,
        danger: false,
        kind: BotItemKind::Action(BotAction::NewChat),
        shown: |bot| bot.pinned || !bot.hidden,
    },
    BotItem {
        section: 0,
        id: "ctx-bot-pin",
        label: "Pin",
        icon: Icon::Pin,
        danger: false,
        kind: BotItemKind::Action(BotAction::Pin),
        shown: |bot| !bot.pinned && !bot.hidden,
    },
    BotItem {
        section: 0,
        id: "ctx-bot-pin",
        label: "Unpin",
        icon: Icon::PinOff,
        danger: false,
        kind: BotItemKind::Action(BotAction::Unpin),
        shown: |bot| bot.pinned,
    },
    BotItem {
        section: 0,
        id: "ctx-bot-move-section",
        label: "Move to section",
        icon: Icon::Folder,
        danger: false,
        kind: BotItemKind::MoveToSection,
        shown: |bot| !bot.pinned && !bot.hidden,
    },
    BotItem {
        section: 0,
        id: "ctx-bot-unread",
        label: "Mark as read",
        icon: Icon::Bell,
        danger: false,
        kind: BotItemKind::Action(BotAction::ToggleUnread),
        shown: |bot| bot.attention == Attention::Unread,
    },
    BotItem {
        section: 0,
        id: "ctx-bot-unread",
        label: "Mark as unread",
        icon: Icon::Bell,
        danger: false,
        kind: BotItemKind::Action(BotAction::ToggleUnread),
        shown: |bot| bot.attention != Attention::Unread,
    },
    BotItem {
        section: 1,
        id: "ctx-bot-rename",
        label: "Rename Bot",
        icon: Icon::Pencil,
        danger: false,
        kind: BotItemKind::Action(BotAction::Rename),
        shown: |bot| !bot.pinned,
    },
    BotItem {
        section: 2,
        id: "ctx-bot-copy-id",
        label: "Copy conversation ID",
        icon: Icon::Copy,
        danger: false,
        kind: BotItemKind::Action(BotAction::CopyConversationId),
        shown: |bot| bot.bot_chat_id.is_some(),
    },
    BotItem {
        section: 3,
        id: "ctx-bot-hide",
        label: "Show in sidebar",
        icon: Icon::Eye,
        danger: false,
        kind: BotItemKind::Action(BotAction::Show),
        shown: |bot| bot.hidden,
    },
    BotItem {
        section: 3,
        id: "ctx-bot-hide",
        label: "Hide from sidebar",
        icon: Icon::EyeOff,
        danger: false,
        kind: BotItemKind::Action(BotAction::Hide),
        shown: |bot| !bot.hidden,
    },
    BotItem {
        section: 3,
        id: "ctx-bot-delete",
        label: "Delete",
        icon: Icon::Trash,
        danger: true,
        kind: BotItemKind::Action(BotAction::Delete),
        shown: |bot| !bot.pinned && !bot.is_default,
    },
];

pub(crate) fn build_bot_menu(
    bot: &BotSummary,
    sections: &[String],
    pointer: Point<Pixels>,
    on_action: BotActionHandler,
) -> ContextMenuState {
    let mut groups: [Vec<MenuEntry>; 4] = Default::default();
    for item in BOT_ITEMS.iter().filter(|item| (item.shown)(bot)) {
        groups[item.section].push(bot_entry(item, bot, sections, &on_action));
    }
    let width = if bot.pinned {
        tokens::MENU_PINNED_WIDTH
    } else {
        tokens::MENU_WIDTH
    };
    let sections = groups
        .into_iter()
        .filter(|items| !items.is_empty())
        .map(|items| MenuSection { items })
        .collect();
    ContextMenuState::at_pointer(pointer, width, sections)
}

fn bot_entry(
    item: &BotItem,
    bot: &BotSummary,
    sections: &[String],
    on_action: &BotActionHandler,
) -> MenuEntry {
    match &item.kind {
        BotItemKind::Action(action) => action_item(
            item.id,
            item.label,
            item.icon,
            item.danger,
            send(on_action, action.clone()),
        ),
        BotItemKind::MoveToSection => {
            move_to_section_entry(item, bot.section.as_deref(), sections, on_action)
        }
    }
}

fn send(on_action: &BotActionHandler, action: BotAction) -> ClickHandler {
    let on_action = on_action.clone();
    Rc::new(move |window, cx| on_action(action.clone(), window, cx))
}

pub(crate) struct ServerMenuCallbacks {
    pub on_settings: ClickHandler,
    pub on_reconnect: Option<ClickHandler>,
    pub on_sign_out: Option<ClickHandler>,
}

pub(crate) fn build_server_menu(
    anchor: Bounds<Pixels>,
    cb: ServerMenuCallbacks,
) -> ContextMenuState {
    let mut first = vec![action_item(
        "ctx-server-settings",
        "Settings",
        Icon::Gear,
        false,
        cb.on_settings,
    )];
    if let Some(on_reconnect) = cb.on_reconnect {
        first.push(action_item(
            "ctx-server-reconnect",
            "Reconnect",
            Icon::Refresh,
            false,
            on_reconnect,
        ));
    }
    let mut sections = vec![MenuSection { items: first }];
    if let Some(on_sign_out) = cb.on_sign_out {
        sections.push(MenuSection {
            items: vec![action_item(
                "ctx-server-sign-out",
                "Sign out",
                Icon::SignOut,
                false,
                on_sign_out,
            )],
        });
    }
    ContextMenuState::above(anchor, tokens::MENU_SERVER_WIDTH, sections)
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
    item: &BotItem,
    current: Option<&str>,
    sections: &[String],
    on_action: &BotActionHandler,
) -> MenuEntry {
    let mut items: Vec<SubmenuEntry> = sections
        .iter()
        .map(|name| SubmenuEntry {
            id: SharedString::from(format!("ctx-section-opt-{name}")),
            label: name.clone().into(),
            icon: None,
            checked: current == Some(name.as_str()),
            on_select: send(on_action, BotAction::MoveToSection(Some(name.clone()))),
        })
        .collect();
    items.push(SubmenuEntry {
        id: "ctx-section-new".into(),
        label: "New section".into(),
        icon: Some(Icon::Plus),
        checked: false,
        on_select: send(on_action, BotAction::NewSection),
    });
    if current.is_some() {
        items.push(SubmenuEntry {
            id: "ctx-section-remove".into(),
            label: "Remove from section".into(),
            icon: Some(Icon::Close),
            checked: false,
            on_select: send(on_action, BotAction::MoveToSection(None)),
        });
    }
    MenuEntry::Submenu {
        id: item.id.into(),
        label: item.label.into(),
        icon: item.icon,
        items,
    }
}

pub(crate) struct ChatMenuCallbacks {
    pub copy: Option<(ClickHandler, ClickHandler)>,
    pub on_rename: ClickHandler,
    pub on_pin_toggle: ClickHandler,
    pub on_unread_toggle: ClickHandler,
    pub on_delete: ClickHandler,
}

pub(crate) fn build_chat_menu(
    chat: &hermes_core::ChatSummary,
    pointer: Point<Pixels>,
    cb: ChatMenuCallbacks,
) -> ContextMenuState {
    let first = vec![
        action_item(
            "ctx-chat-rename",
            "Rename",
            Icon::Pencil,
            false,
            cb.on_rename,
        ),
        if chat.pinned {
            action_item(
                "ctx-chat-pin",
                "Unpin",
                Icon::PinOff,
                false,
                cb.on_pin_toggle,
            )
        } else {
            action_item("ctx-chat-pin", "Pin", Icon::Pin, false, cb.on_pin_toggle)
        },
        action_item(
            "ctx-chat-unread",
            if chat.unread {
                "Mark as read"
            } else {
                "Mark as unread"
            },
            Icon::Bell,
            false,
            cb.on_unread_toggle,
        ),
    ];
    let mut sections = vec![MenuSection { items: first }];
    if let Some((branch, export)) = cb.copy {
        sections.push(MenuSection {
            items: vec![
                action_item("ctx-chat-branch", "Branch chat", Icon::Copy, false, branch),
                action_item(
                    "ctx-chat-export",
                    "Export Markdown…",
                    Icon::File,
                    false,
                    export,
                ),
            ],
        });
    }
    if !chat.is_bot_chat {
        sections.push(MenuSection {
            items: vec![action_item(
                "ctx-chat-delete",
                "Delete",
                Icon::Trash,
                true,
                cb.on_delete,
            )],
        });
    }
    ContextMenuState::at_pointer(pointer, tokens::MENU_WIDTH, sections)
}

pub(crate) fn build_section_menu(
    pointer: Point<Pixels>,
    on_rename: ClickHandler,
    on_delete: ClickHandler,
) -> ContextMenuState {
    ContextMenuState::at_pointer(
        pointer,
        tokens::MENU_WIDTH,
        vec![MenuSection {
            items: vec![
                action_item(
                    "ctx-section-rename",
                    "Rename section",
                    Icon::Pencil,
                    false,
                    on_rename,
                ),
                action_item(
                    "ctx-section-delete",
                    "Delete section",
                    Icon::Trash,
                    true,
                    on_delete,
                ),
            ],
        }],
    )
}
