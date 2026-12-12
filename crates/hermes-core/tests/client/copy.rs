use hermes_core::ChatCopy;

use super::*;

const COPY: &str = include_str!("../../../../fixtures/chat_copy.jsonl");
const BRANCH_MESSAGE: &str = include_str!("../../../../fixtures/branch_message.jsonl");

fn opened(recording: &Recording, snapshot: SessionSnapshot) -> Client {
    let mut client = Client::new(SEED);
    list_bots(&mut client, recording);
    let create = one(client.step(
        Input::CreateChat {
            profile: "default".into(),
        },
        NOW,
    ));
    ok(
        &mut client,
        &create,
        Reply::SessionCreate(Box::new(snapshot)),
    );
    client
}

fn copy(client: &Client, action: ChatCopy) -> Input {
    Input::CopyChat {
        profile: client.selected().unwrap().to_owned(),
        session_id: client.selected_chat().unwrap().to_owned(),
        action,
    }
}

fn begin(action: ChatCopy) -> (Client, Recording, Effect) {
    let recording = Recording::new(COPY);
    let snapshot = serde_json::from_value(recording.result("session.resume")).unwrap();
    let mut client = opened(&recording, snapshot);
    let input = copy(&client, action);
    let effect = one(client.step(input.clone(), NOW));
    assert!(client.step(input, NOW).is_empty());
    (client, recording, effect)
}

#[test]
fn branching_from_a_partial_window_uses_the_stored_boundary_and_opens_the_prefix() {
    let recording = Recording::new(BRANCH_MESSAGE);
    let mut snapshot: SessionSnapshot =
        serde_json::from_value(recording.result("session.resume")).unwrap();
    snapshot.display_messages.as_mut().unwrap().remove(0);
    let mut client = opened(&recording, snapshot);
    let row = client.rows()[0].id;
    let server_id = client.branch_points().unwrap()[&row];
    let input = copy(&client, ChatCopy::BranchAt { row, server_id });
    let effect = one(client.step(input.clone(), NOW));
    assert!(client.step(input, NOW).is_empty());
    let mut expected = recording.sent("session.mutate")["params"].clone();
    expected["request_id"] = effect.call.params()["request_id"].clone();
    assert_eq!(effect.call.params(), expected);
    let receipt = serde_json::from_value(recording.result("session.mutate")).unwrap();
    let effects = ok(&mut client, &effect, Reply::SessionMutate(receipt));
    let child = recording.result("session.transcript");
    assert!(
        effects.iter().any(
            |e| matches!(&e.call, Call::SessionResume(p) if child["session_id"] == p.session_id)
        )
    );
    let rows = child["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1]["text"], "First answer.");
}

#[test]
fn live_turn_receipts_bind_each_user_and_answer_before_resume() {
    let recording = Recording::new(BRANCH_MESSAGE);
    let mut client = opened(&recording, *recording.snapshot(0));
    let events = recording.events();
    for event in events
        .iter()
        .take_while(|event| !matches!(event.event, Event::SessionUpdated(_)))
    {
        client.step(Input::Event(Box::new(event.clone())), NOW);
    }
    let points = client.branch_points().unwrap();
    let rows = client.rows();
    let stored = recording.result("session.resume");
    let expected = stored["display_messages"].as_array().unwrap();
    assert_eq!(rows.len(), expected.len());
    for (row, message) in rows.iter().zip(expected) {
        assert_eq!(message["row_id"], points[&row.id]);
    }
}

#[test]
fn a_message_branch_never_falls_back_to_the_whole_chat_or_a_different_owner() {
    let recording = Recording::new(BRANCH_MESSAGE);
    let snapshot: SessionSnapshot =
        serde_json::from_value(recording.result("session.resume")).unwrap();
    let mut client = opened(&recording, snapshot.clone());
    let row = client.rows()[0].id;
    let server_id = client.branch_points().unwrap()[&row];
    let input = copy(&client, ChatCopy::BranchAt { row, server_id });
    let stale = copy(
        &client,
        ChatCopy::BranchAt {
            row,
            server_id: server_id + 1,
        },
    );
    assert!(client.step(stale, NOW).is_empty());
    assert!(matches!(client.take_chat_copy(), Some(Err(_))));
    client.step(Input::Conn(ConnState::Backoff), NOW);
    assert!(client.branch_points().is_none());
    assert!(client.step(input.clone(), NOW).is_empty());
    let mut busy = snapshot.clone();
    busy.running = true;
    let mut client = opened(&recording, busy);
    assert!(client.branch_points().is_none());
    assert!(client.step(input.clone(), NOW).is_empty());
    let mut other = snapshot.clone();
    other.session_id = "other".into();
    let mut client = opened(&recording, other);
    assert!(client.step(input.clone(), NOW).is_empty());
    let mut missing = snapshot;
    missing.display_messages.as_mut().unwrap()[0].row_id = None;
    let mut client = opened(&recording, missing);
    assert!(!client.branch_points().unwrap().contains_key(&row));
    assert!(client.step(input, NOW).is_empty());
}

#[test]
fn branch_preserves_the_original_and_resumes_only_the_returned_child() {
    let (mut client, recording, effect) = begin(ChatCopy::Branch);
    let mut expected = recording.sent("session.mutate")["params"].clone();
    expected["request_id"] = effect.call.params()["request_id"].clone();
    assert_eq!(effect.call.params(), expected);
    let receipt: SessionMutateReply =
        serde_json::from_value(recording.result("session.mutate")).unwrap();
    let child = receipt.branched_session_id.clone().unwrap();
    let parent = receipt.session_id.clone();
    let effects = ok(&mut client, &effect, Reply::SessionMutate(receipt));
    assert_eq!(client.selected_chat(), Some(child.as_str()));
    assert!(client.chats("default").iter().any(|chat| chat.id == parent));
    assert!(
        effects
            .iter()
            .any(|e| matches!(&e.call, Call::SessionResume(p) if p.session_id == child))
    );
}

#[test]
fn navigation_cancels_pending_export_and_branch_navigation() {
    for action in [ChatCopy::Export, ChatCopy::Branch] {
        let (mut client, recording, effect) = begin(action);
        client.step(
            Input::SelectChat {
                profile: "default".into(),
                session_id: "other".into(),
            },
            NOW,
        );
        let reply = match action {
            ChatCopy::Export => Reply::SessionExport("original".into()),
            ChatCopy::Branch | ChatCopy::BranchAt { .. } => Reply::SessionMutate(
                serde_json::from_value(recording.result("session.mutate")).unwrap(),
            ),
        };
        ok(&mut client, &effect, reply);
        assert_eq!(client.selected_chat(), Some("other"));
        assert_eq!(client.take_chat_copy(), None);
    }
}

#[test]
fn export_uses_redacted_markdown_and_delivers_content_once() {
    let (mut client, recording, effect) = begin(ChatCopy::Export);
    assert_eq!(
        effect.call.params(),
        recording.sent("session.export")["params"]
    );
    let content = recording.result("session.export")["content"]
        .as_str()
        .unwrap()
        .to_owned();
    ok(&mut client, &effect, Reply::SessionExport(content.clone()));
    assert_eq!(client.take_chat_copy(), Some(Ok(content)));
    assert_eq!(client.take_chat_copy(), None);
}

#[test]
fn failed_branch_is_not_retried_and_a_stale_menu_cannot_export_another_profile() {
    let (mut client, _, effect) = begin(ChatCopy::Branch);
    let session_id = client.selected_chat().unwrap().to_owned();
    assert!(closed(&mut client, &effect).is_empty());
    assert!(matches!(client.take_chat_copy(), Some(Err(_))));
    assert_eq!(client.selected_chat(), Some(session_id.as_str()));
    let input = Input::CopyChat {
        profile: "other".to_owned(),
        session_id,
        action: ChatCopy::Export,
    };
    assert!(client.step(input, NOW).is_empty());
    assert!(matches!(client.take_chat_copy(), Some(Err(_))));
}

#[test]
fn mismatched_branch_and_lost_export_never_change_the_selected_chat() {
    let (mut client, recording, effect) = begin(ChatCopy::Branch);
    let mut receipt: SessionMutateReply =
        serde_json::from_value(recording.result("session.mutate")).unwrap();
    let parent = std::mem::replace(&mut receipt.session_id, "other".to_owned());
    assert!(ok(&mut client, &effect, Reply::SessionMutate(receipt)).is_empty());
    assert_eq!(client.selected_chat(), Some(parent.as_str()));
    assert!(matches!(client.take_chat_copy(), Some(Err(_))));
    let (mut client, _, effect) = begin(ChatCopy::Export);
    client.step(Input::Conn(ConnState::Backoff), NOW);
    assert!(matches!(client.take_chat_copy(), Some(Err(_))));
    ok(
        &mut client,
        &effect,
        Reply::SessionExport("stale".to_owned()),
    );
    assert_eq!(client.take_chat_copy(), None);
}
