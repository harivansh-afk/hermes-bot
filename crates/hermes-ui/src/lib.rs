mod avatar;

use gpui_kit::*;

pub use avatar::Avatar;

pub struct Shell;

impl Render for Shell {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .size_full()
            .items_center()
            .justify_center()
            .bg(rgb(0xfefefc))
            .text_color(rgb(0x2c2c2b))
            .child("hermes-bot")
    }
}
