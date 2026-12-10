mod avatar;
mod composer;
mod connect;
mod form;
mod header;
mod icon;
mod inspector;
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
pub use new_bot::CreateBotHandler;
pub use sidebar::{ClickHandler, SelectBotHandler};
pub use tokens::{Appearance, Palette};
pub use transcript::{AnswerHandler, Transcript};
pub use window::{BotWindow, WindowState};

pub struct Shell;

impl Render for Shell {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let palette = tokens::palette(Appearance::Light);
        div()
            .flex()
            .size_full()
            .items_center()
            .justify_center()
            .bg(rgb(palette.panel))
            .text_color(rgb(palette.ink))
            .child("hermes-bot")
    }
}
