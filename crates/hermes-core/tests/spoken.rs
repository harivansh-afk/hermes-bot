use hermes_core::{RowBody, Session};
use hermes_proto::SessionSnapshot;
use serde_json::{Value, json};

const CRON: &str = "Cronjob Response: School 8am brief\n(job_id: 7f3a)\n-------------\n\n**Today**\n- CS 3240 at 2pm\n\nTo stop or manage this job, send me a new message (e.g. \"stop reminder School 8am brief\").";
const RELAY: &str = "Message from 🤖 hermes (@hermes): Sync the **calendar** first.";
const OLD_RELAY: &str = "Message from agent 'shopper': Order placed.";

fn user(text: &str, kind: Option<&str>, submission: Option<&str>) -> Value {
    json!({
        "role": "user",
        "text": text,
        "display_kind": kind,
        "display_metadata": submission.map(|id| json!({"submission_id": id})),
    })
}

fn bodies(rows: Vec<Value>) -> (Session, Vec<RowBody>) {
    let snapshot: SessionSnapshot = serde_json::from_value(json!({
        "session_id": "s",
        "stored_session_id": "s",
        "running": false,
        "authority_epoch": 1,
        "replay_epoch": "e",
        "last_sequence": 0,
        "revision": 1,
        "execution_generation": 0,
        "display_messages": rows,
        "info": {},
    }))
    .expect("the snapshot decodes");
    let session = Session::from_snapshot(&snapshot);
    let bodies = session.rows().iter().map(|row| row.body.clone()).collect();
    (session, bodies)
}

#[test]
fn injected_user_rows_never_read_as_the_users_words() {
    let (session, bodies) = bodies(vec![
        user("hello", None, Some("hb-1")),
        user(CRON, None, Some("cron-1")),
        user(RELAY, None, None),
        user(OLD_RELAY, None, None),
        user(
            "[IMPORTANT: Background process 4 completed]",
            None,
            Some("bg-1"),
        ),
        user("switched to another model", Some("model_switch"), None),
        user("/deepen", Some("skill_invocation"), None),
        user("Message from my landlord about rent", None, None),
    ]);
    assert_eq!(
        bodies,
        vec![
            RowBody::User {
                submission_id: "hb-1".to_owned(),
                text: "hello".to_owned(),
                attachments: Vec::new(),
            },
            RowBody::Routine {
                name: "School 8am brief".to_owned(),
                text: "**Today**\n- CS 3240 at 2pm".to_owned(),
            },
            RowBody::Relay {
                from: "hermes".to_owned(),
                text: "Sync the **calendar** first.".to_owned(),
            },
            RowBody::Relay {
                from: "shopper".to_owned(),
                text: "Order placed.".to_owned(),
            },
            RowBody::User {
                submission_id: String::new(),
                text: "/deepen".to_owned(),
                attachments: Vec::new(),
            },
            RowBody::User {
                submission_id: String::new(),
                text: "Message from my landlord about rent".to_owned(),
                attachments: Vec::new(),
            },
        ]
    );
    for seen in ["hb-1", "cron-1", "bg-1"] {
        assert!(session.has_submission(seen), "{seen} is still known");
    }
}

#[test]
fn a_routine_report_without_the_wrapper_lines_keeps_its_whole_text() {
    let (_, bodies) = bodies(vec![user("Cronjob Response: ping\nall good", None, None)]);
    assert_eq!(
        bodies,
        vec![RowBody::Routine {
            name: "ping".to_owned(),
            text: "all good".to_owned(),
        }]
    );
}
