use std::collections::BTreeMap;

use hermes_proto::{Call, Json, Reply, RpcError, SessionMutateParams, SessionMutateReply};

use super::{Activity, Attach, BotChat, Client, Link, Purpose, RowId, empty_object, json_object};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatCopy {
    Branch,
    BranchAt { row: RowId, server_id: u64 },
    Export,
}

impl Client {
    pub fn take_chat_copy(&mut self) -> Option<Result<String, &'static str>> {
        self.chat_copy.take()
    }

    pub(super) fn copy_pending(&self) -> bool {
        self.calls
            .values()
            .any(|p| matches!(p, Purpose::CopyChat { .. }))
    }

    fn copy_source(&self, profile: &str, session_id: &str) -> Option<&BotChat> {
        self.chat_ref(profile, session_id).filter(|chat| {
            self.link == Link::Online
                && self.selected() == Some(profile)
                && self.selected_chat() == Some(session_id)
                && chat.attach == Attach::Live
                && chat.activity() == Activity::Idle
        })
    }

    pub fn branch_points(&self) -> Option<&BTreeMap<RowId, u64>> {
        let chat = self.copy_source(self.selected()?, self.selected_chat()?)?;
        if self.copy_pending() || !chat.outbox.is_empty() || !chat.summary().is_chat() {
            return None;
        }
        Some(&chat.session.as_ref()?.row_to_server_id)
    }

    fn branch_payload(&self, row: RowId, server_id: u64) -> Option<Json> {
        if self.branch_points()?.get(&row) != Some(&server_id) {
            return None;
        }
        self.active_session()?.row_role(row)?;
        Some(json_object([("through_message_id", server_id.into())]))
    }

    pub(super) fn copy_chat(&mut self, profile: String, session_id: String, action: ChatCopy) {
        if self.copy_pending() {
            return;
        }
        let Some(chat) = self.copy_source(&profile, &session_id) else {
            self.chat_copy = Some(Err("Open the chat and wait for it to finish first."));
            return;
        };
        let payload = match action {
            ChatCopy::BranchAt { row, server_id } => self.branch_payload(row, server_id),
            ChatCopy::Branch | ChatCopy::Export => Some(empty_object()),
        };
        let Some(payload) = payload else {
            self.chat_copy = Some(Err("This message is no longer available to branch from."));
            return;
        };
        let call = match action {
            ChatCopy::Export => Call::SessionExport {
                profile: profile.clone(),
                session_id: session_id.clone(),
            },
            ChatCopy::Branch | ChatCopy::BranchAt { .. } => {
                Call::SessionMutate(SessionMutateParams {
                    profile: profile.clone(),
                    session_id: session_id.clone(),
                    expected_revision: chat.revision,
                    expected_generation: Some(chat.generation()),
                    request_id: self.next_request_id("branch"),
                    operation: "branch".to_owned(),
                    payload,
                })
            }
        };
        self.call(
            Purpose::CopyChat {
                profile,
                session_id,
                action,
                select: true,
            },
            call,
        );
    }

    pub(super) fn copied_chat(
        &mut self,
        profile: &str,
        session_id: &str,
        action: ChatCopy,
        select: bool,
        outcome: Result<Reply, RpcError>,
    ) {
        let active =
            select && self.selected() == Some(profile) && self.selected_chat() == Some(session_id);
        match (action, outcome) {
            (ChatCopy::Export, Ok(Reply::SessionExport(content))) => {
                if active {
                    self.chat_copy = Some(Ok(content));
                }
            }
            (ChatCopy::Branch | ChatCopy::BranchAt { .. }, Ok(Reply::SessionMutate(reply))) => {
                self.branch_created(profile, session_id, active, reply);
            }
            (ChatCopy::Branch | ChatCopy::BranchAt { .. }, _) => {
                self.chat_copy = Some(Err(
                    "Could not branch the chat. Check the chat list before trying again.",
                ))
            }
            (ChatCopy::Export, _) => self.chat_copy = Some(Err("Could not export the chat.")),
        }
    }

    fn branch_created(
        &mut self,
        profile: &str,
        parent: &str,
        active: bool,
        mut reply: SessionMutateReply,
    ) {
        let child = reply.branched_session_id.take().filter(|id| {
            reply.session_id == parent
                && reply.operation == "branch"
                && !id.is_empty()
                && id != parent
        });
        let Some(child) = child else {
            self.chat_copy = Some(Err("Hermes did not return a new chat."));
            return;
        };
        self.apply_mutate_reply(profile, parent, reply);
        if active {
            self.select_chat(profile, &child);
        }
        self.list_chats(profile);
    }
}
