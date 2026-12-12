use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use async_channel::{Sender, bounded};
use gpui_kit::*;
use hermes_net::{HttpClient, HttpError};
use hermes_ui::{BotWindow, ClickHandler, FilePreview};

use super::{HttpRequest, warn};

const PREVIEW_LIMIT: usize = 32 * 1024;

pub(crate) struct Request {
    profile: String,
    session: String,
    path: String,
    reply: Sender<Result<(Vec<u8>, FilePreview), HttpError>>,
}

impl Request {
    pub(super) async fn run(self, http: &HttpClient) {
        if self.reply.is_closed() {
            return;
        }
        let result = http
            .download(&self.profile, &self.session, &self.path)
            .await
            .map(|bytes| {
                let preview = preview(&bytes);
                (bytes, preview)
            });
        let _ = self.reply.send(result).await;
    }
}

fn preview(bytes: &[u8]) -> FilePreview {
    if let Some(image) = super::uploads::preview_image(bytes, 1536) {
        return FilePreview::Image(image);
    }
    text_preview(bytes)
        .map(|text| FilePreview::Text(text.into()))
        .unwrap_or(FilePreview::Binary(bytes.len()))
}

fn text_preview(bytes: &[u8]) -> Option<String> {
    let prefix = &bytes[..bytes.len().min(PREVIEW_LIMIT)];
    let text = match std::str::from_utf8(prefix) {
        Ok(text) => text,
        Err(e) if e.error_len().is_none() && bytes.len() > PREVIEW_LIMIT => {
            std::str::from_utf8(&prefix[..e.valid_up_to()]).ok()?
        }
        Err(_) => return None,
    };
    if text.is_empty() || text.chars().any(|c| c.is_control() && !c.is_whitespace()) {
        return None;
    }
    Some(if bytes.len() > PREVIEW_LIMIT {
        format!("{text}\n… Preview truncated")
    } else {
        text.to_owned()
    })
}

fn file_target(target: &str) -> Option<(&str, &str)> {
    if target.starts_with("file://") && !target.starts_with("file:///") {
        return None;
    }
    let path = target.strip_prefix("file://").unwrap_or(target);
    let name = path.rsplit(['/', '\\']).next()?;
    if path.contains("://")
        || path.contains(char::is_control)
        || matches!(path.as_bytes(), [b'/' | b'\\', b'/' | b'\\', ..])
        || matches!(name, "" | "." | "..")
    {
        return None;
    }
    Some((path, name))
}

pub(super) fn open(
    target: &str,
    (profile, session): (String, String),
    requests: &Sender<HttpRequest>,
    view: Entity<BotWindow>,
    window: &mut Window,
    cx: &mut App,
) {
    let Some((path, name)) = file_target(target) else {
        warn(window, "Invalid file reference.", cx);
        return;
    };
    let (reply, rx) = bounded(1);
    let request = Request {
        profile,
        session,
        path: path.to_owned(),
        reply,
    };
    if requests.try_send(HttpRequest::Download(request)).is_err() {
        warn(window, "Could not start download. Try again.", cx);
        return;
    }
    let title = name.to_owned();
    let load = async move {
        let (file, preview) = rx
            .recv()
            .await
            .map_err(|_| "Download interrupted.")?
            .map_err(|error| match error {
                HttpError::TooLarge => "File exceeds the download limit.",
                HttpError::Refused => "Hermes denied access to this file.",
                HttpError::NotFound => "File not found in this chat.",
                _ => "Could not download this file.",
            })?;
        let file = Arc::new(file);
        let save: ClickHandler =
            Rc::new(move |window, cx| save_as(&title, file.clone(), window, cx));
        Ok((preview, save))
    };
    view.update(cx, |view, cx| view.preview_file(name.to_owned(), load, cx));
}

fn save_as(name: &str, file: Arc<Vec<u8>>, window: &mut Window, cx: &mut App) {
    let handle = window.window_handle();
    let rx = cx.prompt_for_new_path(Path::new(""), Some(name));
    cx.spawn(async move |cx| {
        let destination = match rx.await {
            Ok(Ok(Some(destination))) => destination,
            Ok(Ok(None)) => return,
            _ => {
                let _ = handle.update(cx, |_, window, cx| {
                    warn(window, "Could not choose a destination.", cx)
                });
                return;
            }
        };
        let write = cx
            .background_executor()
            .spawn(async move { std::fs::write(destination, &*file) });
        if write.await.is_err() {
            let _ = handle.update(cx, |_, window, cx| warn(window, "Could not save file.", cx));
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::{FilePreview, PREVIEW_LIMIT, file_target, preview, text_preview};

    #[test]
    fn remote_paths_only_suggest_a_basename() {
        assert_eq!(
            file_target("file:///workspace/a b.csv"),
            Some(("/workspace/a b.csv", "a b.csv"))
        );
        for target in [
            "https://other/a.csv",
            "smb://share/foo",
            "file://host/a",
            "//host/a",
            "/dir/..",
            "a\nb",
        ] {
            assert_eq!(file_target(target), None);
        }
    }

    #[test]
    fn preview_truncation_keeps_utf8_and_preserves_download_bytes() {
        let mut text = "x".repeat(PREVIEW_LIMIT - 1);
        text.push('π');
        let file = text.as_bytes().to_vec();
        let FilePreview::Text(preview) = preview(&file) else {
            panic!("expected text")
        };
        assert!(preview.ends_with("… Preview truncated"));
        assert_eq!(file, text.as_bytes());
        assert_eq!(text_preview(b"binary\0data"), None);
    }
}
