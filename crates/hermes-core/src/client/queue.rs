use std::collections::BTreeMap;

use hermes_proto::{PendingPrompt, PromptSubmitReply, PromptTarget};

use super::{Attach, BotChat, Call, Client, Outgoing, Purpose, Reply, RpcError, Session};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QueueOp {
    Check,
    Retry,
    Dismiss,
    Replace(String),
    Steer,
    CancelEvenIfStarted,
    Resume,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueueAction {
    pub profile: String,
    pub session_id: String,
    pub id: String,
    pub op: QueueOp,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueueItem {
    pub id: String,
    pub status: String,
    pub text: String,
    pub actions: Vec<QueueAction>,
}

#[derive(Debug)]
enum Delivery {
    Failed(String),
    Received(PromptSubmitReply),
    Uncertain(String),
    Checking(String),
}

#[derive(Debug, Default)]
pub(crate) struct Queue {
    deliveries: BTreeMap<String, Delivery>,
    busy: bool,
    pub(super) error: Option<String>,
    edit: Option<(String, String)>,
}

impl Queue {
    pub(super) fn disconnected(&mut self, outbox: &[Outgoing]) {
        if self.busy {
            self.error = Some("Queue change unconfirmed".into());
            self.busy = false;
        }
        for item in outbox.iter().filter(|item| item.sent) {
            let delivery = self
                .deliveries
                .entry(item.submission_id.clone())
                .or_insert_with(|| Delivery::Failed("Delivery unknown".into()));
            match delivery {
                Delivery::Received(receipt) => {
                    *delivery = Delivery::Uncertain(receipt.admission_id.clone())
                }
                Delivery::Checking(id) => *delivery = Delivery::Uncertain(id.clone()),
                _ => {}
            }
        }
    }

    pub(super) fn reconcile(&mut self, outbox: &mut Vec<Outgoing>, session: &Session) {
        self.edit = self.edit.take().filter(|(id, _)| {
            session
                .pending()
                .iter()
                .any(|prompt| prompt.admission_id == *id)
        });
        outbox.retain(|item| {
            if !session.has_submission(&item.submission_id) {
                return true;
            }
            self.deliveries.remove(&item.submission_id);
            false
        });
    }

    pub(super) fn checks(
        &mut self,
        profile: &str,
        session_id: &str,
    ) -> Vec<(String, PromptTarget)> {
        self.deliveries
            .iter_mut()
            .filter_map(|(submission_id, delivery)| {
                let Delivery::Uncertain(id) = delivery else {
                    return None;
                };
                let target = PromptTarget {
                    profile: profile.into(),
                    session_id: session_id.into(),
                    admission_id: id.clone(),
                };
                *delivery = Delivery::Checking(id.clone());
                Some((submission_id.clone(), target))
            })
            .collect()
    }

    fn outgoing(&self, item: &Outgoing, owner: &(String, String)) -> QueueItem {
        let mut row = QueueItem::new(&item.submission_id, "Waiting", &item.text);
        match self.deliveries.get(&item.submission_id) {
            Some(Delivery::Failed(reason)) => {
                row.status.clone_from(reason);
                row.allow(owner, QueueOp::Retry);
                row.allow(owner, QueueOp::Dismiss);
            }
            Some(Delivery::Received(receipt)) => {
                row.status = status(&receipt.status).into();
                row.allow(owner, QueueOp::Check);
            }
            Some(Delivery::Uncertain(_)) => {
                row.status = "Delivery unknown".into();
                row.allow(owner, QueueOp::Check);
            }
            Some(Delivery::Checking(_)) => row.status = "Checking delivery".into(),
            None => {}
        }
        row
    }
}

fn status(value: &str) -> &'static str {
    match value {
        "queued" => "Queued",
        "started" => "Running",
        _ => "Delivery unknown",
    }
}

impl QueueItem {
    fn new(id: &str, status: &str, text: &str) -> Self {
        Self {
            id: id.into(),
            status: status.into(),
            text: text.into(),
            actions: Vec::new(),
        }
    }

    fn allow(&mut self, owner: &(String, String), op: QueueOp) {
        self.actions.push(QueueAction {
            profile: owner.0.clone(),
            session_id: owner.1.clone(),
            id: self.id.clone(),
            op,
        });
    }

    fn pending(
        prompt: &PendingPrompt,
        session: &Session,
        owner: &(String, String),
        queue: &Queue,
    ) -> Self {
        let label = if prompt.steering {
            "Steering"
        } else {
            status(&prompt.status)
        };
        let mut row = Self::new(&prompt.admission_id, label, &prompt.text);
        if prompt.status != "queued" || prompt.steering {
            return row;
        }
        if prompt.controls.iter().any(|control| control == "replace") {
            let draft = queue
                .edit
                .as_ref()
                .filter(|(id, _)| id == &prompt.admission_id)
                .map_or(&prompt.text, |(_, text)| text);
            row.allow(owner, QueueOp::Replace(draft.clone()));
        }
        if session.is_running() && prompt.controls.iter().any(|control| control == "steer") {
            row.allow(owner, QueueOp::Steer);
        }
        row.allow(owner, QueueOp::CancelEvenIfStarted);
        row
    }
}

impl BotChat {
    pub(super) fn show_in_queue(&self, item: &Outgoing) -> bool {
        match self.queue.deliveries.get(&item.submission_id) {
            Some(Delivery::Failed(_) | Delivery::Uncertain(_) | Delivery::Checking(_)) => true,
            Some(Delivery::Received(receipt)) if receipt.status != "queued" => {
                receipt.status != "started"
            }
            _ => self.session.as_ref().is_some_and(|session| {
                (session.is_running() && self.stop_generation != Some(session.generation()))
                    || !session.pending().is_empty()
                    || self
                        .outbox
                        .first()
                        .is_some_and(|first| first.submission_id != item.submission_id && item.sent)
            }),
        }
    }
}

impl Client {
    pub fn queue_items(&self) -> Vec<QueueItem> {
        let Some(bot) = self.selected_bot() else {
            return Vec::new();
        };
        let Some(chat) = bot.active_chat() else {
            return Vec::new();
        };
        let owner = (bot.profile.clone(), chat.id.clone());
        let mut rows = Vec::new();
        if let Some(error) = &chat.queue.error {
            let mut row = QueueItem::new("", error, "");
            row.allow(&owner, QueueOp::Dismiss);
            rows.push(row);
        }
        if let Some(session) = &chat.session {
            if session.queue_held {
                let mut row = QueueItem::new("", "Queue held", "");
                row.allow(&owner, QueueOp::Resume);
                rows.push(row);
            }
            rows.extend(
                session
                    .pending()
                    .iter()
                    .filter(|prompt| session.waiting(prompt))
                    .map(|prompt| QueueItem::pending(prompt, session, &owner, &chat.queue)),
            );
        }
        rows.extend(
            chat.outbox
                .iter()
                .filter(|item| chat.show_in_queue(item))
                .map(|item| chat.queue.outgoing(item, &owner)),
        );
        if chat.attach != Attach::Live || chat.queue.busy {
            for row in &mut rows {
                row.actions.clear();
            }
        }
        rows
    }

    pub(super) fn submit_result(
        &mut self,
        profile: &str,
        session_id: &str,
        id: &str,
        result: Result<Reply, RpcError>,
    ) {
        let Some(chat) = self.chat_mut(profile, session_id) else {
            return;
        };
        if !chat.outbox.iter().any(|item| item.submission_id == id) {
            return;
        }
        let delivery = match result {
            Ok(Reply::PromptSubmit(receipt)) if receipt.status == "terminal" => {
                chat.outbox.retain(|item| item.submission_id != id);
                chat.queue.deliveries.remove(id);
                if let Some(outcome) = receipt.outcome.filter(|value| value != "completed") {
                    chat.queue.error = Some(format!("Turn ended: {outcome}"));
                }
                return;
            }
            Ok(Reply::PromptSubmit(receipt)) => Delivery::Received(receipt),
            Err(error) => match chat.queue.deliveries.remove(id) {
                Some(Delivery::Checking(admission)) => Delivery::Uncertain(admission),
                _ => Delivery::Failed(format!("Send failed: {}", error.message)),
            },
            _ => return,
        };
        chat.queue.deliveries.insert(id.to_owned(), delivery);
    }

    pub(super) fn queue_action(&mut self, action: QueueAction) {
        if !self
            .queue_items()
            .iter()
            .flat_map(|row| &row.actions)
            .any(|allowed| action.permitted_by(allowed))
        {
            return;
        }
        let profile = &action.profile;
        let sid = &action.session_id;
        let Some(chat) = self.chat_mut(profile, sid) else {
            return;
        };
        chat.queue.error = None;
        match &action.op {
            QueueOp::Dismiss => {
                chat.outbox.retain(|item| item.submission_id != action.id);
                chat.queue.deliveries.remove(&action.id);
            }
            QueueOp::Retry => {
                if let Some(item) = chat
                    .outbox
                    .iter_mut()
                    .find(|item| item.submission_id == action.id)
                {
                    item.sent = false;
                    chat.queue.deliveries.remove(&action.id);
                    self.live(profile, sid);
                }
            }
            QueueOp::Check => {
                if let Some(Delivery::Received(receipt)) = chat.queue.deliveries.get(&action.id) {
                    let delivery = Delivery::Uncertain(receipt.admission_id.clone());
                    chat.queue.deliveries.insert(action.id, delivery);
                }
                self.live(profile, sid);
            }
            _ => {
                chat.queue.busy = true;
                if let QueueOp::Replace(text) = &action.op {
                    chat.queue.edit = Some((action.id.clone(), text.clone()));
                }
                let call = action.control_call(self);
                self.call(Purpose::Queue(action), call);
            }
        }
    }

    pub(super) fn queue_result(&mut self, action: QueueAction, result: Result<Reply, RpcError>) {
        let Some(chat) = self.chat_mut(&action.profile, &action.session_id) else {
            return;
        };
        chat.queue.busy = false;
        if let Err(error) = result {
            chat.queue.error = Some(format!("Queue change failed: {}", error.message));
        }
    }
}

impl QueueAction {
    fn permitted_by(&self, allowed: &Self) -> bool {
        self.profile == allowed.profile
            && self.session_id == allowed.session_id
            && self.id == allowed.id
            && match (&self.op, &allowed.op) {
                (QueueOp::Replace(text), QueueOp::Replace(_)) => !text.trim().is_empty(),
                _ => self.op == allowed.op,
            }
    }

    fn control_call(&self, client: &mut Client) -> Call {
        let target = PromptTarget {
            profile: self.profile.clone(),
            session_id: self.session_id.clone(),
            admission_id: self.id.clone(),
        };
        match &self.op {
            QueueOp::Steer => Call::PromptSteerQueued(target),
            QueueOp::CancelEvenIfStarted => Call::PromptCancel(target),
            QueueOp::Replace(text) => Call::PromptReplaceQueued {
                target,
                submission_id: client.next_request_id("edit"),
                text: text.clone(),
            },
            QueueOp::Resume => Call::PromptResumeQueue {
                profile: target.profile,
                session_id: target.session_id,
            },
            _ => unreachable!(),
        }
    }
}
