use hermes_core::ComposerAction;

use super::*;

const COMPOSER: &str = include_str!("../../../../fixtures/composer.jsonl");
const SLASH: &str = include_str!("../../../../fixtures/slash.jsonl");

#[test]
fn first_command_creates_a_chat_and_shows_output_or_refusal_without_a_turn() {
    let recording = Recording::new(SLASH);
    let calls = recording.calls("slash.exec");
    let mut client = Client::new(SEED);
    assert!(list_bots(&mut client, &recording).is_empty());
    let create = one(client.step(interrupting_draft(&client, "/version"), NOW));
    assert_eq!(create.call.method(), "session.create");
    let exec = one(ok(
        &mut client,
        &create,
        Reply::SessionCreate(recording.snapshot(0)),
    ));
    assert_eq!(exec.call.method(), "slash.exec");
    let mut expected = calls[0].0.clone();
    expected["ask_owner"] = exec.call.params()["ask_owner"].clone();
    assert!(!expected["ask_owner"].as_str().unwrap().is_empty());
    assert_eq!(exec.call.params(), expected);
    assert_eq!(client.take_submission_result(), None);
    assert!(ok(&mut client, &exec, Reply::SlashExec(typed(&calls[0].1))).is_empty());
    assert_eq!(client.take_submission_result(), Some(true));
    assert_eq!(
        client.queue_items()[0].status,
        recording.result("slash.exec")["output"]
    );

    let refused = one(client.step(interrupting_draft(&client, "/palette"), NOW));
    assert_ne!(refused.call.params()["ask_owner"], expected["ask_owner"]);
    let error = calls[3].1.clone().unwrap_err();
    let detail = error.data.as_ref().unwrap()["detail"].clone();
    assert!(
        client
            .step(
                Input::Reply {
                    tag: refused.tag,
                    reply: Err(error)
                },
                NOW
            )
            .is_empty()
    );
    assert_eq!(client.take_submission_result(), Some(false));
    assert_eq!(client.queue_items()[0].status, detail);
}

#[test]
fn directives_submit_the_expanded_message_once_with_the_original_image() {
    let recording = Recording::new(SLASH);
    let attachments = Recording::new(ATTACHMENTS);
    for (params, result) in &recording.calls("slash.exec")[1..3] {
        let (mut client, _) = open_side_chat(&attachments);
        let image = &attachments.calls("image.attach_bytes")[0];
        begin_upload(&mut client, "dot.png");
        let prepare = read_upload(
            &mut client,
            "dot.png",
            "image/png",
            image.0["content_base64"].as_str().unwrap(),
        );
        let described = Reply::RuntimeDescribe(typed(&attachments.calls("runtime.describe")[0].1));
        let upload = one(ok(&mut client, &prepare, described));
        ok(
            &mut client,
            &upload,
            Reply::ImageAttachBytes(typed(&image.1)),
        );
        let text = params["command"].as_str().unwrap();
        let exec = one(client.step(interrupting_draft(&client, text), NOW));
        assert_eq!(exec.call.params()["command"], text);
        assert_eq!(client.draft_attachments().len(), 1);
        let reply = Reply::SlashExec(typed(result));
        let submit = one(ok(&mut client, &exec, reply.clone()));
        assert_eq!(submit.call.method(), "prompt.submit");
        let wire = submit.call.params();
        assert_eq!(wire["text"], result.as_ref().unwrap()["message"]);
        assert_eq!(wire["submission_id"], FIRST_SUBMISSION);
        assert_eq!(
            wire["attachments"],
            attachments.sent("prompt.submit")["params"]["attachments"]
        );
        let rows = client.queue_items();
        assert!(
            client
                .rows()
                .iter()
                .any(|row| matches!(&row.body, RowBody::User { text: shown, .. } if shown == text))
        );
        if let Some(notice) = result.as_ref().unwrap()["notice"].as_str() {
            assert_eq!(rows[0].status, notice);
        }
        assert!(client.draft_attachments().is_empty());
        assert_eq!(client.take_submission_result(), Some(true));
        assert!(ok(&mut client, &exec, reply).is_empty());
    }
}

#[test]
fn a_command_during_a_turn_neither_interrupts_nor_runs_again_after_disconnect() {
    let recording = Recording::new(COMPOSER);
    let mut client = open_chat(&recording);
    feed(&mut client, &recording.events());
    let text = "/plan  a trip\n  for two";
    let exec = one(client.step(interrupting_draft(&client, text), NOW));
    assert_eq!(exec.call.method(), "slash.exec");
    assert_eq!(exec.call.params()["command"], text);
    assert!(client.step(Input::Conn(ConnState::Backoff), NOW).is_empty());
    assert_eq!(client.take_submission_result(), Some(false));
    let reply = Reply::SlashExec(typed(&Recording::new(SLASH).calls("slash.exec")[1].1));
    assert!(ok(&mut client, &exec, reply).is_empty());
    let resume = one(list_bots(&mut client, &recording));
    assert_eq!(resume.call.method(), "session.resume");
    let effects = ok(
        &mut client,
        &resume,
        Reply::SessionResume(recording.snapshot(0)),
    );
    assert!(
        effects
            .iter()
            .all(|e| !matches!(e.call, Call::SlashExec(_) | Call::PromptSubmit(_)))
    );
}

#[test]
fn only_a_prompt_directive_interrupts_the_original_running_turn() {
    let recording = Recording::new(COMPOSER);
    let mut client = open_chat(&recording);
    feed(&mut client, &recording.events());
    let slash = Recording::new(SLASH);
    for (params, result) in &slash.calls("slash.exec")[..2] {
        let text = params["command"].as_str().unwrap();
        let exec = one(client.step(interrupting_draft(&client, text), NOW));
        assert_eq!(exec.call.method(), "slash.exec");
        let effects = ok(&mut client, &exec, Reply::SlashExec(typed(result)));
        if text == "/version" {
            assert!(effects.is_empty());
        } else {
            assert_eq!(
                effects.iter().map(|e| e.call.method()).collect::<Vec<_>>(),
                ["session.interrupt"]
            );
        }
    }
}

#[test]
fn switching_chats_before_a_directive_cannot_send_to_the_new_chat() {
    let (mut client, _) = open_side_chat(&Recording::new(CHATS));
    let exec = one(client.step(interrupting_draft(&client, "/plan a trip"), NOW));
    client.step(Input::Select("default".into()), NOW);
    let reply = Reply::SlashExec(typed(&Recording::new(SLASH).calls("slash.exec")[1].1));
    assert!(ok(&mut client, &exec, reply).is_empty());
    assert_eq!(client.take_submission_result(), Some(false));
}

#[test]
fn steering_needs_the_same_live_generation_and_a_positive_reply() {
    let recording = Recording::new(COMPOSER);
    let mut client = open_chat(&recording);
    assert!(client.steer_target().is_none());
    feed(&mut client, &recording.events());
    let target = client.steer_target().unwrap();
    let steer = |target| {
        Input::Composer(ComposerAction::Steer(
            target,
            "Include a short example".into(),
        ))
    };
    let mut stale = target.clone();
    stale.generation += 1;
    assert!(client.step(steer(stale), NOW).is_empty());
    assert_eq!(client.take_submission_result(), Some(false));
    let effect = one(client.step(steer(target.clone()), NOW));
    assert_eq!(effect.call.method(), "session.steer");
    assert_eq!(
        effect.call.params(),
        recording.sent("session.steer")["params"]
    );
    assert!(client.steer_target().is_none());
    assert_eq!(client.take_submission_result(), None);
    closed(&mut client, &effect);
    assert_eq!(client.take_submission_result(), Some(false));
    let retry = one(client.step(steer(target), NOW));
    let reply = Reply::SessionSteer(typed(&recording.calls("session.steer")[0].1));
    assert!(ok(&mut client, &retry, reply).is_empty());
    assert_eq!(client.take_submission_result(), Some(true));
    assert!(client.active_session().unwrap().is_running());
}

#[test]
fn global_skill_change_replaces_pending_catalog_and_repeats_active_completion() {
    let event = all_events(&Recording::new(GLOBAL_CHANGES))
        .into_iter()
        .find(|e| matches!(e.event, Event::SkillsChanged))
        .unwrap();
    let change = || Input::Event(Box::new(event.clone()));
    let recording = Recording::new(COMPOSER);
    let mut client = open_chat(&recording);
    let stale = one(client.step(Input::ListCommands, NOW));
    let fresh = one(client.step(change(), NOW));
    assert_eq!(fresh.call, stale.call);
    let catalog = Recording::new(DETAILS_RPC).calls("commands.catalog")[0]
        .1
        .clone();
    ok(&mut client, &stale, Reply::CommandsCatalog(typed(&catalog)));
    assert!(client.commands().is_empty());
    ok(&mut client, &fresh, Reply::CommandsCatalog(typed(&catalog)));
    assert!(!client.commands().is_empty());

    let complete = Input::Composer(ComposerAction::Complete {
        profile: "default".into(),
        session_id: client.selected_chat().map(str::to_owned),
        text: "/verbose d".into(),
    });
    let pending = one(client.step(complete, NOW));
    let retry = one(client.step(change(), NOW));
    assert_eq!(retry.call, pending.call);
    let calls = recording.calls("complete.slash");
    ok(
        &mut client,
        &pending,
        Reply::CompleteSlash(typed(&calls[1].1)),
    );
    assert!(client.commands().is_empty());
    ok(
        &mut client,
        &retry,
        Reply::CompleteSlash(typed(&calls[1].1)),
    );
    assert_eq!(client.commands()[0].name, "/verbose details");
}

#[test]
fn completions_keep_the_argument_prefix_and_ignore_late_replies() {
    let recording = Recording::new(COMPOSER);
    let mut client = open_chat(&recording);
    let session_id = client.selected_chat().map(str::to_owned);
    let complete = |text: &str| {
        Input::Composer(ComposerAction::Complete {
            profile: "default".into(),
            session_id: session_id.clone(),
            text: text.into(),
        })
    };
    let calls = recording.calls("complete.slash");
    let first = one(client.step(complete("/verbos"), NOW));
    let next = one(client.step(complete("/verbose d"), NOW));
    assert_eq!(next.call.method(), "complete.slash");
    assert_eq!(next.call.params(), *calls[1].0);
    ok(&mut client, &next, Reply::CompleteSlash(typed(&calls[1].1)));
    ok(
        &mut client,
        &first,
        Reply::CompleteSlash(typed(&calls[0].1)),
    );
    assert_eq!(client.commands()[0].name, "/verbose details");
    assert_eq!(client.commands()[1].name, "/verbose density");
    let resolve = client
        .step(complete("/help "), NOW)
        .into_iter()
        .find(|effect| effect.call.method() == "command.resolve")
        .unwrap();
    assert_eq!(
        resolve.call.params(),
        recording.sent("command.resolve")["params"]
    );
    let reply = Reply::CommandResolve(typed(&recording.calls("command.resolve")[0].1));
    ok(&mut client, &resolve, reply);
    assert!(client.completion().1.unwrap().starts_with("/help · Info"));
    client.step(complete("/verbose"), NOW);
    assert_eq!(client.completion().1, None);
}
