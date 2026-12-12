use hermes_core::History;
use hermes_proto::SessionTranscriptReply;

use super::*;

const PAGES: &str = include_str!("../../../../fixtures/history.jsonl");

fn page(index: usize) -> SessionTranscriptReply {
    typed(&Recording::new(PAGES).calls("session.transcript")[index].1)
}

fn select(session_id: &str) -> Input {
    Input::SelectChat {
        profile: "default".into(),
        session_id: session_id.into(),
    }
}

fn older() -> Input {
    Input::LoadOlder {
        profile: "default".into(),
        session_id: page(0).session_id,
    }
}

fn open() -> (Client, Effect) {
    let recording = Recording::new(PAGES);
    let mut client = Client::new(SEED + 1);
    list_bots(&mut client, &Recording::new(TEXT));
    let attach = one(client.step(select(&page(0).session_id), NOW));
    assert_eq!(
        attach.call.params(),
        recording.sent("session.resume")["params"]
    );
    let snapshot = serde_json::from_value(recording.result("session.resume")).unwrap();
    let latest = one(ok(&mut client, &attach, Reply::SessionResume(snapshot)));
    assert_eq!(latest.call.method(), "session.transcript");
    assert_eq!(latest.call.params()["order"], "latest");
    assert!(latest.call.params().get("cursor").is_none());
    assert_eq!(client.history(), History::Loading);
    assert!(client.step(older(), NOW).is_empty());
    (client, latest)
}

#[test]
fn a_question_arriving_before_resume_is_neither_declined_nor_resurrected() {
    for cancelled in [false, true] {
        let mut client = Client::new(SEED);
        list_bots(&mut client, &Recording::new(TEXT));
        let sid = page(0).session_id;
        let attach = one(client.step(select(&sid), NOW));
        client.step(queued_approval(&sid, "early"), NOW);
        assert!(client.take_server_replies().is_empty());
        if cancelled {
            client.step(cancel_question(&sid, "early", "approval"), NOW);
        }
        let snapshot =
            serde_json::from_value(Recording::new(PAGES).result("session.resume")).unwrap();
        ok(&mut client, &attach, Reply::SessionResume(snapshot));
        assert_eq!(client.rows().iter().any(|row| matches!(&row.body, RowBody::Ask { prompt_id, settled: false, .. } if prompt_id == "early")), !cancelled);
    }
}

#[test]
fn pages_prepend_without_replacing_the_stream_or_pending_send() {
    let (mut client, latest) = open();
    let mut delta = Recording::new(TEXT)
        .events()
        .into_iter()
        .find(|event| matches!(event.event, Event::MessageDelta(_)))
        .unwrap();
    let session = client.active_session().unwrap();
    delta.session_id = Some(page(0).session_id);
    delta.replay_epoch = session.replay_epoch().map(str::to_owned);
    delta.seq = Some(session.last_seq() + 1);
    client.step(Input::Event(Box::new(delta)), NOW);
    one(client.step(Input::Send("waiting".into()), NOW));
    let live = client.rows();
    assert_eq!(live.len(), 2);
    ok(&mut client, &latest, Reply::SessionTranscript(page(0)));
    assert_eq!(client.history(), History::Older);
    let assistant = client.rows()[0].id;
    let previous = one(client.step(older(), NOW));
    assert_eq!(
        previous.call.params()["cursor"],
        page(0).next_cursor.unwrap()
    );
    ok(&mut client, &previous, Reply::SessionTranscript(page(1)));
    assert_eq!(client.history(), History::Complete);
    assert!(client.step(older(), NOW).is_empty());
    let rows = client.rows();
    assert_eq!(&rows[2..], live);
    assert_eq!(rows[1].id, assistant);
    let session = client.active_session().unwrap();
    assert_eq!(session.server_row_id(rows[0].id), Some(1));
    assert_eq!(session.server_row_id(assistant), Some(2));
}

#[test]
fn errors_retry_the_same_cursor_and_navigation_keeps_the_reply_with_its_owner() {
    let (mut client, latest) = open();
    ok(&mut client, &latest, Reply::SessionTranscript(page(0)));
    let previous = one(client.step(older(), NOW));
    closed(&mut client, &previous);
    assert_eq!(client.history(), History::Failed);
    let retry = one(client.step(older(), NOW));
    assert_eq!(retry.call, previous.call);
    client.step(select("elsewhere"), NOW);
    ok(&mut client, &retry, Reply::SessionTranscript(page(1)));
    assert!(client.rows().is_empty());
    client.step(select(&page(0).session_id), NOW);
    assert_eq!(client.rows().len(), 2);
    assert_eq!(client.history(), History::Complete);
}

#[test]
fn a_foreign_or_pre_disconnect_page_cannot_populate_the_reconnected_chat() {
    let (mut client, latest) = open();
    let mut foreign = page(0);
    foreign.session_id = "other".into();
    ok(&mut client, &latest, Reply::SessionTranscript(foreign));
    assert_eq!(client.history(), History::Failed);
    let retry = one(client.step(older(), NOW));
    client.step(Input::Conn(ConnState::Backoff), NOW);
    let resume = one(list_bots(&mut client, &Recording::new(TEXT)));
    let snapshot = serde_json::from_value(Recording::new(PAGES).result("session.resume")).unwrap();
    let fresh = one(ok(&mut client, &resume, Reply::SessionResume(snapshot)));
    ok(&mut client, &retry, Reply::SessionTranscript(page(0)));
    assert!(client.rows().is_empty());
    assert_eq!(client.history(), History::Loading);
    ok(&mut client, &fresh, Reply::SessionTranscript(page(0)));
    assert_eq!(client.rows().len(), 1);
}

#[test]
fn a_reset_replaces_only_stored_rows_and_a_stalled_cursor_does_not_loop() {
    let (mut client, latest) = open();
    ok(&mut client, &latest, Reply::SessionTranscript(page(0)));
    let older_page = one(client.step(older(), NOW));
    ok(&mut client, &older_page, Reply::SessionTranscript(page(0)));
    assert_eq!(client.history(), History::Failed);
    let retry = one(client.step(older(), NOW));
    client.step(Input::Send("pending".into()), NOW);
    let pending = client.rows().pop().unwrap();
    let mut replacement = page(1);
    replacement.reset = true;
    ok(&mut client, &retry, Reply::SessionTranscript(replacement));
    let rows = client.rows();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1], pending);
    assert_eq!(
        client.active_session().unwrap().server_row_id(rows[0].id),
        Some(1)
    );
}
