use hermes_core::InspectTarget;
use hermes_proto::{SessionTranscriptReply, SubagentList};

use super::*;

const RECORDING: &str = include_str!("../../../../fixtures/inspector.jsonl");

fn inspected(recording: &Recording) -> (Client, InspectTarget, String) {
    let mut client = open_chat(recording);
    let owner = InspectTarget {
        profile: "default".into(),
        session_id: client.selected_chat().map(str::to_owned),
    };
    let refresh = Input::InspectSession(owner.clone());
    let old = client.step(refresh.clone(), NOW);
    let current = client.step(refresh, NOW);
    let mut id = String::new();
    for effect in &current {
        let method = effect.call.method();
        assert_eq!(effect.call.params(), recording.sent(method)["params"]);
        let result = recording.result(method);
        let reply = match method {
            "session.stats" => {
                closed(&mut client, effect);
                continue;
            }
            "session.info" => Reply::SessionInfo(serde_json::from_value(result).unwrap()),
            "session.context_breakdown" => {
                Reply::ContextBreakdown(serde_json::from_value(result).unwrap())
            }
            "profiles.describe" => Reply::ProfilesDescribe(serde_json::from_value(result).unwrap()),
            "subagent.list" => {
                let list: SubagentList = serde_json::from_value(result).unwrap();
                id.clone_from(&list.subagents[0].subagent_id);
                Reply::SubagentList(list)
            }
            _ => panic!("unexpected read {method}"),
        };
        ok(&mut client, effect, reply);
    }
    for effect in &old {
        closed(&mut client, effect);
    }
    (client, owner, id)
}

#[test]
fn session_refresh_preserves_current_data_when_stats_and_old_reads_fail() {
    let recording = Recording::new(RECORDING);
    let (client, _, _) = inspected(&recording);
    let state = client.inspection().unwrap();
    assert!(state.context.contains("Tool definitions"));
    assert!(state.profile.contains("fake-model"));
    assert!(state.usage().contains("230 tokens"));
}

#[test]
fn inspection_uses_the_parent_and_rejects_stale_or_unrelated_results() {
    let recording = Recording::new(RECORDING);
    let (mut client, owner, id) = inspected(&recording);
    assert!(
        client
            .step(Input::InspectChild(owner.clone(), "foreign".into()), NOW)
            .is_empty()
    );
    let request = Input::InspectChild(owner, id.clone());
    let first = client.step(request.clone(), NOW);
    let second = client.step(request.clone(), NOW);
    for effect in &second {
        assert_eq!(
            effect.call.params(),
            recording.sent(effect.call.method())["params"]
        );
    }
    let page: SessionTranscriptReply =
        serde_json::from_value(recording.result("session.transcript")).unwrap();
    ok(
        &mut client,
        &first[1],
        Reply::SessionTranscript(page.clone()),
    );
    assert!(
        !client
            .inspection()
            .unwrap()
            .child_detail(&id)
            .unwrap()
            .contains("assistant:")
    );
    let mut other = page.clone();
    other.session_id = "other".into();
    ok(&mut client, &second[1], Reply::SessionTranscript(other));
    assert_eq!(
        client.inspection().unwrap().child_detail(&id).unwrap(),
        "Stored transcript unavailable."
    );
    let current = client.step(request, NOW);
    ok(&mut client, &current[1], Reply::SessionTranscript(page));
    ok(
        &mut client,
        &current[0],
        Reply::SubagentTail(serde_json::from_value(recording.result("subagent.tail")).unwrap()),
    );
    let detail = client.inspection().unwrap().child_detail(&id).unwrap();
    assert!(detail.contains("kickoff: Check build status"));
    assert!(detail.contains("assistant: Parent received the subagent summary."));
    assert!(client.step(Input::Conn(ConnState::Backoff), NOW).is_empty());
    assert!(client.inspection().is_none());
}
