use std::cmp::Reverse;
use std::collections::BTreeMap;

use hermes_proto::{SessionListRow, SessionScope, SessionSnapshot};

use crate::plain::plain_text;
use crate::roster::ChatSummary;
use crate::row::{Attachment, RowBody};
use crate::session::{Activity, Session};

pub(crate) const CHAT_TITLE: &str = "Bot Chat";
pub(crate) const PREVIEW_SOURCE_CHARS: usize = 400;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Attach {
    Detached,
    Requested,
    CatchingUp,
    Live,
}

#[derive(Debug, Clone)]
pub(crate) struct Outgoing {
    pub(crate) submission_id: String,
    pub(crate) text: String,
    pub(crate) attachments: Vec<Attachment>,
    pub(crate) file_refs: Vec<String>,
    pub(crate) clarify_batch: bool,
    pub(crate) at_unix: i64,
    pub(crate) sent: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct StagedAttachment {
    pub(crate) attachment: Attachment,
    pub(crate) ref_text: Option<String>,
}

#[derive(Debug)]
pub(crate) struct BotChat {
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) titled_by_user: bool,
    pub(crate) preview: String,
    pub(crate) last_active_unix: Option<i64>,
    pub(crate) pinned: bool,
    pub(crate) unread: bool,
    pub(crate) running: bool,
    pub(crate) is_bot_chat: bool,
    pub(crate) model: String,
    pub(crate) source: String,
    pub(crate) provider: String,
    pub(crate) pending_model: Option<String>,
    pub(crate) revision: u64,
    pub(crate) attach: Attach,
    pub(crate) attach_failures: u8,
    pub(crate) session: Option<Session>,
    pub(crate) outbox: Vec<Outgoing>,
    pub(crate) stop_generation: Option<u64>,
    pub(crate) draft_attachments: Vec<StagedAttachment>,
}

impl BotChat {
    pub(crate) fn from_id(
        id: String,
        title: String,
        is_bot_chat: bool,
        model: String,
        preview: String,
        last_active_unix: Option<i64>,
    ) -> Self {
        Self {
            id,
            title,
            preview,
            last_active_unix,
            pinned: false,
            titled_by_user: false,
            unread: false,
            running: false,
            is_bot_chat,
            model,
            source: String::new(),
            provider: String::new(),
            pending_model: None,
            revision: 0,
            attach: Attach::Detached,
            attach_failures: 0,
            session: None,
            outbox: Vec::new(),
            stop_generation: None,
            draft_attachments: Vec::new(),
        }
    }

    pub(crate) fn from_snapshot(snapshot: &SessionSnapshot, is_bot_chat: bool) -> Self {
        let title = snapshot
            .info
            .title
            .clone()
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| {
                if is_bot_chat {
                    CHAT_TITLE.to_owned()
                } else {
                    String::new()
                }
            });
        let session = Session::from_snapshot(snapshot);
        let mut chat = Self {
            id: snapshot.session_id.clone(),
            title,
            preview: String::new(),
            last_active_unix: snapshot.info.last_active_at.map(|ts| ts as i64),
            pinned: false,
            titled_by_user: false,
            unread: false,
            running: snapshot.running,
            is_bot_chat,
            model: snapshot.info.model.clone().unwrap_or_default(),
            source: String::new(),
            provider: snapshot.info.provider.clone().unwrap_or_default(),
            pending_model: None,
            revision: snapshot.revision,
            attach: Attach::Live,
            attach_failures: 0,
            session: Some(session),
            outbox: Vec::new(),
            stop_generation: None,
            draft_attachments: Vec::new(),
        };
        chat.refresh_preview();
        chat
    }

    pub(crate) fn derived_title(&mut self, title: &str) {
        if !self.titled_by_user {
            title.clone_into(&mut self.title);
        }
    }

    pub(crate) fn apply_snapshot_meta(&mut self, snapshot: &SessionSnapshot) {
        self.revision = snapshot.revision;
        self.running = snapshot.running;
        if let Some(title) = snapshot.info.title.as_ref().filter(|t| !t.is_empty()) {
            self.title.clone_from(title);
        }
        if let Some(model) = snapshot.info.model.as_ref().filter(|m| !m.is_empty()) {
            self.model.clone_from(model);
        }
        if let Some(provider) = snapshot.info.provider.as_ref().filter(|p| !p.is_empty()) {
            self.provider.clone_from(provider);
        }
        if let Some(at) = snapshot.info.last_active_at {
            self.last_active_unix = self.last_active_unix.max(Some(at as i64));
        }
    }

    pub(crate) fn generation(&self) -> u64 {
        self.session.as_ref().map_or(0, Session::generation)
    }

    pub(crate) fn activity(&self) -> Activity {
        match &self.session {
            Some(session) => session.activity(),
            None if self.running => Activity::Thinking {
                status: String::new(),
            },
            None => Activity::Idle,
        }
    }

    pub(crate) fn summary(&self) -> ChatSummary {
        let running = self
            .session
            .as_ref()
            .map_or(self.running, Session::is_running);
        ChatSummary {
            id: self.id.clone(),
            title: self.title.clone(),
            preview: self.preview.clone(),
            last_active_unix: self.last_active_unix,
            pinned: self.pinned,
            unread: self.unread,
            running,
            is_bot_chat: self.is_bot_chat,
            model: self.model.clone(),
            source: self.source.clone(),
        }
    }

    pub(crate) fn refresh_preview(&mut self) {
        let Some(session) = &self.session else {
            return;
        };
        let latest = session.rows().iter().rev().find_map(|row| match &row.body {
            RowBody::Assistant { text, .. }
            | RowBody::User { text, .. }
            | RowBody::Failed { text }
            | RowBody::Routine { text, .. }
            | RowBody::Relay { text, .. } => Some(text.as_str()),
            _ => None,
        });
        if let Some(text) = latest {
            self.preview = preview_of(text);
        }
    }

    pub(crate) fn merge_listed(&mut self, row: &SessionListRow, from_live: bool) {
        if !row.title.is_empty() {
            self.derived_title(&row.title);
        }
        if let Some(model) = row.model.as_ref().filter(|m| !m.is_empty()) {
            self.model.clone_from(model);
        }
        if let Some(source) = row.source.as_ref().filter(|s| !s.is_empty()) {
            self.source.clone_from(source);
        }
        if let Some(pinned) = row.pinned {
            self.pinned = pinned;
        }
        if from_live {
            self.running = row.running;
        }
        let row_active = row.last_active_at.or(row.started_at).map(|ts| ts as i64);
        self.last_active_unix = self.last_active_unix.max(row_active);
        if self.session.is_none()
            && let Some(text) = row.last_reply.as_deref().or(row.preview.as_deref())
        {
            self.preview = preview_of(text);
        }
    }
}

pub(crate) fn merge_session_lists(
    existing: &mut Vec<BotChat>,
    bot_chat_id: &mut Option<String>,
    live_rows: Option<&[SessionListRow]>,
    stored_rows: Option<&[SessionListRow]>,
) {
    let mut merged: BTreeMap<String, (&SessionListRow, bool)> = BTreeMap::new();
    if let Some(rows) = stored_rows {
        for row in rows {
            let key = canonical_row_id(row);
            merged.insert(key, (row, false));
        }
    }
    if let Some(rows) = live_rows {
        for row in rows {
            let key = canonical_row_id(row);
            merged.insert(key, (row, true));
        }
    }
    for (id, (row, from_live)) in &merged {
        let is_bot_chat = row.title == CHAT_TITLE || bot_chat_id.as_deref() == Some(id.as_str());
        if is_bot_chat && bot_chat_id.is_none() {
            *bot_chat_id = Some(id.clone());
        }
        if let Some(chat) = existing.iter_mut().find(|chat| chat.id == *id) {
            chat.is_bot_chat = chat.is_bot_chat || is_bot_chat;
            chat.merge_listed(row, *from_live);
        } else {
            let mut chat = BotChat::from_id(
                id.clone(),
                row.title.clone(),
                is_bot_chat,
                row.model.clone().unwrap_or_default(),
                String::new(),
                row.last_active_at.or(row.started_at).map(|ts| ts as i64),
            );
            chat.merge_listed(row, *from_live);
            existing.push(chat);
        }
    }
    if live_rows.is_some() && stored_rows.is_some() {
        existing.retain(|chat| {
            merged.contains_key(&chat.id)
                || chat.is_bot_chat
                || !chat.outbox.is_empty()
                || chat.attach != Attach::Detached
        });
    }
}

pub(crate) fn sorted_chat_summaries(chats: &[BotChat]) -> Vec<ChatSummary> {
    let mut list: Vec<ChatSummary> = chats.iter().map(BotChat::summary).collect();
    list.sort_by(|a, b| {
        b.is_bot_chat
            .cmp(&a.is_bot_chat)
            .then_with(|| b.pinned.cmp(&a.pinned))
            .then_with(|| Reverse(a.last_active_unix).cmp(&Reverse(b.last_active_unix)))
            .then_with(|| a.id.cmp(&b.id))
    });
    list
}

pub(crate) fn preview_of(text: &str) -> String {
    let end = text
        .char_indices()
        .nth(PREVIEW_SOURCE_CHARS)
        .map_or(text.len(), |(index, _)| index);
    plain_text(&text[..end])
}

pub(crate) fn scope_slot(scope: SessionScope) -> bool {
    scope == SessionScope::Live
}

fn canonical_row_id(row: &SessionListRow) -> String {
    if !row.session_id.is_empty() {
        row.session_id.clone()
    } else if let Some(resolved) = &row.resolved_id {
        resolved.clone()
    } else {
        row.id.clone()
    }
}
