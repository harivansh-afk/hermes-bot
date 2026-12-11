use gpui_kit::base::input::{Copy, Cut, Paste, Redo, SelectAll, Undo};
use gpui_kit::*;
use hermes_ui::{
    BotWindow, SettingsTab, ToggleSidebar,
    shortcuts::{
        CloseWindow, DismissOverlay, FocusComposer, MenuSection, NewBotAction, NewChatAction,
        NextBot, OpenPalette, OpenSettings, OpenShortcuts, PreviousBot, ResetZoom, SearchBots,
        SelectBot1, SelectBot2, SelectBot3, SelectBot4, SelectBot5, SelectBot6, SelectBot7,
        SelectBot8, SelectBot9, ToggleDetails, ZoomIn, ZoomOut, key_bindings, menu_items_for,
    },
};

use crate::app::in_active_window;
use crate::wire_palette;

actions!(
    hermes_bot,
    [About, Quit, Hide, HideOthers, ShowAll, Minimize, Zoom]
);

pub fn init(cx: &mut App) {
    wire_palette::init_app(cx);
    bind_all_keys(cx);
    register_handlers(cx);
    cx.set_menus(build_menus());
}

fn bind_all_keys(cx: &mut App) {
    let mut bindings = vec![
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-h", Hide, None),
        KeyBinding::new("alt-cmd-h", HideOthers, None),
        KeyBinding::new("cmd-m", Minimize, None),
    ];
    bindings.extend(key_bindings(cx));
    cx.bind_keys(bindings);
}

fn register_handlers(cx: &mut App) {
    cx.on_action(|_: &About, cx| {
        in_active_window(cx, |view, window, cx| {
            view.open_settings_modal(SettingsTab::About, window, cx);
        });
    });
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.on_action(|_: &OpenPalette, cx| in_active_window(cx, BotWindow::open_palette));
    cx.on_action(|_: &NewBotAction, cx| in_active_window(cx, BotWindow::new_bot));
    cx.on_action(|_: &NewChatAction, cx| in_active_window(cx, BotWindow::new_chat));
    cx.on_action(|_: &ToggleSidebar, cx| in_active_window(cx, BotWindow::toggle_sidebar));
    cx.on_action(|_: &ToggleDetails, cx| in_active_window(cx, BotWindow::toggle_details));
    cx.on_action(|_: &OpenSettings, cx| {
        in_active_window(cx, |view, window, cx| {
            view.open_settings_modal(SettingsTab::General, window, cx);
        });
    });
    cx.on_action(|_: &OpenShortcuts, cx| in_active_window(cx, BotWindow::open_shortcuts));
    cx.on_action(|_: &SearchBots, cx| in_active_window(cx, BotWindow::open_palette));
    cx.on_action(|_: &FocusComposer, cx| in_active_window(cx, BotWindow::focus_composer));
    cx.on_action(|_: &ZoomIn, cx| {
        in_active_window(cx, |view, window, cx| view.zoom_by(1.0, window, cx));
    });
    cx.on_action(|_: &ZoomOut, cx| {
        in_active_window(cx, |view, window, cx| view.zoom_by(-1.0, window, cx));
    });
    cx.on_action(|_: &ResetZoom, cx| in_active_window(cx, BotWindow::reset_zoom));
    cx.on_action(|_: &PreviousBot, cx| {
        in_active_window(cx, |view, window, cx| view.step_bot(-1, window, cx));
    });
    cx.on_action(|_: &NextBot, cx| {
        in_active_window(cx, |view, window, cx| view.step_bot(1, window, cx));
    });
    register_select_bot_handlers(cx);
    cx.on_action(|_: &DismissOverlay, cx| in_active_window(cx, BotWindow::dismiss_top_overlay));
    cx.on_action(|_: &CloseWindow, cx| in_window(cx, Window::remove_window));
    cx.on_action(|_: &Minimize, cx| in_window(cx, |window| window.minimize_window()));
    cx.on_action(|_: &Zoom, cx| in_window(cx, |window| window.zoom_window()));
}

fn register_select_bot_handlers(cx: &mut App) {
    cx.on_action(|_: &SelectBot1, cx| select_bot_at(cx, 0));
    cx.on_action(|_: &SelectBot2, cx| select_bot_at(cx, 1));
    cx.on_action(|_: &SelectBot3, cx| select_bot_at(cx, 2));
    cx.on_action(|_: &SelectBot4, cx| select_bot_at(cx, 3));
    cx.on_action(|_: &SelectBot5, cx| select_bot_at(cx, 4));
    cx.on_action(|_: &SelectBot6, cx| select_bot_at(cx, 5));
    cx.on_action(|_: &SelectBot7, cx| select_bot_at(cx, 6));
    cx.on_action(|_: &SelectBot8, cx| select_bot_at(cx, 7));
    cx.on_action(|_: &SelectBot9, cx| select_bot_at(cx, 8));
}

fn select_bot_at(cx: &mut App, index: usize) {
    in_active_window(cx, |view, window, cx| {
        view.select_bot_index(index, window, cx);
    });
}

fn build_menus() -> Vec<Menu> {
    let mut app_items = vec![
        MenuItem::action("About Hermes Bot", About),
        MenuItem::separator(),
    ];
    app_items.extend(menu_items_for(MenuSection::App));
    app_items.extend([
        MenuItem::separator(),
        MenuItem::action("Hide Hermes Bot", Hide),
        MenuItem::action("Hide Others", HideOthers),
        MenuItem::action("Show All", ShowAll),
        MenuItem::separator(),
        MenuItem::action("Quit Hermes Bot", Quit),
    ]);

    let file_items = menu_items_for(MenuSection::File);

    let mut edit_items = vec![
        MenuItem::os_action("Undo", Undo, OsAction::Undo),
        MenuItem::os_action("Redo", Redo, OsAction::Redo),
        MenuItem::separator(),
        MenuItem::os_action("Cut", Cut, OsAction::Cut),
        MenuItem::os_action("Copy", Copy, OsAction::Copy),
        MenuItem::os_action("Paste", Paste, OsAction::Paste),
        MenuItem::os_action("Select All", SelectAll, OsAction::SelectAll),
        MenuItem::separator(),
    ];
    edit_items.extend(menu_items_for(MenuSection::Edit));

    let view_items = menu_items_for(MenuSection::View);
    let bot_items = menu_items_for(MenuSection::Bot);

    let mut window_items = vec![
        MenuItem::action("Minimize", Minimize),
        MenuItem::action("Zoom", Zoom),
        MenuItem::separator(),
    ];
    window_items.extend(menu_items_for(MenuSection::Window));

    let help_items = menu_items_for(MenuSection::Help);

    vec![
        Menu::new("Hermes Bot").items(app_items),
        Menu::new("File").items(file_items),
        Menu::new("Edit").items(edit_items),
        Menu::new("View").items(view_items),
        Menu::new("Bot").items(bot_items),
        Menu::new("Window").items(window_items),
        Menu::new("Help").items(help_items),
    ]
}

fn in_window(cx: &mut App, act: impl FnOnce(&mut Window)) {
    if let Some(active) = cx.active_window() {
        let _ = cx.update_window(active, |_, window, _| act(window));
    }
}

#[cfg(test)]
mod tests {
    use std::any::TypeId;
    use std::collections::HashSet;

    use gpui_kit::{OperatingSystem, OwnedMenuItem, TestAppContext};
    use hermes_ui::shortcuts::{SHORTCUTS, action_for};

    use super::init;

    fn collect_menu_actions(items: &[OwnedMenuItem], out: &mut HashSet<TypeId>) {
        for item in items {
            match item {
                OwnedMenuItem::Action { action, .. } => {
                    out.insert(action.as_any().type_id());
                }
                OwnedMenuItem::Submenu(sub) => collect_menu_actions(&sub.items, out),
                OwnedMenuItem::Separator | OwnedMenuItem::SystemMenu(_) => {}
            }
        }
    }

    #[test]
    fn every_shortcut_row_has_a_binding_and_a_menu_item() {
        let cx = TestAppContext::single();
        cx.update(|cx| {
            gpui_kit::init(cx);
            init(cx);

            let menus = cx.get_menus().expect("menus are installed");
            let names: Vec<&str> = menus.iter().map(|m| m.name.as_ref()).collect();
            assert_eq!(
                names,
                [
                    "Hermes Bot",
                    "File",
                    "Edit",
                    "View",
                    "Bot",
                    "Window",
                    "Help"
                ]
            );

            let mut menu_actions = HashSet::new();
            for menu in &menus {
                collect_menu_actions(&menu.items, &mut menu_actions);
            }

            let keymap = cx.key_bindings();
            let bindings = keymap.borrow();

            for row in SHORTCUTS {
                for (slot, expected_key) in row.keystrokes.iter().enumerate() {
                    let expected_action = action_for(row.id, slot);
                    let expected_type = expected_action.as_any().type_id();
                    assert!(
                        row.menu.is_none() || menu_actions.contains(&expected_type),
                        "shortcut row {:?} ({expected_key}) is missing a menu item",
                        row.id
                    );
                    let has_binding = bindings.bindings().any(|binding| {
                        binding.action().as_any().type_id() == expected_type
                            && binding.keystrokes().first().is_some_and(|ks| {
                                ks.inner().unparse(OperatingSystem::Mac) == *expected_key
                            })
                    });
                    assert!(
                        has_binding,
                        "shortcut row {:?} ({expected_key}) is missing a key binding",
                        row.id
                    );
                }
            }
        });
    }
}
