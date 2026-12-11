mod avatar;
mod blocks;
mod composer;
mod connect;
mod form;
mod header;
mod icon;
mod inspector;
mod motion;
mod new_bot;
mod pages;
mod palette;
mod settings;
pub mod shortcuts;
mod sidebar;
pub mod steps;
pub mod tokens;
mod transcript;
mod window;

use gpui_kit::*;

pub use avatar::Avatar;
pub use blocks::{OpenFileHandler, OpenUrlHandler};
pub use composer::{Composer, InterruptHandler, SendHandler};
pub use connect::{ConnectHandler, ConnectView};
pub use icon::Assets;
pub use motion::WindowPrefs;
pub use new_bot::CreateBotHandler;
pub use palette::{FuzzyMatch, PaletteAction, fuzzy_match};
pub use settings::{AccentMode, SendKey, SettingsTab, ThemeMode, UserPrefs, UserPrefsHandler};
pub use sidebar::{ClickHandler, SelectBotHandler};
pub use tokens::{Appearance, Palette};
pub use transcript::{AnswerHandler, ReactHandler, ReplyHandler, Transcript};
pub use window::{BotWindow, PrefsHandler, SelectChatHandler, ToggleSidebar, WindowState};

pub struct Shell;

impl Render for Shell {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let palette = tokens::palette(Appearance::Light);
        div()
            .flex()
            .size_full()
            .items_center()
            .justify_center()
            .bg(rgb(palette.bg_pane))
            .text_color(rgb(palette.text_primary))
            .child("hermes-bot")
    }
}
