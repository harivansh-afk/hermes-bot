use hermes_core::{QueueAction, QueueOp};
use hermes_proto::PromptTarget;

use super::*;

const CONTROLS: &str = include_str!("../../../../fixtures/queue_controls.jsonl");

fn action(client: &Client, op: QueueOp) -> QueueAction {
    client
        .queue_items()
        .into_iter()
        .flat_map(|row| row.actions)
        .find(|action| action.op == op)
        .expect("queue control available")
}

fn submit(rec: &Recording) -> (Client, Effect) {
    let mut client = Client::new(SEED);
    list_bots(&mut client, rec);
    let create = one(client.step(Input::Send("start".into()), NOW));
    let effect = one(ok(
        &mut client,
        &create,
        Reply::SessionCreate(rec.snapshot(0)),
    ));
    (client, effect)
}

#[test]
fn controls_follow_owner_snapshots_and_cancel_does_not_settle_the_running_turn() {
    let rec = Recording::new(CONTROLS);
    let (mut client, _) = submit(&rec);
    let events = rec.events();
    let mut start = 0;
    for (end, op, method) in [
        (
            9,
            QueueOp::Replace("queued".into()),
            "prompt.replace_queued",
        ),
        (13, QueueOp::CancelEvenIfStarted, "prompt.cancel"),
        (16, QueueOp::Steer, "prompt.steer_queued"),
        (20, QueueOp::Resume, "prompt.resume_queue"),
    ] {
        feed(&mut client, &events[start..end]);
        start = end;
        let mut request = action(&client, op);
        let mut params = rec.sent(method)["params"].clone();
        if let QueueOp::Replace(text) = &mut request.op {
            *text = "edited".into();
        }
        let call = one(client.step(Input::Queue(request.clone()), NOW));
        assert!(client.step(Input::Queue(request), NOW).is_empty());
        assert_eq!(call.call.method(), method);
        if method == "prompt.replace_queued" {
            assert_ne!(call.call.params()["submission_id"], "second");
            params["submission_id"] = call.call.params()["submission_id"].clone();
        }
        assert_eq!(call.call.params(), params);
        let reply = if method == "prompt.resume_queue" {
            Reply::PromptResumeQueue(typed(&rec.calls(method)[0].1))
        } else {
            Reply::PromptSubmit(typed(&rec.calls(method)[0].1))
        };
        ok(&mut client, &call, reply);
    }
    assert!(client.rows().iter().any(|row| matches!(&row.body, RowBody::Assistant { streaming: true, text, .. } if !text.is_empty())));
}

#[test]
fn a_stale_cancel_never_interrupts_a_started_turn() {
    let rec = Recording::new(QUEUE);
    let mut client = open_chat(&rec);
    let events = rec.events();
    feed(&mut client, &events[..8]);
    let cancel = action(&client, QueueOp::CancelEvenIfStarted);
    let queued = client.queue_items()[0].text.clone();
    assert!(
        !client
            .rows()
            .iter()
            .any(|row| matches!(&row.body, RowBody::User { text, .. } if text == &queued))
    );
    feed(&mut client, &events[8..29]);
    assert!(client.queue_items().is_empty());
    assert_eq!(
        client
            .rows()
            .iter()
            .filter(|row| matches!(&row.body, RowBody::User { text, .. } if text == &queued))
            .count(),
        1
    );
    assert!(client.step(Input::Queue(cancel), NOW).is_empty());
}

#[test]
fn a_refused_edit_keeps_the_original_and_reopens_the_draft() {
    let rec = Recording::new(QUEUE);
    let mut client = open_chat(&rec);
    feed(&mut client, &rec.events()[..8]);
    let original = client.queue_items()[0].text.clone();
    let mut edit = action(&client, QueueOp::Replace(original.clone()));
    edit.op = QueueOp::Replace("revised".into());
    let call = one(client.step(Input::Queue(edit.clone()), NOW));
    closed(&mut client, &call);
    assert_eq!(action(&client, edit.op.clone()), edit);
    assert_eq!(client.queue_items()[1].text, original);
    let dismiss = action(&client, QueueOp::Dismiss);
    assert!(client.step(Input::Queue(dismiss), NOW).is_empty());
    assert_eq!(client.queue_items().len(), 1);
}

#[test]
fn reconnect_checks_admissions_without_repeating_unconfirmed_sends() {
    let rec = Recording::new(CONTROLS);
    let target: PromptTarget =
        serde_json::from_value(rec.sent("prompt.receipt")["params"].clone()).unwrap();
    let mut rng = 317_u64;
    for _ in 0..64 {
        let (mut client, first) = submit(&rec);
        let second = one(client.step(Input::Send("queued".into()), NOW));
        ok(
            &mut client,
            &second,
            Reply::PromptSubmit(typed(&rec.calls("prompt.submit")[1].1)),
        );
        for _ in 0..4 {
            rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1);
            client.step(Input::Conn(ConnState::Backoff), NOW);
            let resume = one(list_bots(&mut client, &rec));
            let check = one(ok(
                &mut client,
                &resume,
                Reply::SessionResume(rec.snapshot(0)),
            ));
            assert_eq!(check.call, Call::PromptReceipt(target.clone()));
            assert!(closed(&mut client, &first).is_empty());
            match rng >> 62 {
                0 => {
                    closed(&mut client, &check);
                }
                1 => {}
                _ => {
                    ok(
                        &mut client,
                        &check,
                        Reply::PromptSubmit(typed(&rec.calls("prompt.receipt")[0].1)),
                    );
                }
            }
            assert_eq!(client.queue_items().len(), 2);
            assert_eq!(
                action(&client, QueueOp::Retry).id,
                first.call.params()["submission_id"]
            );
        }
    }
}
