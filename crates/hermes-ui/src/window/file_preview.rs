use std::sync::Arc;

use gpui_kit::*;

use super::BotWindow;
use crate::form::{ButtonKind, CardButton, card, card_button};
use crate::sidebar::ClickHandler;
use crate::tokens::{self, Palette, px};

pub enum FilePreview {
    Image(Arc<RenderImage>),
    Text(SharedString),
    Binary(usize),
}

type Loaded = Result<(FilePreview, ClickHandler), &'static str>;

pub(super) struct Dialog {
    name: String,
    _load: Task<()>,
    result: Option<Loaded>,
}

impl Dialog {
    fn body(&self) -> AnyElement {
        match &self.result {
            None => div().child("Loading file…").into_any_element(),
            Some(Err(message)) => div().child(*message).into_any_element(),
            Some(Ok((FilePreview::Image(image), _))) => img(image.clone())
                .size_full()
                .object_fit(ObjectFit::Contain)
                .with_fallback(|| div().child("Preview unavailable").into_any_element())
                .into_any_element(),
            Some(Ok((FilePreview::Text(text), _))) => div()
                .id("file-preview-text")
                .size_full()
                .overflow_y_scroll()
                .font_family("Menlo")
                .text_size(px(tokens::FONT_SIZE_SM))
                .child(text.clone())
                .into_any_element(),
            Some(Ok((FilePreview::Binary(size), _))) => div()
                .child(format!("{size} bytes · Save to view this file."))
                .into_any_element(),
        }
    }
}

impl BotWindow {
    pub fn preview_file(
        &mut self,
        name: String,
        load: impl Future<Output = Loaded> + 'static,
        cx: &mut Context<Self>,
    ) {
        let task = cx.spawn(async move |weak, cx| {
            let result = load.await;
            let _ = weak.update(cx, |this, cx| {
                if let Some(dialog) = &mut this.file_preview {
                    dialog.result = Some(result);
                    cx.notify();
                }
            });
        });
        self.file_preview = Some(Dialog {
            name,
            _load: task,
            result: None,
        });
        cx.notify();
    }

    pub(super) fn file_preview_view(
        &self,
        palette: Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let dialog = self.file_preview.as_ref()?;
        let close = Self::handler(cx, |this, window, cx| {
            this.file_preview = None;
            this.restore_focus(window, cx);
            cx.notify();
        });
        let button = |id, label, kind, on_click| CardButton {
            id,
            label,
            kind,
            enabled: true,
            palette,
            on_click,
        };
        let cancel = button(
            "file-preview-close",
            "Close",
            ButtonKind::Quiet,
            close.clone(),
        );
        let save = dialog
            .result
            .as_ref()
            .and_then(|r| r.as_ref().ok())
            .map(|(_, save)| {
                card_button(
                    button(
                        "file-preview-save",
                        "Save As…",
                        ButtonKind::Primary,
                        save.clone(),
                    ),
                    window,
                    cx,
                )
            });
        let controls = div()
            .flex()
            .items_center()
            .gap(px(tokens::DIALOG_BUTTON_GAP))
            .child(
                div()
                    .flex_1()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .child(dialog.name.clone()),
            )
            .child(card_button(cancel, window, cx))
            .children(save);
        Some(
            div()
                .id("file-preview")
                .test_support()
                .role(Role::Dialog)
                .aria_label(dialog.name.clone())
                .absolute()
                .inset_0()
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .bg(rgba(palette.bg_scrim))
                .on_mouse_down(MouseButton::Left, move |_, window, cx| close(window, cx))
                .child(
                    card(palette)
                        .w(relative(0.8))
                        .h(relative(0.8))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(controls)
                        .child(
                            div()
                                .flex_1()
                                .min_h_0()
                                .overflow_hidden()
                                .child(dialog.body()),
                        ),
                )
                .into_any_element(),
        )
    }
}
