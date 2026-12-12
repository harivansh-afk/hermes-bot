use std::rc::Rc;

use async_channel::Sender;
use gpui_kit::*;
use hermes_core::{Client, Input};
use hermes_net::Command;
use hermes_ui::BotWindow;

pub(crate) fn wire_window(view: &mut BotWindow, ask: &Sender<Input>, cx: &mut Context<BotWindow>) {
    let batch = ask.clone();
    view.set_on_answer_batch(
        Rc::new(move |prompt_id, answers, _, _| {
            let _ = batch.try_send(Input::AnswerBatch {
                prompt_id: prompt_id.to_owned(),
                answers,
            });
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
