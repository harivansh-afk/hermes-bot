use hermes_proto::{Call, ClarifyLock, LockResult, Reply, RpcError};

use super::{Attach, Client, Purpose};
use crate::{Question, RowBody};

impl Client {
    pub(super) fn restore_early_requests(&mut self, profile: &str, sid: &str) {
        if self.early_requests.is_empty() {
            return;
        }
        let pending: Vec<_> = self
            .early_requests
            .extract_if(.., |_, (req, _)| req.params["session_id"] == sid)
            .collect();
        if let Some(session) = self
            .chat_mut(profile, sid)
            .and_then(|chat| chat.session.as_mut())
        {
            for (_, (request, at)) in pending {
                session.apply_server_request(
                    &request.id,
                    &request.method,
                    &request.params,
                    Some(at),
                );
            }
        }
    }

    pub(super) fn lock_answer(
        &mut self,
        request_id: String,
        question_id: String,
        answer: Option<String>,
    ) {
        let Some((profile, sid)) = self.selected_chat_pair() else {
            return;
        };
        let Some(session) = self.live_session(&profile, &sid) else {
            return;
        };
        let Some(RowBody::Ask {
            question: Question::ClarifyBatch {
                questions, answers, ..
            },
            ..
        }) = session.open_question(&request_id)
        else {
            return;
        };
        let Some((last, earlier)) = questions.split_last() else {
            return;
        };
        if answers.contains_key(&last.qid) || !earlier.iter().any(|q| q.qid == question_id) {
            return;
        }
        let lock = ClarifyLock {
            profile,
            request_id,
            question_id,
            answer,
        };
        self.calls.retain(|_, purpose| {
            !matches!(purpose, Purpose::LockAnswer(_, old)
            if old.request_id == lock.request_id && old.question_id == lock.question_id)
        });
        self.call(
            Purpose::LockAnswer(sid, lock.clone()),
            Call::ClarifyLock(lock),
        );
    }

    pub(super) fn lock_result(
        &mut self,
        sid: &str,
        lock: ClarifyLock,
        result: Result<Reply, RpcError>,
    ) {
        let Some(chat) = self
            .chat_mut(&lock.profile, sid)
            .filter(|chat| chat.attach == Attach::Live)
        else {
            return;
        };
        let Some(session) = chat.session.as_mut() else {
            return;
        };
        let Some(RowBody::Ask {
            question: Question::ClarifyBatch { answers, .. },
            settled,
            ..
        }) = session.open_question(&lock.request_id)
        else {
            return;
        };
        match result {
            Ok(Reply::ClarifyLock(LockResult::Ok { remaining })) => {
                answers.insert(lock.question_id, lock.answer);
                *settled = remaining.is_empty();
            }
            Ok(Reply::ClarifyLock(LockResult::Expired)) => {
                *settled = true;
                chat.queue.error = Some("This question is no longer open.".into());
            }
            _ => {
                chat.queue.error = Some("Answer saved locally. Submit to send all answers.".into())
            }
        }
    }
}
