use gpui_kit::base::input::{Copy, Cut, Paste, Redo, SelectAll, Undo};
use gpui_kit::*;
use hermes_ui::{BotWindow, NewChat, ToggleSidebar};

use crate::app::in_active_window;

actions!(
    hermes_bot,
    [
        Quit,
        Hide,
        HideOthers,
        ShowAll,
        NewBot,
        OpenSettings,
        CloseWindow,
        Minimize,
        Zoom
    ]
);

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-h", Hide, None),
        KeyBinding::new("alt-cmd-h", HideOthers, None),
        KeyBinding::new("cmd-n", NewBot, None),
        KeyBinding::new("cmd-,", OpenSettings, None),
        KeyBinding::new("cmd-w", CloseWindow, None),
        KeyBinding::new("cmd-m", Minimize, None),
    ]);
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.on_action(|_: &NewBot, cx| in_active_window(cx, BotWindow::new_bot));
    cx.on_action(|_: &OpenSettings, cx| {
        in_active_window(cx, |view, _, cx| view.show_settings(cx));
    });
    cx.on_action(|_: &CloseWindow, cx| in_window(cx, Window::remove_window));
    cx.on_action(|_: &Minimize, cx| in_window(cx, |window| window.minimize_window()));
    cx.on_action(|_: &Zoom, cx| in_window(cx, |window| window.zoom_window()));
    cx.set_menus([
        Menu::new("Hermes").items([
            MenuItem::action("Settings...", OpenSettings),
            MenuItem::separator(),
            MenuItem::action("Hide Hermes", Hide),
            MenuItem::action("Hide Others", HideOthers),
            MenuItem::action("Show All", ShowAll),
            MenuItem::separator(),
            MenuItem::action("Quit Hermes", Quit),
        ]),
        Menu::new("File").items([
            MenuItem::action("New Bot", NewBot),
            MenuItem::action("New Chat", NewChat),
            MenuItem::separator(),
            MenuItem::action("Close Window", CloseWindow),
        ]),
        Menu::new("Edit").items([
            MenuItem::os_action("Undo", Undo, OsAction::Undo),
            MenuItem::os_action("Redo", Redo, OsAction::Redo),
            MenuItem::separator(),
            MenuItem::os_action("Cut", Cut, OsAction::Cut),
            MenuItem::os_action("Copy", Copy, OsAction::Copy),
            MenuItem::os_action("Paste", Paste, OsAction::Paste),
            MenuItem::os_action("Select All", SelectAll, OsAction::SelectAll),
        ]),
        Menu::new("View").items([MenuItem::action("Compact Sidebar", ToggleSidebar)]),
        Menu::new("Window").items([
            MenuItem::action("Minimize", Minimize),
            MenuItem::action("Zoom", Zoom),
        ]),
    ]);
}

fn in_window(cx: &mut App, act: impl FnOnce(&mut Window)) {
    if let Some(active) = cx.active_window() {
        let _ = cx.update_window(active, |_, window, _| act(window));
    }
}
