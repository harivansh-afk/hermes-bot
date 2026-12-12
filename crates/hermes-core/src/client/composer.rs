use hermes_proto::{SlashExecParams, SlashExecReply, SlashParams, SlashReply, SteerParams};

use super::{Attach, Call, Client, Link, Purpose, Reply, RpcError, SlashCommand, Submission};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TurnTarget {
    pub profile: String,
    pub session_id: String,
    pub generation: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ComposerAction {
    Steer(TurnTarget, String),
    Complete {
        profile: String,
        session_id: Option<String>,
        text: String,
    },
}

impl Client {
    pub(super) fn start_slash(&mut self, draft: Submission) {
        if self.link != Link::Online {
            self.submission_accepted = Some(false);
            return;
        }
        let chat = self.selected_bot().and_then(|bot| bot.active_chat());
        if chat.is_some_and(|chat| chat.attach == Attach::Live) {
            self.execute_slash(draft);
            return;
        }
        let canonical = chat.is_none_or(|chat| chat.is_bot_chat);
        let profile = draft.profile.clone();
        let sid = draft.session_id.clone();
        self.waiting_slash = Some(draft);
        self.attach_chat(&profile, sid.as_deref(), canonical);
    }

    pub(super) fn resume_slash(&mut self, profile: &str, sid: &str) {
        let Some(draft) = &self.waiting_slash else {
            return;
        };
        let matches_chat = match draft.session_id.as_deref() {
            Some(id) => id == sid,
            None => self
                .chat_ref(profile, sid)
                .is_some_and(|chat| chat.is_bot_chat),
        };
        if draft.profile == profile
            && matches_chat
            && let Some(mut draft) = self.waiting_slash.take()
        {
            draft.session_id = Some(sid.into());
            self.execute_slash(draft);
        }
    }

    fn execute_slash(&mut self, draft: Submission) {
        let Some(sid) = draft
            .session_id
            .as_ref()
            .filter(|_| self.draft_matches(&draft))
        else {
            self.submission_accepted = Some(false);
            return;
        };
        let params = SlashExecParams {
            profile: draft.profile.clone(),
            session_id: sid.clone(),
            command: draft.text.clone(),
            ask_owner: self.next_request_id("slash"),
        };
        let generation = self.interrupt_target(&draft);
        self.call(
            Purpose::SlashExec(draft, generation),
            Call::SlashExec(params),
        );
    }

    pub(super) fn slash_result(
        &mut self,
        draft: Submission,
        generation: Option<u64>,
        result: Result<Reply, RpcError>,
        now: i64,
    ) {
        let (accepted, feedback) = match result {
            Ok(Reply::SlashExec(SlashExecReply::Exec { output })) => (true, Some(output)),
            Ok(Reply::SlashExec(SlashExecReply::Send {
                message,
                display,
                notice,
            })) if self.draft_matches(&draft) && !message.trim().is_empty() => {
                if generation.is_some() && generation == self.interrupt_target(&draft) {
                    self.interrupt(false);
                }
                self.send(display, Some(message), now);
                (true, notice)
            }
            Err(error) => {
                let detail = error.data.as_ref().and_then(|data| data["detail"].as_str());
                (false, Some(detail.unwrap_or(&error.message).to_owned()))
            }
            _ => (
                false,
                Some("Command prompt not sent. Check the draft and try again.".into()),
            ),
        };
        self.submission_accepted = Some(accepted);
        if let Some(sid) = draft.session_id
            && let Some(chat) = self.chat_mut(&draft.profile, &sid)
        {
            chat.queue.error = feedback.filter(|text| !text.is_empty());
        }
    }

    pub fn steer_target(&self) -> Option<TurnTarget> {
        let bot = self.selected_bot()?;
        let chat = bot.active_chat()?;
        let session = chat.session.as_ref()?;
        if chat.attach != Attach::Live
            || !session.is_running()
            || chat.stop_generation == Some(session.generation())
            || !chat.draft_attachments.is_empty()
            || self.selected_uploads().next().is_some()
            || self.calls.values().any(|p| matches!(p, Purpose::Steer(_)))
        {
            return None;
        }
        Some(TurnTarget {
            profile: bot.profile.clone(),
            session_id: chat.id.clone(),
            generation: session.generation(),
        })
    }

    pub(super) fn composer_action(&mut self, action: ComposerAction) {
        match action {
            ComposerAction::Steer(target, text) => {
                if text.trim().is_empty() || self.steer_target().as_ref() != Some(&target) {
                    self.submission_accepted = Some(false);
                    return;
                }
                let params = SteerParams {
                    profile: target.profile.clone(),
                    session_id: target.session_id.clone(),
                    execution_generation: target.generation,
                    text,
                };
                self.call(Purpose::Steer(target), Call::SessionSteer(params));
            }
            ComposerAction::Complete {
                profile,
                session_id,
                text,
            } => {
                if self.selected() == Some(&profile)
                    && self.selected_chat() == session_id.as_deref()
                {
                    self.complete_slash(SlashParams {
                        profile,
                        session_id,
                        text,
                    });
                }
            }
        }
    }

    pub(super) fn steer_result(&mut self, target: TurnTarget, reply: Result<Reply, RpcError>) {
        let accepted = matches!(reply, Ok(Reply::SessionSteer(ref result))
            if result.status == "queued" && result.execution_generation == target.generation);
        self.submission_accepted = Some(accepted);
        if !accepted && let Some(chat) = self.chat_mut(&target.profile, &target.session_id) {
            chat.queue.error = Some("Steering unconfirmed. Check the turn before retrying.".into());
        }
    }

    pub(super) fn composer_disconnected(&mut self) {
        self.cancel_completion();
        if self.waiting_slash.take().is_some() {
            self.submission_accepted = Some(false);
        }
        if let Some(Purpose::SlashExec(draft, _)) = self
            .calls
            .values()
            .find(|p| matches!(p, Purpose::SlashExec(..)))
        {
            self.submission_accepted = Some(false);
            let draft = draft.clone();
            if let Some(sid) = draft.session_id
                && let Some(chat) = self.chat_mut(&draft.profile, &sid)
            {
                chat.queue.error = Some("Command unconfirmed after disconnect".into());
            }
        }
        if let Some(Purpose::Steer(target)) =
            self.calls.values().find(|p| matches!(p, Purpose::Steer(_)))
        {
            self.submission_accepted = Some(false);
            let target = target.clone();
            if let Some(chat) = self.chat_mut(&target.profile, &target.session_id) {
                chat.queue.error = Some("Steering unconfirmed after disconnect".into());
            }
        }
    }

    pub(super) fn cancel_completion(&mut self) {
        self.calls.retain(|_, purpose| {
            !matches!(
                purpose,
                Purpose::CompleteSlash(_) | Purpose::ResolveCommand | Purpose::Commands(_)
            )
        });
        self.completion = None;
        self.command_hint = None;
        self.commands.clear();
    }

    pub(super) fn skills_changed(&mut self) {
        if let Some(text) = self.completion.take()
            && let Some(profile) = self.selected.clone()
        {
            self.complete_slash(SlashParams {
                profile,
                session_id: self.selected_chat().map(str::to_owned),
                text,
            });
        } else {
            self.cancel_completion();
            self.list_commands();
        }
    }

    fn complete_slash(&mut self, params: SlashParams) {
        self.cancel_completion();
        if self.link != Link::Online || !params.text.starts_with('/') {
            return;
        }
        if let Some(name) = params.text[1..].strip_suffix(' ')
            && !name.is_empty()
            && !name.contains(char::is_whitespace)
        {
            self.call(
                Purpose::ResolveCommand,
                Call::CommandResolve {
                    profile: params.profile.clone(),
                    name: name.into(),
                },
            );
        }
        self.completion = Some(params.text.clone());
        self.call(
            Purpose::CompleteSlash(params.text.clone()),
            Call::CompleteSlash(params),
        );
    }

    pub(super) fn completed_slash(&mut self, text: String, reply: SlashReply) {
        let prefix: String = text.chars().take(reply.replace_from).collect();
        self.commands = reply
            .items
            .into_iter()
            .map(|item| {
                let value = if prefix == "/" {
                    item.text.trim_start_matches('/')
                } else {
                    &item.text
                };
                SlashCommand {
                    name: format!("{prefix}{value}"),
                    category: item.kind.unwrap_or_default(),
                    description: item.meta,
                }
            })
            .collect();
    }

    pub fn completion(&self) -> (Option<&str>, Option<&str>) {
        (self.completion.as_deref(), self.command_hint.as_deref())
    }
}
