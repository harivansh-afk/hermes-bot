use std::time::Duration;

use gpui_kit::{
    base::motion::{MotionStatus, Transition, TransitionState},
    prelude::FluentBuilder as _,
    *,
};

use crate::icon::{Icon, icon};
use crate::motion::{RoundButton, round_button};
use crate::sidebar::ClickHandler;
use crate::tokens::{self, Appearance, Palette};
use crate::window::ToggleSidebar;

actions!(
    hermes_ui,
    [
        OpenPalette,
        NewBotAction,
        NewChatAction,
        ToggleDetails,
        OpenSettings,
        OpenShortcuts,
        FocusSearch,
        PreviousBot,
        NextBot,
        SelectBot1,
        SelectBot2,
        SelectBot3,
        SelectBot4,
        SelectBot5,
        SelectBot6,
        SelectBot7,
        SelectBot8,
        SelectBot9,
        DismissOverlay,
        CloseWindow,
    ]
);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortcutGroup {
    Essentials,
    Chat,
    Navigation,
    Panels,
    Window,
}

impl ShortcutGroup {
    pub const fn title(self) -> &'static str {
        match self {
            Self::Essentials => "Essentials",
            Self::Chat => "Chat",
            Self::Navigation => "Navigation",
            Self::Panels => "Panels",
            Self::Window => "Window",
        }
    }

    pub const fn slug(self) -> &'static str {
        match self {
            Self::Essentials => "essentials",
            Self::Chat => "chat",
            Self::Navigation => "navigation",
            Self::Panels => "panels",
            Self::Window => "window",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuSection {
    App,
    File,
    Edit,
    View,
    Bot,
    Window,
    Help,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortcutId {
    OpenPalette,
    NewBot,
    NewChat,
    SelectBotRange,
    ToggleSidebar,
    OpenSettings,
    OpenShortcuts,
    FocusSearch,
    PreviousBot,
    NextBot,
    ToggleDetails,
    DismissOverlay,
    CloseWindow,
}

impl ShortcutId {
    pub const fn slug(self) -> &'static str {
        match self {
            Self::OpenPalette => "open-palette",
            Self::NewBot => "new-bot",
            Self::NewChat => "new-chat",
            Self::SelectBotRange => "select-bot",
            Self::ToggleSidebar => "toggle-sidebar",
            Self::OpenSettings => "open-settings",
            Self::OpenShortcuts => "open-shortcuts",
            Self::FocusSearch => "focus-search",
            Self::PreviousBot => "previous-bot",
            Self::NextBot => "next-bot",
            Self::ToggleDetails => "toggle-details",
            Self::DismissOverlay => "dismiss-overlay",
            Self::CloseWindow => "close-window",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShortcutRow {
    pub id: ShortcutId,
    pub group: ShortcutGroup,
    pub label: &'static str,
    pub display_keys: &'static [&'static str],
    pub keystrokes: &'static [&'static str],
    pub menu_section: MenuSection,
    pub menu_label: &'static str,
    pub override_input: bool,
    pub global_context: bool,
}

pub const SHORTCUTS: &[ShortcutRow] = &[
    ShortcutRow {
        id: ShortcutId::OpenPalette,
        group: ShortcutGroup::Essentials,
        label: "Command palette",
        display_keys: &["⌘", "K"],
        keystrokes: &["cmd-k"],
        menu_section: MenuSection::View,
        menu_label: "Command Palette",
        override_input: false,
        global_context: false,
    },
    ShortcutRow {
        id: ShortcutId::NewBot,
        group: ShortcutGroup::Essentials,
        label: "New Bot",
        display_keys: &["⌘", "N"],
        keystrokes: &["cmd-n"],
        menu_section: MenuSection::File,
        menu_label: "New Bot",
        override_input: false,
        global_context: false,
    },
    ShortcutRow {
        id: ShortcutId::NewChat,
        group: ShortcutGroup::Essentials,
        label: "New chat",
        display_keys: &["⌘", "T"],
        keystrokes: &["cmd-t"],
        menu_section: MenuSection::File,
        menu_label: "New Chat",
        override_input: false,
        global_context: false,
    },
    ShortcutRow {
        id: ShortcutId::SelectBotRange,
        group: ShortcutGroup::Essentials,
        label: "Go to Bot",
        display_keys: &["⌘", "1–9"],
        keystrokes: &[
            "cmd-1", "cmd-2", "cmd-3", "cmd-4", "cmd-5", "cmd-6", "cmd-7", "cmd-8", "cmd-9",
        ],
        menu_section: MenuSection::Bot,
        menu_label: "Go to Bot",
        override_input: false,
        global_context: false,
    },
    ShortcutRow {
        id: ShortcutId::ToggleSidebar,
        group: ShortcutGroup::Essentials,
        label: "Compact sidebar",
        display_keys: &["⌘", "B"],
        keystrokes: &["cmd-b"],
        menu_section: MenuSection::View,
        menu_label: "Compact Sidebar",
        override_input: false,
        global_context: false,
    },
    ShortcutRow {
        id: ShortcutId::OpenSettings,
        group: ShortcutGroup::Essentials,
        label: "Settings",
        display_keys: &["⌘", ","],
        keystrokes: &["cmd-,"],
        menu_section: MenuSection::App,
        menu_label: "Settings...",
        override_input: false,
        global_context: false,
    },
    ShortcutRow {
        id: ShortcutId::OpenShortcuts,
        group: ShortcutGroup::Essentials,
        label: "Keyboard shortcuts",
        display_keys: &["⌘", "/"],
        keystrokes: &["cmd-/"],
        menu_section: MenuSection::Help,
        menu_label: "Keyboard Shortcuts",
        override_input: false,
        global_context: false,
    },
    ShortcutRow {
        id: ShortcutId::FocusSearch,
        group: ShortcutGroup::Chat,
        label: "Search",
        display_keys: &["⌘", "F"],
        keystrokes: &["cmd-f"],
        menu_section: MenuSection::Edit,
        menu_label: "Find",
        override_input: true,
        global_context: false,
    },
    ShortcutRow {
        id: ShortcutId::PreviousBot,
        group: ShortcutGroup::Navigation,
        label: "Previous Bot",
        display_keys: &["⌘", "["],
        keystrokes: &["cmd-["],
        menu_section: MenuSection::Bot,
        menu_label: "Previous Bot",
        override_input: true,
        global_context: false,
    },
    ShortcutRow {
        id: ShortcutId::NextBot,
        group: ShortcutGroup::Navigation,
        label: "Next Bot",
        display_keys: &["⌘", "]"],
        keystrokes: &["cmd-]"],
        menu_section: MenuSection::Bot,
        menu_label: "Next Bot",
        override_input: true,
        global_context: false,
    },
    ShortcutRow {
        id: ShortcutId::ToggleDetails,
        group: ShortcutGroup::Panels,
        label: "Details",
        display_keys: &["⌘", "I"],
        keystrokes: &["cmd-i"],
        menu_section: MenuSection::View,
        menu_label: "Toggle Details",
        override_input: false,
        global_context: false,
    },
    ShortcutRow {
        id: ShortcutId::DismissOverlay,
        group: ShortcutGroup::Panels,
        label: "Close overlay",
        display_keys: &["Esc"],
        keystrokes: &["escape"],
        menu_section: MenuSection::Window,
        menu_label: "Close Overlay",
        override_input: false,
        global_context: false,
    },
    ShortcutRow {
        id: ShortcutId::CloseWindow,
        group: ShortcutGroup::Window,
        label: "Close window",
        display_keys: &["⌘", "W"],
        keystrokes: &["cmd-w"],
        menu_section: MenuSection::File,
        menu_label: "Close Window",
        override_input: false,
        global_context: true,
    },
];

pub fn action_for(id: ShortcutId, slot: usize) -> Box<dyn Action> {
    match id {
        ShortcutId::OpenPalette => Box::new(OpenPalette),
        ShortcutId::NewBot => Box::new(NewBotAction),
        ShortcutId::NewChat => Box::new(NewChatAction),
        ShortcutId::SelectBotRange => select_bot_action(slot),
        ShortcutId::ToggleSidebar => Box::new(ToggleSidebar),
        ShortcutId::OpenSettings => Box::new(OpenSettings),
        ShortcutId::OpenShortcuts => Box::new(OpenShortcuts),
        ShortcutId::FocusSearch => Box::new(FocusSearch),
        ShortcutId::PreviousBot => Box::new(PreviousBot),
        ShortcutId::NextBot => Box::new(NextBot),
        ShortcutId::ToggleDetails => Box::new(ToggleDetails),
        ShortcutId::DismissOverlay => Box::new(DismissOverlay),
        ShortcutId::CloseWindow => Box::new(CloseWindow),
    }
}

fn select_bot_action(slot: usize) -> Box<dyn Action> {
    match slot {
        0 => Box::new(SelectBot1),
        1 => Box::new(SelectBot2),
        2 => Box::new(SelectBot3),
        3 => Box::new(SelectBot4),
        4 => Box::new(SelectBot5),
        5 => Box::new(SelectBot6),
        6 => Box::new(SelectBot7),
        7 => Box::new(SelectBot8),
        _ => Box::new(SelectBot9),
    }
}

fn make_binding(
    id: ShortcutId,
    slot: usize,
    keystroke: &'static str,
    context: Option<&str>,
) -> KeyBinding {
    match id {
        ShortcutId::OpenPalette => KeyBinding::new(keystroke, OpenPalette, context),
        ShortcutId::NewBot => KeyBinding::new(keystroke, NewBotAction, context),
        ShortcutId::NewChat => KeyBinding::new(keystroke, NewChatAction, context),
        ShortcutId::SelectBotRange => select_bot_binding(slot, keystroke, context),
        ShortcutId::ToggleSidebar => KeyBinding::new(keystroke, ToggleSidebar, context),
        ShortcutId::OpenSettings => KeyBinding::new(keystroke, OpenSettings, context),
        ShortcutId::OpenShortcuts => KeyBinding::new(keystroke, OpenShortcuts, context),
        ShortcutId::FocusSearch => KeyBinding::new(keystroke, FocusSearch, context),
        ShortcutId::PreviousBot => KeyBinding::new(keystroke, PreviousBot, context),
        ShortcutId::NextBot => KeyBinding::new(keystroke, NextBot, context),
        ShortcutId::ToggleDetails => KeyBinding::new(keystroke, ToggleDetails, context),
        ShortcutId::DismissOverlay => KeyBinding::new(keystroke, DismissOverlay, context),
        ShortcutId::CloseWindow => KeyBinding::new(keystroke, CloseWindow, context),
    }
}

fn select_bot_binding(slot: usize, keystroke: &'static str, context: Option<&str>) -> KeyBinding {
    match slot {
        0 => KeyBinding::new(keystroke, SelectBot1, context),
        1 => KeyBinding::new(keystroke, SelectBot2, context),
        2 => KeyBinding::new(keystroke, SelectBot3, context),
        3 => KeyBinding::new(keystroke, SelectBot4, context),
        4 => KeyBinding::new(keystroke, SelectBot5, context),
        5 => KeyBinding::new(keystroke, SelectBot6, context),
        6 => KeyBinding::new(keystroke, SelectBot7, context),
        7 => KeyBinding::new(keystroke, SelectBot8, context),
        _ => KeyBinding::new(keystroke, SelectBot9, context),
    }
}

pub fn key_bindings() -> Vec<KeyBinding> {
    let mut bindings = Vec::new();
    for row in SHORTCUTS {
        let context = if row.global_context {
            None
        } else {
            Some("BotWindow")
        };
        for (slot, keystroke) in row.keystrokes.iter().enumerate() {
            bindings.push(make_binding(row.id, slot, keystroke, context));
            if row.override_input {
                bindings.push(make_binding(
                    row.id,
                    slot,
                    keystroke,
                    Some("BotWindow && Input"),
                ));
            }
        }
    }
    bindings
}

fn boxed_menu_item(name: impl Into<SharedString>, action: Box<dyn Action>) -> MenuItem {
    MenuItem::Action {
        name: name.into(),
        action,
        os_action: None,
        checked: false,
        disabled: false,
    }
}

pub fn menu_items_for(section: MenuSection) -> Vec<MenuItem> {
    let mut items = Vec::new();
    for row in SHORTCUTS {
        if row.menu_section != section {
            continue;
        }
        if row.id == ShortcutId::SelectBotRange {
            let sub_items: Vec<MenuItem> = (0..row.keystrokes.len())
                .map(|slot| boxed_menu_item(format!("Bot {}", slot + 1), select_bot_action(slot)))
                .collect();
            items.push(MenuItem::submenu(
                Menu::new(row.menu_label).items(sub_items),
            ));
        } else {
            items.push(boxed_menu_item(row.menu_label, action_for(row.id, 0)));
        }
    }
    items
}

pub(crate) struct ShortcutsSheet {
    appearance: Appearance,
    open: bool,
    motion: TransitionState<f32>,
    focus_handle: FocusHandle,
    on_close: ClickHandler,
    on_exited: ClickHandler,
}

impl ShortcutsSheet {
    pub(crate) fn new(
        appearance: Appearance,
        on_close: ClickHandler,
        on_exited: ClickHandler,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        let motion = TransitionState::default();
        let _ = motion.sample(0.0, Transition::new(Duration::ZERO), window, cx);
        Self {
            appearance,
            open: true,
            motion,
            focus_handle,
            on_close,
            on_exited,
        }
    }

    pub(crate) fn begin_close(&mut self, cx: &mut Context<Self>) {
        if !self.open {
            return;
        }
        self.open = false;
        cx.notify();
    }

    pub(crate) fn set_appearance(&mut self, appearance: Appearance, cx: &mut Context<Self>) {
        self.appearance = appearance;
        cx.notify();
    }
}

impl Render for ShortcutsSheet {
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
        let viewport = window.viewport_size();
        let win_w: f32 = viewport.width.into();
        let win_h: f32 = viewport.height.into();
        let card_w = tokens::SHORTCUTS_WIDTH.min((win_w - 32.0).max(280.0)) * scale;
        let max_h = tokens::SHORTCUTS_MAX_HEIGHT.min((win_h - 64.0).max(240.0));
        let single_col = win_w < tokens::SHORTCUTS_SINGLE_COL_BREAKPOINT;

        let close_btn = round_button(
            RoundButton {
                id: "shortcuts-close",
                label: "Close".into(),
                size: tokens::COMPOSER_BUTTON_SIZE,
                bg: transparent_black(),
                hover_bg: rgba(palette.bg_hover).into(),
                border: None,
                shadows: Vec::new(),
                enabled: true,
            },
            icon(
                Icon::Close,
                tokens::CLOSE_ICON_SIZE,
                tokens::CLOSE_ICON_SIZE,
                rgba(palette.icon_secondary),
            ),
            Some({
                let on_close = self.on_close.clone();
                Box::new(move |window, cx| on_close(window, cx))
            }),
            window,
            cx,
        );

        let left_groups = [ShortcutGroup::Essentials, ShortcutGroup::Chat];
        let right_groups = [
            ShortcutGroup::Navigation,
            ShortcutGroup::Panels,
            ShortcutGroup::Window,
        ];
        let body = if single_col {
            div()
                .flex()
                .flex_col()
                .gap(px(tokens::SHORTCUTS_GROUP_GAP))
                .children(
                    left_groups
                        .into_iter()
                        .chain(right_groups)
                        .map(|group| render_group(group, palette)),
                )
        } else {
            div()
                .flex()
                .flex_row()
                .items_start()
                .gap(px(tokens::SHORTCUTS_COL_GAP))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(tokens::SHORTCUTS_GROUP_GAP))
                        .children(
                            left_groups
                                .into_iter()
                                .map(|group| render_group(group, palette)),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(tokens::SHORTCUTS_GROUP_GAP))
                        .children(
                            right_groups
                                .into_iter()
                                .map(|group| render_group(group, palette)),
                        ),
                )
        };

        let escape = self.on_close.clone();
        let dismiss = self.on_close.clone();

        div()
            .id("shortcuts-sheet")
            .test_support()
            .role(Role::Dialog)
            .aria_label("Keyboard shortcuts")
            .track_focus(&self.focus_handle)
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(palette.bg_scrim))
            .opacity(progress)
            .capture_key_down(move |event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    escape(window, cx);
                }
            })
            .on_mouse_down(MouseButton::Left, move |_, window, cx| dismiss(window, cx))
            .child(
                div()
                    .id("shortcuts-card")
                    .test_support()
                    .w(px(card_w))
                    .max_h(px(max_h))
                    .rounded(px(tokens::RADIUS_OVERLAY))
                    .bg(rgb(palette.bg_elevated))
                    .border(px(tokens::BORDER_HAIRLINE))
                    .border_color(rgba(palette.border_secondary))
                    .shadow(tokens::modal_shadows(palette))
                    .p(px(tokens::SHORTCUTS_PAD))
                    .flex()
                    .flex_col()
                    .gap(px(tokens::SHORTCUTS_GROUP_GAP))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .id("shortcuts-title")
                                    .test_support()
                                    .text_size(px(tokens::FONT_SIZE_LG))
                                    .line_height(px(tokens::LINE_HEIGHT_LG))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(palette.text_primary))
                                    .child("Keyboard shortcuts"),
                            )
                            .child(close_btn),
                    )
                    .child(
                        div()
                            .id("shortcuts-body")
                            .test_support()
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .child(body),
                    ),
            )
            .into_any_element()
    }
}

fn render_group(group: ShortcutGroup, palette: Palette) -> impl IntoElement {
    let rows = SHORTCUTS.iter().filter(|row| row.group == group);
    div()
        .id(SharedString::from(format!(
            "shortcuts-group-{}",
            group.slug()
        )))
        .test_support()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(
            div()
                .text_size(px(tokens::FONT_SIZE_XS))
                .line_height(px(tokens::LINE_HEIGHT_XS))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgba(palette.text_tertiary))
                .pb(px(2.0))
                .child(group.title()),
        )
        .children(rows.map(|row| render_row(row, palette)))
}

fn render_row(row: &ShortcutRow, palette: Palette) -> impl IntoElement {
    let keycaps = row.display_keys.iter().map(|key| {
        div()
            .px(px(tokens::SHORTCUTS_KEYCAP_PAD_X))
            .py(px(tokens::SHORTCUTS_KEYCAP_PAD_Y))
            .rounded(px(tokens::RADIUS_SM))
            .bg(rgba(palette.bg_secondary))
            .border(px(tokens::BORDER_HAIRLINE))
            .border_color(rgba(palette.border_tertiary))
            .text_size(px(tokens::FONT_SIZE_XS))
            .line_height(px(tokens::LINE_HEIGHT_XS))
            .font_weight(FontWeight::MEDIUM)
            .text_color(rgba(palette.text_secondary))
            .child(*key)
    });
    let label_keys = row.display_keys.join("");
    div()
        .id(SharedString::from(format!(
            "shortcuts-row-{}",
            row.id.slug()
        )))
        .test_support()
        .role(Role::ListItem)
        .aria_label(format!("{}, {label_keys}", row.label))
        .w_full()
        .min_h(px(tokens::SHORTCUTS_ROW_HEIGHT))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(
            div()
                .text_size(px(tokens::FONT_SIZE_SM))
                .line_height(px(tokens::LINE_HEIGHT_SM))
                .text_color(rgb(palette.text_primary))
                .when(!row.label.is_empty(), |d| d.child(row.label)),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(3.0))
                .children(keycaps),
        )
}
