use gpui_kit::*;
use hermes_ui::Shell;

fn main() {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(|cx| {
            gpui_kit::init(cx);
            gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| cx.new(|_| Shell))
                .detach_and_log_err(cx);
        });
}
