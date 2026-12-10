mod avatar;
mod composer;
mod sidebar;
pub mod tokens;
mod transcript;
mod window;

use gpui_kit::*;

pub use avatar::Avatar;
pub use composer::{Composer, SendHandler};
pub use sidebar::{SelectBotHandler, sidebar};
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
