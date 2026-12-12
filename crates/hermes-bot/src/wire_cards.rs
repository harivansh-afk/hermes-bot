use std::rc::Rc;

use async_channel::Sender;
use gpui_kit::*;
use hermes_core::{Client, Input};
use hermes_net::Command;
use hermes_ui::{BatchAnswer, BotWindow};

pub(crate) fn wire_window(view: &mut BotWindow, ask: &Sender<Input>, cx: &mut Context<BotWindow>) {
    let batch = ask.clone();
    view.set_on_answer_batch(
        Rc::new(move |prompt_id, answers, window, cx| {
            let prompt_id = prompt_id.to_owned();
            let input = match answers {
                BatchAnswer::Lock(question_id, answer) => Input::LockAnswer {
                    prompt_id,
                    question_id,
                    answer,
                },
                BatchAnswer::Submit(answers) => Input::AnswerBatch { prompt_id, answers },
            };
            crate::app::dispatch(&batch, input, window, cx)
        }),
        cx,
    );
}

pub(crate) fn drain_server_replies(client: &mut Client, commands: &Sender<Command>) {
    for reply in client.take_server_replies() {
        if let Err(error) = commands.try_send(Command::ReplyServerRequest {
            id: reply.id,
            outcome: reply.outcome,
        }) && let Command::ReplyServerRequest { id, outcome: Ok(_) } = error.into_inner()
        {
            client.server_reply_refused(&id);
        }
    }
}
