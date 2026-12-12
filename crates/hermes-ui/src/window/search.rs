use gpui_kit::base::{RoleOverride, input::InputBase};
use hermes_core::{History, RowBody};

use super::*;
use crate::blocks::{find, source_hash};
use crate::shortcuts::{
    FindInChat, FindNext, FindPrevious, NextChat, OpenSkills, PreviousChat, ToggleRead,
};

mod matches;

pub(super) struct Find {
    input: Entity<InputState>,
    _subscription: Subscription,
    focus: FocusHandle,
    origin: Option<crate::transcript::ScrollAnchor>,
    snippet: String,
    matches: Vec<(RowId, usize)>,
    rendered: std::collections::HashMap<RowId, (u64, bool, String)>,
    index: usize,
}

impl Find {
    fn index_messages(&mut self, rows: &[Row]) {
        for row in rows {
            let RowBody::Assistant {
                text, streaming, ..
            } = &row.body
            else {
                continue;
            };
            let hash = source_hash(text);
            if self
                .rendered
                .get(&row.id)
                .is_some_and(|entry| entry.0 == hash && entry.1 == *streaming)
            {
                continue;
            }
            self.rendered.insert(
                row.id,
                (hash, *streaming, find::message_text(text, *streaming)),
            );
        }
    }

    fn update(&mut self, transcript: &Transcript, cx: &App) -> Option<(RowId, usize)> {
        let query = self.input.read(cx).value();
        if !query.trim().is_empty() {
            self.index_messages(transcript.rows());
        }
        let rows = transcript.rows().iter().filter_map(|row| match &row.body {
            RowBody::User { text, .. } | RowBody::Failed { text } => Some((row.id, text.as_str())),
            RowBody::Assistant { .. } => Some((row.id, self.rendered.get(&row.id)?.2.as_str())),
            RowBody::Subagent { title, .. } => Some((row.id, title.as_str())),
            _ => None,
        });
        let current = self.matches.get(self.index).copied();
        let (hits, index, missing) = matches::search(rows, query.as_ref(), &self.snippet, current);
        if (missing || (hits.is_empty() && !query.trim().is_empty()))
            && matches!(transcript.history, History::Older | History::Loading)
        {
            if transcript.history == History::Older
                && let Some(load) = &transcript.load_older
            {
                load();
            }
            self.matches.clear();
            return None;
        }
        self.snippet.clear();
        self.matches = hits;
        self.index = index;
        self.matches.get(index).copied()
    }

    fn selection(&self, cx: &App) -> Option<find::Selection> {
        let &(row, ordinal) = self.matches.get(self.index)?;
        Some(find::Selection::new(
            row,
            ordinal,
            &self.input.read(cx).value(),
        ))
    }
}

impl BotWindow {
    pub fn present_history(
        &mut self,
        rows: Vec<Row>,
        state: History,
        load: Option<Rc<dyn Fn()>>,
        cx: &mut Context<Self>,
    ) {
        let changed = self.transcript.read(cx).history != state;
        self.transcript
            .update(cx, |transcript, cx| transcript.set_history(state, load, cx));
        self.update_rows(rows, changed, cx);
    }

    pub fn set_history_search(&mut self, search: crate::HistorySearch) {
        self.history_search = Some(search);
    }

    pub(super) fn find_action(
        &mut self,
        _: &FindInChat,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selected.is_none() || self.palette.is_some() {
            return;
        }
        if let Some(find) = &self.find {
            window.focus(&find.input.read(cx).focus_handle(cx), cx);
            find.input
                .update(cx, |state, cx| state.select_all(window, cx));
        } else {
            self.open_find(String::new(), String::new(), window, cx);
        }
    }

    pub(super) fn open_find(
        &mut self,
        query: String,
        snippet: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let focus = window
            .focused(cx)
            .unwrap_or_else(|| self.focus_handle.clone());
        let input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder("Find in chat");
            state.set_editor_style(field_editor_style(self.appearance));
            state.set_accessibility(
                InputAccessibility::new(Some(Role::SearchInput))
                    .with_label(Some("Find in chat".into()))
                    .with_value_exposed(true),
            );
            state.set_value(query, window, cx);
            state
        });
        window.focus(&input.read(cx).focus_handle(cx), cx);
        let subscription =
            cx.subscribe_in(
                &input,
                window,
                |this, _, event: &InputEvent, _, cx| match event {
                    InputEvent::Change => {
                        if let Some(find) = &mut this.find {
                            find.snippet.clear();
                            find.matches.clear();
                        }
                        this.refresh_find(cx);
                    }
                    InputEvent::PressEnter { shift, .. } => {
                        this.step_match(if *shift { -1 } else { 1 }, cx)
                    }
                    _ => {}
                },
            );
        let same = self.shown == self.selected && self.shown_chat == self.selected_chat;
        self.find = Some(Find {
            input,
            _subscription: subscription,
            focus,
            origin: if same {
                self.transcript.read(cx).anchor()
            } else {
                None
            },
            snippet,
            matches: Vec::new(),
            rendered: Default::default(),
            index: 0,
        });
        self.refresh_find(cx);
        cx.notify();
    }

    pub(super) fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(find) = self.find.take() else { return };
        self.transcript.update(cx, |transcript, cx| {
            transcript.reveal_match(None, cx);
            match find.origin {
                Some(origin) => transcript.restore_anchor(origin),
                None => transcript.scroll_to_bottom(cx),
            }
        });
        window.focus(&find.focus, cx);
        cx.notify();
    }

    pub(super) fn refresh_find(&mut self, cx: &mut Context<Self>) {
        let Some(find) = &mut self.find else { return };
        if self.shown != self.selected || self.shown_chat != self.selected_chat {
            return;
        }
        let current = find.matches.get(find.index).copied();
        let next = find.update(self.transcript.read(cx), cx);
        if current != next || current.is_none() {
            let next = find.selection(cx);
            self.transcript
                .update(cx, |transcript, cx| transcript.reveal_match(next, cx));
        }
        cx.notify();
    }

    fn step_match(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some(find) = &mut self.find else { return };
        let Some(index) = matches::step(find.index, delta, find.matches.len()) else {
            return;
        };
        find.index = index;
        let selection = find.selection(cx);
        self.transcript
            .update(cx, |transcript, cx| transcript.reveal_match(selection, cx));
        cx.notify();
    }

    pub(super) fn next_match(&mut self, _: &FindNext, _: &mut Window, cx: &mut Context<Self>) {
        self.step_match(1, cx);
    }

    pub(super) fn previous_match(
        &mut self,
        _: &FindPrevious,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_match(-1, cx);
    }

    pub(super) fn render_find(
        &self,
        palette: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let find = self.find.as_ref()?;
        let focus = find.input.read(cx).focus_handle(cx);
        let count = find.matches.len();
        let transcript = self.transcript.read(cx);
        let more = match transcript.history {
            History::Older if count > 0 => Some("Search older"),
            History::Failed => Some("Retry"),
            _ => None,
        }
        .zip(transcript.load_older.clone());
        let status = if count > 0 {
            format!("{} of {count}", find.index + 1)
        } else if find.input.read(cx).value().trim().is_empty() {
            String::new()
        } else if transcript.history == History::Failed {
            "Couldn’t load messages".into()
        } else if transcript.history != History::Complete {
            "Searching…".into()
        } else {
            "No matches".into()
        };
        let controls = [
            ("find-previous", "Previous match", "↑", -1),
            ("find-next", "Next match", "↓", 1),
            ("find-close", "Close find", "×", 0),
        ];
        Some(
            div()
                .id("find-bar")
                .test_support()
                .flex()
                .items_center()
                .flex_shrink_0()
                .mt(px(tokens::TRANSCRIPT_TOP_FADE))
                .mx(px(12.0))
                .gap(px(6.0))
                .p(px(6.0))
                .rounded(px(tokens::RADIUS_SM))
                .bg(rgba(palette.bg_secondary))
                .text_size(px(tokens::FONT_SIZE_SM))
                .text_color(rgb(palette.text_primary))
                .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    if event.keystroke.key == "escape" {
                        cx.stop_propagation();
                        this.close_find(window, cx);
                    }
                }))
                .child(
                    InputBase::new("find-input")
                        .semantic_owner(find.input.entity_id())
                        .role(RoleOverride::Presentational)
                        .focused(focus.is_focused(window))
                        .flex_1()
                        .min_w_0()
                        .h(px(24.0))
                        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                            window.focus(&focus, cx);
                        })
                        .child(find.input.clone()),
                )
                .child(
                    div()
                        .id("find-status")
                        .test_support()
                        .role(Role::Status)
                        .aria_label(status.clone())
                        .child(status),
                )
                .when_some(more, |bar, (label, load)| {
                    bar.child(
                        div()
                            .id("find-older")
                            .test_support()
                            .role(Role::Button)
                            .aria_label(label)
                            .cursor_pointer()
                            .p(px(4.0))
                            .rounded(px(tokens::RADIUS_SM))
                            .hover(|s| s.bg(rgba(palette.bg_hover)))
                            .child(label)
                            .on_click(move |_, _, _| load()),
                    )
                })
                .children(controls.map(|(id, label, glyph, delta)| {
                    div()
                        .id(id)
                        .test_support()
                        .role(Role::Button)
                        .aria_label(label)
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(24.0))
                        .rounded(px(tokens::RADIUS_SM))
                        .hover(|s| s.bg(rgba(palette.bg_hover)))
                        .child(glyph)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            if delta == 0 {
                                this.close_find(window, cx)
                            } else {
                                this.step_match(delta, cx);
                                if let Some(find) = &this.find {
                                    window.focus(&find.input.read(cx).focus_handle(cx), cx);
                                }
                            }
                        }))
                }))
                .into_any_element(),
        )
    }

    pub(super) fn open_skills(
        &mut self,
        _: &OpenSkills,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.details_tab = DetailsTab::Activity;
        self.reveal_skills = true;
        if !self.inspector_open {
            self.toggle_details(window, cx);
        }
        cx.notify();
    }

    pub(super) fn toggle_read(
        &mut self,
        _: &ToggleRead,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(profile) = &self.selected
            && let Some(chat) = self
                .chats
                .iter()
                .find(|chat| Some(&chat.id) == self.selected_chat.as_ref())
            && let Some(mark) = &self.sidebar_actions.on_mark_chat_unread
        {
            mark(profile, &chat.id, !chat.unread, window, cx);
        }
    }

    pub(super) fn previous_chat(
        &mut self,
        _: &PreviousChat,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_chat(-1, window, cx);
    }

    pub(super) fn next_chat(&mut self, _: &NextChat, window: &mut Window, cx: &mut Context<Self>) {
        self.step_chat(1, window, cx);
    }

    fn step_chat(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(profile) = self.selected.clone() else {
            return;
        };
        let listed = listed_chats(&self.chats, Some(&profile), &self.drafts);
        let chats: Vec<_> = listed.iter().filter(|chat| chat.is_chat()).collect();
        let Some(index) = chats
            .iter()
            .position(|chat| Some(&chat.id) == self.selected_chat.as_ref())
        else {
            if let Some(chat) = if delta < 0 {
                chats.last()
            } else {
                chats.first()
            } {
                let session = chat.id.clone();
                self.select_bot_and_chat(&profile, Some(&session), window, cx);
            }
            return;
        };
        if let Some(next) = matches::step(index, delta, chats.len()).filter(|&next| next != index) {
            let session = chats[next].id.clone();
            self.select_bot_and_chat(&profile, Some(&session), window, cx);
        }
    }
}
