use super::*;

fn react(row: &Row) -> Input {
    Input::React {
        target: ReactionTarget::Row(row.id),
        emoji: Some("🔥".into()),
    }
}

fn repeated_answers(rec: &Recording) -> (Client, String) {
    let (mut client, sid) = open_side_chat(rec);
    let mut events = rec.events();
    for event in &mut events {
        if let Event::MessageComplete(done) = &mut event.event {
            done.text = "Same answer".into();
        }
    }
    feed(&mut client, &events);
    (client, sid)
}

#[test]
fn identical_replies_keep_their_reactions_across_chat_switch_and_rejection() {
    let rec = Recording::new(SUBAGENT_TODO_REACT);
    let (mut client, sid) = repeated_answers(&rec);
    let rows = client.rows();
    let answers: Vec<_> = rows
        .iter()
        .filter(|row| matches!(&row.body, RowBody::Assistant { text, .. } if text == "Same answer"))
        .collect();
    let [first, second] = answers[..] else {
        panic!("expected two identical replies");
    };
    let pending = one(client.step(react(first), NOW));
    assert_eq!(pending.call.params()["row_id"], 6);
    assert_eq!(client.rows(), rows);
    let mut snapshot = rec.snapshot(0);
    snapshot.session_id = "other".into();
    snapshot.display_messages = Some(
        serde_json::from_value(json!([{"role":"assistant","row_id":6,"text":"Same answer"}]))
            .unwrap(),
    );
    let create = one(client.step(
        Input::CreateChat {
            profile: "default".into(),
        },
        NOW,
    ));
    ok(&mut client, &create, Reply::SessionCreate(snapshot));
    assert_eq!(client.selected_chat(), Some("other"));
    let other = client.rows();
    assert_eq!(other.len(), 1);
    let reply = typed(&rec.calls("message.react")[0].1);
    ok(&mut client, &pending, Reply::MessageReact(reply));
    assert_eq!(client.rows(), other);
    client.step(
        Input::SelectChat {
            profile: "default".into(),
            session_id: sid,
        },
        NOW,
    );
    let confirmed = client.rows();
    let target = confirmed.iter().find(|row| row.id == first.id).unwrap();
    assert_eq!(target.reactions[0].emoji, "🔥");
    assert!(confirmed.contains(second));
    let rejected = one(client.step(react(second), NOW));
    assert_eq!(rejected.call.params()["row_id"], 10);
    assert_eq!(client.rows(), confirmed);
    closed(&mut client, &rejected);
    assert_eq!(client.rows(), confirmed);
}

#[test]
fn remote_reactions_wait_for_the_matching_persisted_row() {
    let rec = Recording::new(SUBAGENT_TODO_REACT);
    let (mut client, _) = open_side_chat(&rec);
    let events = rec.events();
    let index = events
        .iter()
        .position(|ev| matches!(ev.event, Event::MessageReaction(_)))
        .unwrap();
    feed(&mut client, &events[..=index]);
    let rows = client.rows();
    let user = rows
        .iter()
        .find(|row| matches!(row.body, RowBody::User { .. }))
        .unwrap();
    assert!(user.reactions.is_empty());
    assert!(client.step(react(user), NOW).is_empty());
    feed(&mut client, &events[index + 1..]);
    let confirmed = client.rows();
    let target = confirmed.iter().find(|row| row.id == user.id).unwrap();
    assert_eq!(target.reactions[0].emoji, "👍");
    let mut remote = events[index].clone();
    remote.seq = None;
    let Event::MessageReaction(event) = &mut remote.event else {
        unreachable!()
    };
    event.row_id = 999;
    feed(&mut client, std::slice::from_ref(&remote));
    assert_eq!(client.rows(), confirmed);
    let Event::MessageReaction(event) = &mut remote.event else {
        unreachable!()
    };
    event.row_id = 1;
    event.reactions.clear();
    feed(&mut client, &[remote]);
    assert!(client.rows().iter().all(|row| row.reactions.is_empty()));
}
