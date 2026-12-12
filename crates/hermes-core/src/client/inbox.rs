use hermes_proto::{Call, InboxItem, Reply, RpcError, SessionRead};

use super::{Client, Link, Purpose, RPC_ERR_METHOD_NOT_FOUND};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Inbox {
    pub items: Vec<InboxItem>,
    pub error: Option<&'static str>,
}

impl Client {
    pub fn inbox(&self) -> Option<&Inbox> {
        self.selected_bot()?.inbox.as_ref()
    }

    pub(super) fn inbox_item(&self, session_id: &str) -> Option<&InboxItem> {
        self.inbox()?
            .items
            .iter()
            .find(|i| i.session_id == session_id)
    }

    pub(super) fn list_inbox(&mut self, profile: String) {
        self.calls
            .retain(|_, p| !matches!(p, Purpose::InboxList(owner) if *owner == profile));
        self.call(
            Purpose::InboxList(profile.clone()),
            Call::InboxList { profile },
        );
    }

    pub(super) fn inbox_listed(&mut self, profile: &str, reply: Result<Reply, RpcError>) {
        let Some(bot) = self.bot_mut(profile) else {
            return;
        };
        match reply {
            Ok(Reply::InboxList(list)) => {
                bot.inbox = Some(Inbox {
                    items: list.items,
                    error: None,
                });
            }
            Err(error) if error.code == RPC_ERR_METHOD_NOT_FOUND => bot.inbox = None,
            _ => bot.inbox.get_or_insert_default().error = Some("Could not load results."),
        }
    }

    pub(super) fn set_inbox_read(&mut self, profile: &str, session_id: &str, read: bool) {
        if self.link != Link::Online {
            return;
        }
        let target = SessionRead {
            profile: profile.to_owned(),
            session_id: session_id.to_owned(),
        };
        if self
            .calls
            .values()
            .any(|p| matches!(p, Purpose::InboxRead(t) if t == &target))
        {
            return;
        }
        self.call(
            Purpose::InboxRead(target.clone()),
            Call::InboxRead { target, read },
        );
    }

    pub(super) fn inbox_read(&mut self, target: SessionRead, reply: Result<Reply, RpcError>) {
        let Some(bot) = self.bot_mut(&target.profile) else {
            return;
        };
        let Some(inbox) = &mut bot.inbox else {
            return;
        };
        let unread = match reply {
            Ok(Reply::InboxRead(result)) if result.session_id == target.session_id => result.unread,
            _ => {
                inbox.error = Some("Could not update read status.");
                return;
            }
        };
        inbox.error = None;
        if let Some(item) = inbox
            .items
            .iter_mut()
            .find(|i| i.session_id == target.session_id)
        {
            item.unread = unread;
        }
        if let Some(chat) = bot.chats.iter_mut().find(|c| c.id == target.session_id) {
            chat.unread = unread;
            bot.unread = bot.chats.iter().any(|c| c.unread);
        }
        self.calls
            .retain(|_, p| !matches!(p, Purpose::InboxList(owner) if *owner == target.profile));
    }
}
