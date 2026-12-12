use super::*;

const INBOX: &str = include_str!("../../../../fixtures/inbox.jsonl");

#[test]
fn opening_a_result_resumes_the_run_and_ignores_a_stale_unread_page() {
    let rec = Recording::new(INBOX);
    let mut client = Client::new(SEED);
    list_bots(&mut client, &Recording::new(ROUTINES));
    let page = || Reply::InboxList(typed(&rec.calls("inbox.list")[0].1));
    let list = detail(&mut client, "inbox.list");
    assert_eq!(list.call.params(), rec.sent("inbox.list")["params"]);
    ok(&mut client, &list, page());
    let item = &client.inbox().unwrap().items[0];
    assert!(item.unread);
    let session_id = item.session_id.clone();
    let stale = detail(&mut client, "inbox.list");
    let open = client.step(
        Input::SelectChat {
            profile: "default".into(),
            session_id: session_id.clone(),
        },
        NOW,
    );
    let resume = open
        .iter()
        .find(|e| matches!(e.call, Call::SessionResume(_)))
        .unwrap();
    for field in ["profile", "session_id"] {
        assert_eq!(
            resume.call.params()[field],
            rec.sent("session.resume")["params"][field]
        );
    }
    ok(
        &mut client,
        resume,
        Reply::SessionResume(typed(&rec.calls("session.resume")[0].1)),
    );
    assert_eq!(client.selected_chat(), Some(session_id.as_str()));
    assert!(client.rows().iter().any(
        |row| matches!(&row.body, RowBody::Assistant { text, .. } if text == "The digest is ready.")
    ));

    let reads = rec.calls("inbox.read");
    let read = open
        .iter()
        .find(|e| matches!(e.call, Call::InboxRead { .. }))
        .unwrap();
    assert_eq!(read.call.params(), *reads[0].0);
    ok(&mut client, read, Reply::InboxRead(typed(&reads[0].1)));
    ok(&mut client, &stale, page());
    assert!(!client.inbox().unwrap().items[0].unread);
    let unread = one(client.step(
        Input::MarkChatUnread {
            profile: "default".into(),
            session_id,
            unread: true,
        },
        NOW,
    ));
    assert_eq!(unread.call.params(), *reads[1].0);
    ok(&mut client, &unread, Reply::InboxRead(typed(&reads[1].1)));
    assert!(client.inbox().unwrap().items[0].unread);
}

#[test]
fn inbox_replies_belong_to_the_profile_that_requested_them() {
    let rec = Recording::new(INBOX);
    let admin = Recording::new(ADMIN);
    let mut client = Client::new(SEED);
    let profiles = one(client.step(Input::Conn(ConnState::Ready), NOW));
    ok(
        &mut client,
        &profiles,
        Reply::ProfilesList(typed(&admin.calls("profiles.list")[1].1)),
    );
    let list = detail(&mut client, "inbox.list");
    client.step(Input::Select("helper".into()), NOW);
    ok(
        &mut client,
        &list,
        Reply::InboxList(typed(&rec.calls("inbox.list")[0].1)),
    );
    assert!(client.inbox().is_none());
    let sibling = detail(&mut client, "inbox.list");
    assert_eq!(sibling.call.params()["profile"], "helper");
    closed(&mut client, &sibling);
    assert!(client.inbox().unwrap().error.is_some());
    client.step(Input::Select("default".into()), NOW);
    assert_eq!(client.inbox().unwrap().items.len(), 1);
}
