use hermes_core::ChatCopy;

use super::*;

const COPY: &str = include_str!("../../../../fixtures/chat_copy.jsonl");

fn begin(action: ChatCopy) -> (Client, Recording, Effect) {
    let recording = Recording::new(COPY);
    let mut client = Client::new(SEED);
    list_bots(&mut client, &recording);
    let snapshot: SessionSnapshot =
        serde_json::from_value(recording.result("session.resume")).unwrap();
    let session_id = snapshot.session_id.clone();
    let profile = "default".to_owned();
    let create = one(client.step(
        Input::CreateChat {
            profile: profile.clone(),
        },
        NOW,
    ));
    ok(
        &mut client,
        &create,
        Reply::SessionCreate(Box::new(snapshot)),
    );
    let input = Input::CopyChat {
        profile,
        session_id,
        action,
    };
    let effect = one(client.step(input.clone(), NOW));
    assert!(client.step(input, NOW).is_empty());
    (client, recording, effect)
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
            ChatCopy::Branch => Reply::SessionMutate(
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
