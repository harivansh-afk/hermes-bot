mod avatar;
mod avatar_editor;
mod composer;
mod connect;
mod context_menu;
mod form;
mod header;
mod icon;
mod inspector;
mod motion;
mod new_bot;
mod pages;
mod sidebar;
pub mod tokens;
mod transcript;
mod window;

use gpui_kit::*;

pub use avatar::Avatar;
pub use composer::{Composer, InterruptHandler, SendHandler};
pub use connect::{ConnectHandler, ConnectView};
pub use icon::Assets;
pub use motion::WindowPrefs;
pub use new_bot::{CreateBotHandler, CreateBotWithLookHandler};
pub use sidebar::{
    BotLook, BotProfileHandler, ClickHandler, CreateChatHandler, DeleteChatHandler,
    MarkBotUnreadHandler, MarkChatUnreadHandler, MessageSearchHandler, MessageSearchHit,
    MoveBotSectionHandler, PinBotHandler, PinChatHandler, RenameBotHandler, RenameChatHandler,
    SaveLookHandler, SelectBotHandler, SelectChatHandler, SidebarActions, UnpinBotHandler,
};
pub use tokens::{Appearance, Palette};
pub use transcript::{AnswerHandler, Transcript};
pub use window::{BotWindow, NewChat, PrefsHandler, ToggleSidebar, WindowState};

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
