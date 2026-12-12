use std::rc::Rc;
use std::time::Duration;

use gpui_kit::{
    base::motion::{MotionStatus, Transition, TransitionState},
    prelude::FluentBuilder as _,
    *,
};

use crate::icon::{Icon, icon};
use crate::motion::{RoundButton, round_button};
use crate::sidebar::ClickHandler;
use crate::tokens::px;
use crate::tokens::{self, Appearance, Palette};
use crate::window::ToggleSidebar;

actions!(
    hermes_ui,
    [
        OpenPalette,
        SearchBots,
        FindInChat,
        FindNext,
        FindPrevious,
        PreviousChat,
        NextChat,
        GoBack,
        GoForward,
        ToggleRead,
        OpenSkills,
        NewBotAction,
        NewChatAction,
        FocusComposer,
        ToggleDetails,
        OpenSettings,
        OpenShortcuts,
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
        ZoomIn,
        ZoomOut,
        ResetZoom,
        DismissOverlay,
        CloseWindow,
        PageUp,
        PageDown,
        ScrollToTop,
        ScrollToBottom,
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
    FindInChat,
    FindNext,
    FindPrevious,
    PreviousChat,
    NextChat,
    GoBack,
    GoForward,
    ToggleRead,
    OpenSkills,
    OpenPalette,
    SearchBots,
    NewBot,
    NewChat,
    SelectBotRange,
    ToggleSidebar,
    OpenSettings,
    OpenShortcuts,
    FocusComposer,
    PreviousBot,
    NextBot,
    ToggleDetails,
    DismissOverlay,
    ZoomIn,
    ZoomOut,
    ResetZoom,
    CloseWindow,
    PageUp,
    PageDown,
    ScrollToTop,
    ScrollToBottom,
}

impl ShortcutId {
    pub const fn slug(self) -> &'static str {
        match self {
            Self::OpenPalette => "open-palette",
            Self::SearchBots => "search-bots",
            Self::FindInChat => "find-in-chat",
            Self::FindNext => "find-next",
            Self::FindPrevious => "find-previous",
            Self::PreviousChat => "previous-chat",
            Self::NextChat => "next-chat",
            Self::GoBack => "go-back",
            Self::GoForward => "go-forward",
            Self::ToggleRead => "toggle-read",
            Self::OpenSkills => "open-skills",
            Self::NewBot => "new-bot",
            Self::NewChat => "new-chat",
            Self::SelectBotRange => "select-bot",
            Self::ToggleSidebar => "toggle-sidebar",
            Self::OpenSettings => "open-settings",
            Self::OpenShortcuts => "open-shortcuts",
            Self::FocusComposer => "focus-composer",
            Self::PreviousBot => "previous-bot",
            Self::NextBot => "next-bot",
            Self::ToggleDetails => "toggle-details",
            Self::DismissOverlay => "dismiss-overlay",
            Self::ZoomIn => "zoom-in",
            Self::ZoomOut => "zoom-out",
            Self::ResetZoom => "reset-zoom",
            Self::CloseWindow => "close-window",
            Self::PageUp => "page-up",
            Self::PageDown => "page-down",
            Self::ScrollToTop => "scroll-to-top",
            Self::ScrollToBottom => "scroll-to-bottom",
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
    pub menu: Option<(MenuSection, &'static str)>,
    pub input_context: Option<&'static str>,
    pub global_context: bool,
}

const fn row(
    id: ShortcutId,
    group: ShortcutGroup,
    label: &'static str,
    display_keys: &'static [&'static str],
    keystrokes: &'static [&'static str],
    menu: (MenuSection, &'static str),
) -> ShortcutRow {
    ShortcutRow {
        id,
        group,
        label,
        display_keys,
        keystrokes,
        menu: Some(menu),
        input_context: None,
        global_context: false,
    }
}

const fn over_input(row: ShortcutRow) -> ShortcutRow {
    ShortcutRow {
        input_context: Some("BotWindow && Input"),
        ..row
    }
}

const fn global(row: ShortcutRow) -> ShortcutRow {
    ShortcutRow {
        global_context: true,
        ..row
    }
}

const fn scroll(
    id: ShortcutId,
    label: &'static str,
    display_keys: &'static [&'static str],
    keystrokes: &'static [&'static str],
) -> ShortcutRow {
    ShortcutRow {
        id,
        group: ShortcutGroup::Chat,
        label,
        display_keys,
        keystrokes,
        menu: None,
        input_context: Some("ComposerOneLine > Input"),
        global_context: false,
    }
}

pub const SHORTCUTS: &[ShortcutRow] = &[
    over_input(row(
        ShortcutId::FindInChat,
        ShortcutGroup::Chat,
        "Find in chat",
        &["⌘", "F"],
        &["cmd-f"],
        (MenuSection::Edit, "Find in Chat"),
    )),
    over_input(row(
        ShortcutId::FindNext,
        ShortcutGroup::Chat,
        "Next match",
        &["⌘", "G"],
        &["cmd-g"],
        (MenuSection::Edit, "Find Next"),
    )),
    over_input(row(
        ShortcutId::FindPrevious,
        ShortcutGroup::Chat,
        "Previous match",
        &["⌘", "⇧", "G"],
        &["cmd-shift-g"],
        (MenuSection::Edit, "Find Previous"),
    )),
    over_input(row(
        ShortcutId::GoBack,
        ShortcutGroup::Navigation,
        "Go back",
        &["⌃", "["],
        &["ctrl-["],
        (MenuSection::Bot, "Go Back"),
    )),
    over_input(row(
        ShortcutId::GoForward,
        ShortcutGroup::Navigation,
        "Go forward",
        &["⌃", "]"],
        &["ctrl-]"],
        (MenuSection::Bot, "Go Forward"),
    )),
    over_input(row(
        ShortcutId::PreviousChat,
        ShortcutGroup::Navigation,
        "Previous chat",
        &["⌘", "⇧", "["],
        &["cmd-shift-["],
        (MenuSection::Bot, "Previous Chat"),
    )),
    over_input(row(
        ShortcutId::NextChat,
        ShortcutGroup::Navigation,
        "Next chat",
        &["⌘", "⇧", "]"],
        &["cmd-shift-]"],
        (MenuSection::Bot, "Next Chat"),
    )),
    over_input(row(
        ShortcutId::ToggleRead,
        ShortcutGroup::Chat,
        "Mark read/unread",
        &["⌘", "⇧", "U"],
        &["cmd-shift-u"],
        (MenuSection::Bot, "Mark Read/Unread"),
    )),
    over_input(row(
        ShortcutId::OpenSkills,
        ShortcutGroup::Panels,
        "Open skills",
        &["⌘", "⇧", "S"],
        &["cmd-shift-s"],
        (MenuSection::View, "Open Skills"),
    )),
    over_input(row(
        ShortcutId::SearchBots,
        ShortcutGroup::Essentials,
        "Search Bots",
        &["⌘", "⇧", "F"],
        &["cmd-shift-f"],
        (MenuSection::Edit, "Search Bots"),
    )),
    over_input(row(
        ShortcutId::OpenPalette,
        ShortcutGroup::Essentials,
        "Command palette",
        &["⌘", "K"],
        &["cmd-k"],
        (MenuSection::View, "Command Palette"),
    )),
    row(
        ShortcutId::NewBot,
        ShortcutGroup::Essentials,
        "New Bot",
        &["⌘", "N"],
        &["cmd-n"],
        (MenuSection::File, "New Bot"),
    ),
    row(
        ShortcutId::NewChat,
        ShortcutGroup::Essentials,
        "New chat",
        &["⌘", "T"],
        &["cmd-t"],
        (MenuSection::File, "New Chat"),
    ),
    row(
        ShortcutId::OpenSettings,
        ShortcutGroup::Essentials,
        "Settings",
        &["⌘", ","],
        &["cmd-,"],
        (MenuSection::App, "Settings..."),
    ),
    row(
        ShortcutId::OpenShortcuts,
        ShortcutGroup::Essentials,
        "Keyboard shortcuts",
        &["⌘", "/"],
        &["cmd-/"],
        (MenuSection::Help, "Keyboard Shortcuts"),
    ),
    over_input(row(
        ShortcutId::FocusComposer,
        ShortcutGroup::Chat,
        "Focus chat box",
        &["⌘", "I"],
        &["cmd-i"],
        (MenuSection::Edit, "Focus Chat Box"),
    )),
    scroll(ShortcutId::PageUp, "Page up", &["⇞"], &["pageup"]),
    scroll(ShortcutId::PageDown, "Page down", &["⇟"], &["pagedown"]),
    scroll(
        ShortcutId::ScrollToTop,
        "Top of chat",
        &["⌘", "↑"],
        &["home", "cmd-up"],
    ),
    scroll(
        ShortcutId::ScrollToBottom,
        "Bottom of chat",
        &["⌘", "↓"],
        &["end", "cmd-down"],
    ),
    row(
        ShortcutId::SelectBotRange,
        ShortcutGroup::Navigation,
        "Go to Bot",
        &["⌘", "1–9"],
        &[
            "cmd-1", "cmd-2", "cmd-3", "cmd-4", "cmd-5", "cmd-6", "cmd-7", "cmd-8", "cmd-9",
        ],
        (MenuSection::Bot, "Go to Bot"),
    ),
    over_input(row(
        ShortcutId::PreviousBot,
        ShortcutGroup::Navigation,
        "Previous Bot",
        &["⌘", "["],
        &["cmd-["],
        (MenuSection::Bot, "Previous Bot"),
    )),
    over_input(row(
        ShortcutId::NextBot,
        ShortcutGroup::Navigation,
        "Next Bot",
        &["⌘", "]"],
        &["cmd-]"],
        (MenuSection::Bot, "Next Bot"),
    )),
    over_input(row(
        ShortcutId::ToggleDetails,
        ShortcutGroup::Panels,
        "Details",
        &["⌘", "⇧", "I"],
        &["cmd-shift-i"],
        (MenuSection::View, "Toggle Details"),
    )),
    row(
        ShortcutId::ToggleSidebar,
        ShortcutGroup::Panels,
        "Compact sidebar",
        &["⌘", "B"],
        &["cmd-b"],
        (MenuSection::View, "Compact Sidebar"),
    ),
    row(
        ShortcutId::DismissOverlay,
        ShortcutGroup::Panels,
        "Close overlay",
        &["Esc"],
        &["escape"],
        (MenuSection::Window, "Close Overlay"),
    ),
    over_input(row(
        ShortcutId::ResetZoom,
        ShortcutGroup::Window,
        "Actual size",
        &["⌘", "0"],
        &["cmd-0"],
        (MenuSection::View, "Actual Size"),
    )),
    over_input(row(
        ShortcutId::ZoomIn,
        ShortcutGroup::Window,
        "Zoom in",
        &["⌘", "+"],
        &["cmd-=", "cmd-+"],
        (MenuSection::View, "Zoom In"),
    )),
    over_input(row(
        ShortcutId::ZoomOut,
        ShortcutGroup::Window,
        "Zoom out",
        &["⌘", "−"],
        &["cmd--"],
        (MenuSection::View, "Zoom Out"),
    )),
    global(row(
        ShortcutId::CloseWindow,
        ShortcutGroup::Window,
        "Close window",
        &["⌘", "W"],
        &["cmd-w"],
        (MenuSection::File, "Close Window"),
    )),
];

pub fn action_for(id: ShortcutId, slot: usize) -> Box<dyn Action> {
    match id {
        ShortcutId::OpenPalette => Box::new(OpenPalette),
        ShortcutId::SearchBots => Box::new(SearchBots),
        ShortcutId::FindInChat => Box::new(FindInChat),
        ShortcutId::FindNext => Box::new(FindNext),
        ShortcutId::FindPrevious => Box::new(FindPrevious),
        ShortcutId::PreviousChat => Box::new(PreviousChat),
        ShortcutId::NextChat => Box::new(NextChat),
        ShortcutId::GoBack => Box::new(GoBack),
        ShortcutId::GoForward => Box::new(GoForward),
        ShortcutId::ToggleRead => Box::new(ToggleRead),
        ShortcutId::OpenSkills => Box::new(OpenSkills),
        ShortcutId::NewBot => Box::new(NewBotAction),
        ShortcutId::NewChat => Box::new(NewChatAction),
        ShortcutId::SelectBotRange => select_bot_action(slot),
        ShortcutId::ToggleSidebar => Box::new(ToggleSidebar),
        ShortcutId::OpenSettings => Box::new(OpenSettings),
        ShortcutId::OpenShortcuts => Box::new(OpenShortcuts),
        ShortcutId::FocusComposer => Box::new(FocusComposer),
        ShortcutId::PreviousBot => Box::new(PreviousBot),
        ShortcutId::NextBot => Box::new(NextBot),
        ShortcutId::ToggleDetails => Box::new(ToggleDetails),
        ShortcutId::DismissOverlay => Box::new(DismissOverlay),
        ShortcutId::ZoomIn => Box::new(ZoomIn),
        ShortcutId::ZoomOut => Box::new(ZoomOut),
        ShortcutId::ResetZoom => Box::new(ResetZoom),
        ShortcutId::CloseWindow => Box::new(CloseWindow),
        ShortcutId::PageUp => Box::new(PageUp),
        ShortcutId::PageDown => Box::new(PageDown),
        ShortcutId::ScrollToTop => Box::new(ScrollToTop),
        ShortcutId::ScrollToBottom => Box::new(ScrollToBottom),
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

pub fn key_bindings(cx: &App) -> Vec<KeyBinding> {
    let window_context = KeyBindingContextPredicate::parse("BotWindow")
        .ok()
        .map(Rc::new);
    let mut bindings = Vec::new();
    for row in SHORTCUTS {
        let mut contexts = vec![if row.global_context {
            None
        } else {
            window_context.clone()
        }];
        if let Some(input) = row.input_context {
            contexts.push(KeyBindingContextPredicate::parse(input).ok().map(Rc::new));
        }
        for (slot, keystroke) in row.keystrokes.iter().enumerate() {
            for context in &contexts {
                bindings.extend(
                    KeyBinding::load(
                        keystroke,
                        action_for(row.id, slot),
                        context.clone(),
                        false,
                        None,
                        cx,
                    )
                    .ok(),
                );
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
        let Some((_, label)) = row.menu.filter(|(menu, _)| *menu == section) else {
            continue;
        };
        if row.id == ShortcutId::SelectBotRange {
            let sub_items: Vec<MenuItem> = (0..row.keystrokes.len())
                .map(|slot| boxed_menu_item(format!("Bot {}", slot + 1), select_bot_action(slot)))
                .collect();
            items.push(MenuItem::submenu(Menu::new(label).items(sub_items)));
        } else {
            items.push(boxed_menu_item(label, action_for(row.id, 0)));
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
        let viewport = tokens::unzoom_size(window.viewport_size());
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
