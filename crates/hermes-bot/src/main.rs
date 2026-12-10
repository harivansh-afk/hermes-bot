use gpui_kit::*;
use hermes_ui::Shell;

const EXIT_AFTER_FIRST_FRAME: &str = "HERMES_BOT_EXIT_AFTER_FIRST_FRAME";

fn main() {
    gpui_kit::application().run(|cx| {
        gpui_kit::init(cx);
        gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
            if std::env::var_os(EXIT_AFTER_FIRST_FRAME).is_some() {
                window.on_next_frame(|window, _| window.on_next_frame(|_, cx| cx.quit()));
            }
            cx.new(|_| Shell)
        })
        .detach_and_log_err(cx);
    });
}
