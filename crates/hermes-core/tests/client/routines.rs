use hermes_core::{
    RoutineDetail, RoutineEdit, RoutineEditRequest, RoutineExecution as Run, RoutineOperation,
};
use hermes_proto::{CronStatusReply, CronSubmitReply};

use super::*;

const TRACKING: &str = include_str!("../../../../fixtures/routine_tracking.jsonl");

fn loaded() -> (Client, Recording, String) {
    let rec = Recording::new(ROUTINES);
    let mut client = Client::new(SEED);
    list_bots(&mut client, &rec);
    let inspect = detail(&mut client, "cron.manage");
    ok(
        &mut client,
        &inspect,
        Reply::CronList(typed(&rec.calls("cron.manage")[0].1)),
    );
    let id = client.routines().unwrap()[0].id.clone();
    (client, rec, id)
}

fn start(id: &str) -> Input {
    Input::RunRoutine {
        profile: "default".into(),
        job_id: id.into(),
    }
}

fn cancel(id: &str) -> Input {
    Input::CancelRoutine {
        profile: "default".into(),
        job_id: id.into(),
    }
}

fn state(client: &Client) -> &Run {
    &client.routines().unwrap()[0].execution
}

#[test]
fn routine_edits_reject_stale_owners_and_duplicate_saves_then_refresh_once() {
    let (mut client, _, _) = loaded();
    let frames: Json =
        serde_json::from_str(include_str!("../../../../fixtures/http/cron_editor.json")).unwrap();
    let detail: RoutineDetail = serde_json::from_value(frames[0]["result"].clone()).unwrap();
    let mut request = RoutineEditRequest {
        ticket: 1,
        profile: "helper".into(),
        edit: RoutineEdit::Save {
            original: None,
            draft: serde_json::from_value(frames[0]["body"].clone()).unwrap(),
        },
    };
    client.step(Input::EditRoutine(request.clone()), NOW);
    assert!(client.take_routine_edits().is_empty());
    assert!(client.take_routine_edit_result().unwrap().result.is_err());
    request.profile = "default".into();
    request.ticket = 2;
    client.step(Input::EditRoutine(request.clone()), NOW);
    assert_eq!(client.take_routine_edits(), [request.clone()]);
    request.ticket = 3;
    client.step(Input::EditRoutine(request.clone()), NOW);
    assert!(client.take_routine_edits().is_empty());
    assert_eq!(client.take_routine_edit_result().unwrap().ticket, 3);
    client.step(
        Input::RoutineEdited {
            ticket: 2,
            result: Err("Invalid schedule"),
        },
        NOW,
    );
    assert_eq!(
        client.take_routine_edit_result().unwrap().result,
        Err("Invalid schedule")
    );
    request.ticket = 4;
    client.step(Input::EditRoutine(request), NOW);
    assert_eq!(client.take_routine_edits().len(), 1);
    let reply = Input::RoutineEdited {
        ticket: 4,
        result: Ok(detail),
    };
    let refresh = one(client.step(reply.clone(), NOW));
    assert_eq!(refresh.call.params()["profile"], "default");
    assert_eq!(refresh.call.params()["action"], "list");
    assert!(client.step(reply, NOW).is_empty());
}

#[test]
fn routine_recorded_terminal_beats_late_cancel_and_old_refresh() {
    let (mut client, rec, id) = loaded();
    let track = Recording::new(TRACKING);
    let owner = one(client.step(start(&id), NOW));
    let submit = one(ok(
        &mut client,
        &owner,
        Reply::RuntimeDescribe(typed(&rec.calls("runtime.describe")[0].1)),
    ));
    let receipt: CronSubmitReply = typed(&track.calls("cron.submit")[1].1);
    ok(&mut client, &submit, Reply::CronSubmit(receipt));
    let old = detail(&mut client, "cron.manage");
    let stop = one(client.step(cancel(&id), NOW));
    assert_eq!(stop.call.params(), track.sent("cron.cancel")["params"]);
    assert!(client.step(cancel(&id), NOW).is_empty());
    let status = one(client.step(Input::PollRoutines, NOW));
    assert_eq!(status.call.params(), stop.call.params());
    assert!(client.step(Input::PollRoutines, NOW).is_empty());
    let result: CronStatusReply = typed(&track.calls("cron.status").last().unwrap().1);
    let refresh = one(ok(&mut client, &status, Reply::CronStatus(result)));
    ok(
        &mut client,
        &refresh,
        Reply::CronList(typed(&rec.calls("cron.manage")[0].1)),
    );
    ok(
        &mut client,
        &old,
        Reply::CronList(typed(&rec.calls("cron.manage")[5].1)),
    );
    closed(&mut client, &stop);
    assert!(matches!(state(&client), Run::Failed(error) if error.contains("stopped")));
    assert!(!client.routines_to_poll());
}

#[test]
fn routine_scheduler_claim_is_scoped_and_replacement_is_never_cancelled() {
    let (mut client, rec, id) = loaded();
    let owner = one(client.step(start(&id), NOW));
    let mut runtime: hermes_proto::RuntimeDescribeReply =
        typed(&rec.calls("runtime.describe")[0].1);
    runtime.profile_id.push_str("/profiles/other");
    assert!(ok(&mut client, &owner, Reply::RuntimeDescribe(runtime)).is_empty());
    let request = client.take_routine_http().pop().unwrap();
    assert_eq!(request.operation, RoutineOperation::Trigger);
    assert_eq!(request.profile, "default");
    assert_eq!(request.job, id);
    let mut job: hermes_proto::RoutineTrigger = hermes_proto::decode_http_json(include_bytes!(
        "../../../../fixtures/http/cron_trigger.json"
    ))
    .unwrap();
    job.id.clone_from(&id);
    job.profile.clone_from(&request.profile);
    client.step(
        Input::RoutineResponse {
            request,
            result: Some(job.clone()),
        },
        NOW,
    );
    client.step(cancel(&id), NOW);
    let cancel = client.take_routine_http().pop().unwrap();
    assert_eq!(
        cancel.operation,
        RoutineOperation::Cancel(job.fire_claim.as_ref().unwrap().by.clone())
    );
    client.step(Input::PollRoutines, NOW);
    let check = client.take_routine_http().pop().unwrap();
    job.fire_claim.as_mut().unwrap().by.push('2');
    one(client.step(
        Input::RoutineResponse {
            request: check,
            result: Some(job),
        },
        NOW,
    ));
    client.step(
        Input::RoutineStopped {
            request: cancel,
            stopped: false,
        },
        NOW,
    );
    assert!(matches!(state(&client), Run::Finished(_)));
    assert!(!client.routines_to_poll());
}

#[test]
fn routine_fuzz_interleaved_receipts_refresh_cancellation_and_reconnect() {
    let (mut client, rec, id) = loaded();
    let list = Reply::CronList(typed(&rec.calls("cron.manage")[0].1));
    let runtime = Reply::RuntimeDescribe(typed(&rec.calls("runtime.describe")[0].1));
    let mut seed = 13_u64;
    for round in 0..1024 {
        let owner = one(client.step(start(&id), NOW));
        let submit = one(ok(&mut client, &owner, runtime.clone()));
        let receipt = CronSubmitReply {
            session_id: format!("s{round}"),
            admission_id: format!("a{round}"),
        };
        ok(&mut client, &submit, Reply::CronSubmit(receipt.clone()));
        for _ in 0..32 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            match seed >> 61 {
                0 => assert!(client.step(start(&id), NOW).is_empty()),
                1 => {
                    let inspect = detail(&mut client, "cron.manage");
                    ok(&mut client, &inspect, list.clone());
                }
                2 => {
                    client.step(Input::Conn(ConnState::Backoff), NOW);
                    assert!(client.step(Input::PollRoutines, NOW).is_empty());
                    client.step(Input::Conn(ConnState::Ready), NOW);
                }
                3 => {
                    let stop = one(client.step(cancel(&id), NOW));
                    assert_eq!(stop.call, Call::CronCancel(receipt.clone()));
                    closed(&mut client, &stop);
                }
                4 => assert!(
                    client
                        .step(
                            Input::DeleteRoutine {
                                profile: "default".into(),
                                job_id: id.clone()
                            },
                            NOW
                        )
                        .is_empty()
                ),
                5 => assert!(
                    client
                        .step(
                            Input::RunRoutine {
                                profile: "other".into(),
                                job_id: id.clone()
                            },
                            NOW
                        )
                        .is_empty()
                ),
                choice => {
                    let check = one(client.step(Input::PollRoutines, NOW));
                    assert_eq!(check.call, Call::CronStatus(receipt.clone()));
                    if choice == 6 {
                        closed(&mut client, &check);
                    } else {
                        ok(
                            &mut client,
                            &check,
                            Reply::CronStatus(CronStatusReply {
                                status: "started".into(),
                                result: None,
                            }),
                        );
                    }
                }
            }
            assert!(matches!(state(&client), Run::Active { .. }));
        }
        let check = one(client.step(Input::PollRoutines, NOW));
        let result = CronStatusReply {
            status: "terminal".into(),
            result: Some((
                true,
                "internal report".into(),
                format!("done {round}"),
                None,
            )),
        };
        one(ok(&mut client, &check, Reply::CronStatus(result)));
        assert_eq!(state(&client), &Run::Finished(format!("done {round}")));
    }
}
