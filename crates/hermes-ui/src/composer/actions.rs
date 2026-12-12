use gpui_kit::Context;
use hermes_core::{ComposerAction, SlashCommand, TurnTarget};

use super::{Composer, PendingDraft};

#[derive(Default)]
pub(super) struct Actions {
    pub(super) target: Option<TurnTarget>,
    pub(super) send: Option<Box<dyn Fn(ComposerAction) -> bool>>,
    pub(super) query: Option<String>,
    hint: Option<String>,
}

impl Composer {
    pub fn set_actions(&mut self, send: impl Fn(ComposerAction) -> bool + 'static) {
        self.actions.send = Some(Box::new(send));
    }

    pub fn present_actions(
        &mut self,
        target: Option<TurnTarget>,
        (query, hint): (Option<&str>, Option<&str>),
        commands: &[SlashCommand],
        cx: &mut Context<Self>,
    ) {
        if self.actions.target != target
            || self.actions.query.as_deref() != query
            || self.actions.hint.as_deref() != hint
        {
            self.actions.target = target;
            self.actions.query = query.map(str::to_owned);
            self.actions.hint = hint.map(str::to_owned);
            cx.notify();
        }
        self.set_commands(commands, cx);
    }

    pub(super) fn command_hint(&self, value: &str) -> Option<&str> {
        self.actions.hint.as_deref().filter(|_| {
            self.actions.query.as_deref() == Some(value)
                && self.slash_dismissed.as_deref() != Some(value)
        })
    }

    pub(super) fn request_completion(&self, value: &str) {
        if value.starts_with('/')
            && !value.contains('\n')
            && let Some(send) = &self.actions.send
            && let Some((profile, session_id)) = &self.owner
        {
            send(ComposerAction::Complete {
                profile: profile.clone(),
                session_id: session_id.clone(),
                text: value.to_owned(),
            });
        }
    }

    pub(super) fn can_steer(&self, text: &str) -> bool {
        self.can_send(text) && self.attachments.is_empty() && self.reply.is_none()
    }

    pub(super) fn steer(&mut self, cx: &mut Context<Self>) {
        let text = self.text(cx);
        let (Some(target), Some(send)) = (&self.actions.target, &self.actions.send) else {
            return;
        };
        if !self.can_steer(&text)
            || !self.owner.as_ref().is_some_and(|(profile, session)| {
                profile == &target.profile && session.as_ref() == Some(&target.session_id)
            })
        {
            return;
        }
        if send(ComposerAction::Steer(target.clone(), text.clone())) {
            self.pending = Some(PendingDraft {
                profile: target.profile.clone(),
                session_id: Some(target.session_id.clone()),
                text,
                reply: None,
            });
            self.attach_menu_open = false;
            cx.notify();
        }
    }
}
