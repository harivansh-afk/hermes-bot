use gpui_kit::base::{RoleOverride, input::InputBase};
use hermes_core::RowBody;

use super::*;
use crate::shortcuts::{
    FindInChat, FindNext, FindPrevious, NextChat, OpenSkills, PreviousChat, ToggleRead,
};

mod matches;

pub(super) struct Find {
    input: Entity<InputState>,
    _subscription: Subscription,
    focus: FocusHandle,
    origin: Option<ListOffset>,
    snippet: String,
    matches: Vec<RowId>,
    index: usize,
}

impl BotWindow {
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
        let list = self.transcript.read(cx).list_state();
        let same = self.shown == self.selected && self.shown_chat == self.selected_chat;
        self.find = Some(Find {
            input,
            _subscription: subscription,
            focus,
            origin: (same && !list.is_following_tail()).then(|| list.logical_scroll_top()),
            snippet,
            matches: Vec::new(),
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
                Some(origin) => transcript.list_state().scroll_to(origin),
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
        let query = find.input.read(cx).value();
        let rows = self
            .transcript
            .read(cx)
            .rows()
            .iter()
            .filter_map(|row| match &row.body {
                RowBody::User { text, .. }
                | RowBody::Assistant { text, .. }
                | RowBody::Failed { text } => Some((row.id, text.as_str())),
                RowBody::Subagent { title, .. } => Some((row.id, title.as_str())),
                _ => None,
            });
        let current = find.matches.get(find.index).copied();
        let (hits, index) = matches::search(rows, query.as_ref(), &find.snippet, current);
        find.matches = hits;
        find.index = index;
        let next = find.matches.get(index).copied();
        if current != next || current.is_none() {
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
        self.transcript.update(cx, |transcript, cx| {
            transcript.reveal_match(Some(find.matches[index]), cx)
        });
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
        let status = if count > 0 {
            format!("{} of {count}", find.index + 1)
        } else if find.input.read(cx).value().trim().is_empty() {
            String::new()
        } else {
            "No matches".into()
        };
        let controls = [
            ("find-previous", "Previous message", "↑", -1),
            ("find-next", "Next message", "↓", 1),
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
        self.details_tab = DetailsTab::Library;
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
        let chats: Vec<_> = self.chats.iter().filter(|chat| chat.is_chat()).collect();
        let Some(index) = chats
            .iter()
            .position(|chat| Some(&chat.id) == self.selected_chat.as_ref())
        else {
            return;
        };
        if let Some(next) = matches::step(index, delta, chats.len()).filter(|&next| next != index) {
            let session = chats[next].id.clone();
            self.select_bot_and_chat(&profile, Some(&session), window, cx);
        }
    }
}
