use std::path::Path;
use std::rc::Rc;

use async_channel::Sender;
use gpui_kit::*;
use hermes_core::Input;
use hermes_ui::BotWindow;

pub(super) fn wire(view: &mut BotWindow, ask: Sender<Input>) {
    view.set_on_chat_copy(Rc::new(move |profile, session_id, action, window, cx| {
        let input = Input::CopyChat {
            profile: profile.to_owned(),
            session_id: session_id.to_owned(),
            action,
        };
        if ask.try_send(input).is_err() {
            warn("Could not start the request.", window, cx);
        }
    }));
}

fn warn(message: &str, window: &mut Window, cx: &mut App) {
    drop(window.prompt(PromptLevel::Warning, message, None, &["OK"], cx));
}

pub(super) fn present(result: Result<String, &'static str>, window: &mut Window, cx: &mut App) {
    let content = match result {
        Ok(content) => content,
        Err(message) => return warn(message, window, cx),
    };
    let handle = window.window_handle();
    let destination = cx.prompt_for_new_path(Path::new(""), Some("Chat.md"));
    cx.spawn(async move |cx| {
        let message = match destination.await {
            Ok(Ok(None)) => return,
            Ok(Ok(Some(path))) => {
                let write = cx
                    .background_executor()
                    .spawn(async move { std::fs::write(path, content) });
                if write.await.is_ok() {
                    return;
                }
                "Could not save the transcript."
            }
            _ => "Could not choose a destination.",
        };
        let _ = handle.update(cx, |_, window, cx| warn(message, window, cx));
    })
    .detach();
}
