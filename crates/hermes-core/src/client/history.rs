use hermes_proto::{SessionTranscriptParams, SessionTranscriptReply};

use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum History {
    #[default]
    Complete,
    Older,
    Loading,
    Failed,
}

#[derive(Debug, Default)]
pub(crate) struct Pages {
    cursor: Option<String>,
    state: PageState,
}

#[derive(Debug, Default)]
enum PageState {
    #[default]
    Complete,
    Ready,
    Loading(Tag),
    Failed,
}

impl Pages {
    pub(crate) fn new(omitted: bool) -> Self {
        Self {
            state: if omitted {
                PageState::Ready
            } else {
                PageState::Complete
            },
            ..Self::default()
        }
    }

    pub(super) fn needs_first_page(&self) -> bool {
        self.cursor.is_none() && self.can_load()
    }

    fn can_load(&self) -> bool {
        matches!(self.state, PageState::Ready | PageState::Failed)
    }

    pub(super) fn disconnect(&mut self) {
        if matches!(self.state, PageState::Loading(_)) {
            self.state = PageState::Failed;
        }
    }

    fn receive(
        &mut self,
        tag: Tag,
        session_id: &str,
        result: Result<Reply, RpcError>,
    ) -> Option<SessionTranscriptReply> {
        if !matches!(self.state, PageState::Loading(request) if request == tag) {
            return None;
        }
        self.state = PageState::Failed;
        let Reply::SessionTranscript(page) = result.ok()? else {
            return None;
        };
        if page.subagent_id.is_some()
            || page.session_id != session_id
            || (page.next_cursor.is_some() && page.next_cursor == self.cursor)
        {
            return None;
        }
        self.state = if page.next_cursor.is_some() {
            PageState::Ready
        } else {
            PageState::Complete
        };
        self.cursor.clone_from(&page.next_cursor);
        Some(page)
    }
}

impl Client {
    pub fn history(&self) -> History {
        match self.active_session().map(|session| &session.pages.state) {
            None | Some(PageState::Complete) => History::Complete,
            Some(PageState::Ready) => History::Older,
            Some(PageState::Loading(_)) => History::Loading,
            Some(PageState::Failed) => History::Failed,
        }
    }

    pub(super) fn load_history(&mut self, profile: &str, session_id: &str) {
        let Some(session) = self
            .live_session(profile, session_id)
            .filter(|session| session.pages.can_load())
        else {
            return;
        };
        let cursor = session.pages.cursor.clone();
        let tag = self.call(
            Purpose::History {
                profile: profile.into(),
                session_id: session_id.into(),
            },
            Call::SessionTranscript(SessionTranscriptParams {
                subagent_id: None,
                profile: profile.into(),
                session_id: session_id.into(),
                cursor,
                limit: None,
                order: Some("latest".into()),
            }),
        );
        let session = self
            .live_session(profile, session_id)
            .expect("requesting a page keeps the attached session");
        session.pages.state = PageState::Loading(tag);
    }

    pub(super) fn history_reply(
        &mut self,
        profile: &str,
        session_id: &str,
        tag: Tag,
        result: Result<Reply, RpcError>,
    ) {
        let Some(chat) = self.chat_mut(profile, session_id) else {
            return;
        };
        let Some(session) = &mut chat.session else {
            return;
        };
        let Some(page) = session.pages.receive(tag, session_id, result) else {
            return;
        };
        session.prepend_history(&page.rows, page.reset);
        chat.refresh_preview();
        if let Some(bot) = self.bot_mut(profile) {
            bot.sync_summary_from_chats();
        }
    }
}
