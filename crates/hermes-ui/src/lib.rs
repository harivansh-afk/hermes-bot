use gpui_kit::component::label::Label;
use gpui_kit::component::*;
use gpui_kit::*;

pub struct Shell;

impl Render for Shell {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(Label::new("hermes-bot"))
    }
}
