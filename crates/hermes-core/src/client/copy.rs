use hermes_proto::{Call, Reply, RpcError, SessionMutateParams, SessionMutateReply};

use super::{Activity, Attach, Client, Link, Purpose, empty_object};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatCopy {
    Branch,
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

    pub(super) fn copy_chat(&mut self, profile: String, session_id: String, action: ChatCopy) {
        if self.copy_pending() {
            return;
        }
        let Some(chat) = self.chat_ref(&profile, &session_id).filter(|chat| {
            self.link == Link::Online
                && self.selected() == Some(&profile)
                && self.selected_chat() == Some(&session_id)
                && chat.attach == Attach::Live
                && chat.activity() == Activity::Idle
        }) else {
            self.chat_copy = Some(Err("Open the chat and wait for it to finish first."));
            return;
        };
        let call = match action {
            ChatCopy::Export => Call::SessionExport {
                profile: profile.clone(),
                session_id: session_id.clone(),
            },
            ChatCopy::Branch => Call::SessionMutate(SessionMutateParams {
                profile: profile.clone(),
                session_id: session_id.clone(),
                expected_revision: chat.revision,
                expected_generation: Some(chat.generation()),
                request_id: self.next_request_id("branch"),
                operation: "branch".to_owned(),
                payload: empty_object(),
            }),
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
            (ChatCopy::Branch, Ok(Reply::SessionMutate(reply))) => {
                self.branch_created(profile, session_id, active, reply);
            }
            (ChatCopy::Branch, _) => {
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
