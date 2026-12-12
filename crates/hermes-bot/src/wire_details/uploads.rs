use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io::Cursor;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use async_channel::Sender;
use gpui_kit::{App, Context, RenderImage, Window};
use hermes_core::{Client, Input, Link};
use hermes_ui::BotWindow;
use image::{Frame, ImageFormat, ImageReader, Limits};

use super::{Picker, Source, TOO_LARGE, UPLOAD_LIMIT, UploadTarget, prompt_and_stage, warn};

const MAX_SOURCES: usize = 12;
const MAX_PREVIEWS: usize = 48;

#[derive(Clone)]
pub(crate) struct Uploads {
    ask: Sender<Input>,
    state: Rc<RefCell<State>>,
}

#[derive(Default)]
struct State {
    next: u64,
    slots: BTreeMap<String, Slot>,
    reading: Option<Read>,
}

struct Slot {
    owner: (String, String),
    path: Option<String>,
    queued: bool,
    source: Option<Arc<Source>>,
    preview: Arc<OnceLock<Arc<RenderImage>>>,
}

struct Read {
    id: String,
    attempt: u64,
    cancelled: Arc<AtomicBool>,
}

impl Drop for Read {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

impl Uploads {
    pub(crate) fn new(ask: Sender<Input>) -> Self {
        Self {
            ask,
            state: Rc::default(),
        }
    }

    pub(crate) fn clear(&self) {
        let mut state = self.state.borrow_mut();
        state.reading = None;
        state.slots.clear();
    }

    pub(crate) fn wire(&self, view: &mut BotWindow, cx: &mut Context<BotWindow>) {
        let ask = self.ask.clone();
        let target = view.attachment_target();
        view.set_on_detach(
            Rc::new(move |id, window, cx| {
                let Some((owner, _)) = target.borrow().clone() else {
                    return;
                };
                let input = Input::DetachAttachment {
                    owner,
                    id: id.to_owned(),
                };
                crate::app::dispatch(&ask, input, window, cx);
            }),
            cx,
        );
        let ask = self.ask.clone();
        let target = view.attachment_target();
        view.composer().update(cx, |composer, _| {
            composer.set_on_retry_upload(move |id, attempt, window, cx| {
                let Some((owner, _)) = target.borrow().clone() else {
                    return;
                };
                crate::app::dispatch(&ask, Input::RetryUpload { owner, id, attempt }, window, cx);
            });
        });
        let paste = self.clone();
        let target = view.attachment_target();
        view.set_on_paste_image(
            Rc::new(move |name, bytes, window, cx| {
                if bytes.len() > UPLOAD_LIMIT {
                    warn(window, TOO_LARGE, cx);
                    return;
                }
                paste.stage(
                    vec![Source::Clipboard(name, bytes.to_vec())],
                    target.borrow().clone(),
                    window,
                    cx,
                );
            }),
            cx,
        );
        let drop = self.clone();
        let target = view.attachment_target();
        view.set_on_drop_paths(
            Rc::new(move |paths, window, cx| {
                drop.stage(
                    paths.into_iter().map(Source::file).collect(),
                    target.borrow().clone(),
                    window,
                    cx,
                );
            }),
            cx,
        );
        let files = self.clone();
        let target = view.attachment_target();
        view.set_on_pick_file(
            Rc::new(move |window, cx| {
                prompt_and_stage(
                    Picker::File,
                    target.borrow().clone(),
                    files.clone(),
                    window,
                    cx,
                )
            }),
            cx,
        );
        let images = self.clone();
        let target = view.attachment_target();
        view.set_on_pick_image(
            Rc::new(move |window, cx| {
                prompt_and_stage(
                    Picker::Image,
                    target.borrow().clone(),
                    images.clone(),
                    window,
                    cx,
                )
            }),
            cx,
        );
    }

    pub(super) fn stage(
        &self,
        sources: Vec<Source>,
        target: Option<UploadTarget>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some((owner, remaining)) = target else {
            warn(window, "Open a chat before attaching files.", cx);
            return;
        };
        if let Err(message) = self.enqueue(sources, owner, remaining) {
            warn(window, message, cx);
        }
    }

    fn enqueue(
        &self,
        sources: Vec<Source>,
        owner: (String, String),
        remaining: usize,
    ) -> Result<(), &'static str> {
        let mut state = self.state.borrow_mut();
        let queued = state
            .slots
            .values()
            .filter(|s| s.queued && s.owner == owner)
            .count();
        if sources.len() + queued > remaining {
            return Err("A message can have up to six attachments.");
        }
        let retained = state.slots.values().filter(|s| s.source.is_some()).count();
        if retained + sources.len() > MAX_SOURCES {
            return Err("Finish or remove other uploads first.");
        }
        for source in sources {
            state.next += 1;
            let id = format!("upload:{:016x}", state.next);
            self.ask
                .try_send(Input::BeginUpload {
                    id: id.clone(),
                    owner: owner.clone(),
                    name: source.name(),
                })
                .map_err(|_| "Could not queue all attachments. Check the draft.")?;
            state.slots.insert(
                id,
                Slot {
                    owner: owner.clone(),
                    path: None,
                    queued: true,
                    source: Some(Arc::new(source)),
                    preview: Arc::default(),
                },
            );
        }
        Ok(())
    }

    pub(crate) fn observe(&self, input: &Input) {
        match input {
            Input::DetachAttachment { owner, id } => {
                let mut state = self.state.borrow_mut();
                if state.slots.get(id).is_some_and(|slot| &slot.owner == owner) {
                    state.slots.remove(id);
                }
            }
            Input::BeginUpload { id, .. } => {
                if let Some(slot) = self.state.borrow_mut().slots.get_mut(id) {
                    slot.queued = false;
                }
            }
            Input::UploadRead { id, attempt, .. } => {
                self.state
                    .borrow_mut()
                    .reading
                    .take_if(|r| r.id == *id && r.attempt == *attempt);
            }
            _ => {}
        }
    }

    pub(crate) fn sync(&self, client: &Client, cx: &App) {
        let mut state = self.state.borrow_mut();
        state.retain(client);
        if let Some(read) = &state.reading {
            if client.reading_attempt(&read.id) != Some(read.attempt) {
                read.cancelled.store(true, Ordering::Relaxed);
            }
            return;
        }
        if state.slots.is_empty() || !client.can_start_upload_read() {
            return;
        }
        let Some((id, attempt, slot)) = state.slots.iter_mut().find_map(|(id, slot)| {
            client
                .reading_attempt(id)
                .map(|attempt| (id.clone(), attempt, slot))
        }) else {
            return;
        };
        let Some(source) = slot.source.clone() else {
            return;
        };
        let preview = slot.preview.clone();
        let cancelled = Arc::new(AtomicBool::new(false));
        state.reading = Some(Read {
            id: id.clone(),
            attempt,
            cancelled: cancelled.clone(),
        });
        let ask = self.ask.clone();
        cx.background_executor()
            .spawn(async move {
                let mut previous = 0;
                let result = source.encode(
                    |percent| {
                        if cancelled.load(Ordering::Relaxed) {
                            return false;
                        }
                        if percent == 100 || percent >= previous + 10 {
                            previous = percent;
                            let _ = ask.try_send(Input::UploadProgress {
                                id: id.clone(),
                                attempt,
                                percent,
                            });
                        }
                        true
                    },
                    &preview,
                );
                let _ = ask
                    .send(Input::UploadRead {
                        id,
                        attempt,
                        result,
                    })
                    .await;
            })
            .detach();
    }

    pub(super) fn thumbnail(
        &self,
        owner: &(String, String),
        path: &str,
    ) -> Option<Arc<RenderImage>> {
        self.state
            .borrow()
            .slots
            .values()
            .find(|slot| &slot.owner == owner && slot.path.as_deref() == Some(path))?
            .preview
            .get()
            .cloned()
    }

    pub(crate) fn present(&self, client: &Client, view: &BotWindow, cx: &mut Context<BotWindow>) {
        let state = self.state.borrow();
        let previews = state
            .slots
            .iter()
            .filter_map(|(id, slot)| {
                if client.selected() != Some(&slot.owner.0)
                    || client.selected_chat() != Some(&slot.owner.1)
                    || (slot.path.is_some() && client.staged_path(&slot.owner, id).is_none())
                {
                    return None;
                }
                let thumb = slot.preview.get()?;
                Some((id.clone(), thumb.clone()))
            })
            .collect();
        view.composer().update(cx, |composer, cx| {
            composer.set_upload_previews(
                client.staged_upload_ids(),
                previews,
                client.link() == Link::Online,
                cx,
            );
        });
    }
}

impl State {
    fn retain(&mut self, client: &Client) {
        self.slots.retain(|id, slot| {
            if slot.queued || slot.path.is_some() || client.has_upload(id) {
                return true;
            }
            slot.source = None;
            slot.path = client.staged_path(&slot.owner, id).map(str::to_owned);
            slot.preview.get().is_some() && slot.path.is_some()
        });
        let mut excess = self
            .slots
            .values()
            .filter(|slot| slot.source.is_none())
            .count()
            .saturating_sub(MAX_PREVIEWS);
        if excess > 0 {
            self.slots.retain(|_, slot| {
                if excess == 0 || slot.source.is_some() {
                    return true;
                }
                excess -= 1;
                false
            });
        }
    }
}

pub(super) fn preview_image(bytes: &[u8], edge: u32) -> Option<Arc<RenderImage>> {
    let format = image::guess_format(bytes).ok()?;
    if !matches!(
        format,
        ImageFormat::Png
            | ImageFormat::Jpeg
            | ImageFormat::Gif
            | ImageFormat::WebP
            | ImageFormat::Bmp
            | ImageFormat::Ico
    ) {
        return None;
    }
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().ok()?;
    let mut pixels = if image.width().max(image.height()) > edge {
        image.thumbnail(edge, edge).into_rgba8()
    } else {
        image.into_rgba8()
    };
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new(vec![Frame::new(pixels)])))
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_channel::bounded;
    use hermes_proto::ConnState;

    #[core::prelude::v1::test]
    fn offline_paste_survives_retry_without_reading_the_clipboard_again() {
        let (ask, input) = bounded(1);
        let uploads = Uploads::new(ask);
        let owner = ("work".to_owned(), "chat".to_owned());
        let mut client = Client::new(1);
        client.restore(
            serde_json::from_value(serde_json::json!({
                "bots": [{"profile":"work","name":"Work","preview":"","unread":false}]
            }))
            .unwrap(),
        );
        client.step(
            Input::SelectChat {
                profile: owner.0.clone(),
                session_id: owner.1.clone(),
            },
            0,
        );
        uploads
            .enqueue(
                vec![Source::Clipboard("paste.png".into(), b"abc".to_vec())],
                owner.clone(),
                1,
            )
            .unwrap();
        let begin = input.try_recv().unwrap();
        uploads.observe(&begin);
        client.step(begin, 0);
        uploads.state.borrow_mut().retain(&client);
        let chip = client.upload_chips().remove(0);
        client.step(Input::Conn(ConnState::Ready), 0);
        client.step(
            Input::RetryUpload {
                owner: owner.clone(),
                id: chip.id.clone(),
                attempt: chip.retry.unwrap(),
            },
            0,
        );
        assert_eq!(client.reading_attempt(&chip.id), Some(1));
        let source = uploads.state.borrow().slots[&chip.id]
            .source
            .clone()
            .unwrap();
        assert_eq!(source.encode(|_| true, &OnceLock::new()).unwrap().1, "YWJj");
        client.step(Input::DetachAttachment { owner, id: chip.id }, 0);
        uploads.state.borrow_mut().retain(&client);
        assert!(uploads.state.borrow().slots.is_empty());
    }

    #[core::prelude::v1::test]
    fn queued_sources_count_against_both_limits_before_the_reducer_runs() {
        let (ask, input) = bounded(32);
        let uploads = Uploads::new(ask);
        let add = |chat: &str, count| {
            let files = (0..count)
                .map(|_| Source::file("/private/notes.txt".into()))
                .collect();
            uploads.enqueue(files, ("work".into(), chat.into()), 6)
        };
        add("one", 6).unwrap();
        assert!(add("one", 1).is_err());
        add("two", 6).unwrap();
        assert!(add("three", 1).is_err());
        assert_eq!(input.len(), MAX_SOURCES);
        let Input::BeginUpload { name, .. } = input.try_recv().unwrap() else {
            panic!("missing upload");
        };
        assert_eq!(name, "notes.txt");
        uploads.clear();
        add("three", 1).unwrap();
    }

    #[core::prelude::v1::test]
    fn preview_is_one_small_bgra_frame_and_does_not_replace_the_upload() {
        let mut png = Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(512, 256, image::Rgba([255, 20, 10, 255]))
            .write_to(&mut png, ImageFormat::Png)
            .unwrap();
        let preview = OnceLock::new();
        let source = Source::Clipboard("paste.png".into(), png.into_inner());
        let (_, payload) = source.encode(|_| true, &preview).unwrap();
        let image = preview.get().unwrap();
        assert_eq!(image.frame_count(), 1);
        let data = image.as_bytes(0).unwrap();
        assert_eq!(data.len(), 256 * 128 * 4);
        assert_eq!(&data[..4], &[10, 20, 255, 255]);
        assert!(payload.starts_with("iVBOR"));
        assert!(preview_image(b"not an image", 48).is_none());
        let mut wide = Cursor::new(Vec::new());
        image::RgbaImage::new(8193, 1)
            .write_to(&mut wide, ImageFormat::Png)
            .unwrap();
        assert!(preview_image(wide.get_ref(), 48).is_none());
    }
}
