use hermes_proto::{
    ConfigModelAliases, MediaBytes, RoutineRunsReply, SessionSearchReply, SkillContent,
    SkillProvenance, SkillsList, decode_http_json,
};

const SKILLS: &[u8] = include_bytes!("../../../fixtures/http/skills.json");
const SKILL_CONTENT: &[u8] = include_bytes!("../../../fixtures/http/skill_content.json");
const SESSIONS_SEARCH: &[u8] = include_bytes!("../../../fixtures/http/sessions_search.json");
const CRON_RUNS: &[u8] = include_bytes!("../../../fixtures/http/cron_runs.json");
const MEDIA: &[u8] = include_bytes!("../../../fixtures/http/media.json");
const CONFIG: &[u8] = include_bytes!("../../../fixtures/http/config.json");

#[test]
fn skills_fixture_decodes_with_agent_and_bundled_provenance() {
    let list: SkillsList = decode_http_json(SKILLS).expect("skills fixture decodes");
    assert!(!list.skills.is_empty());
    let agent = list
        .skills
        .iter()
        .find(|s| s.name == "fixture-skill")
        .expect("agent skill present");
    assert_eq!(agent.provenance, SkillProvenance::Agent);
    assert_eq!(agent.description, "Agent-made fixture skill.");
    assert!(agent.enabled);
    assert!(
        list.skills
            .iter()
            .any(|s| s.provenance == SkillProvenance::Bundled)
    );
}

#[test]
fn skill_content_fixture_decodes() {
    let skill: SkillContent =
        decode_http_json(SKILL_CONTENT).expect("skill content fixture decodes");
    assert_eq!(skill.name, "fixture-skill");
    assert!(skill.content.contains("# Fixture Skill"));
    assert!(skill.path.ends_with("fixture-skill/SKILL.md"));
}

#[test]
fn session_search_fixture_decodes() {
    let reply: SessionSearchReply =
        decode_http_json(SESSIONS_SEARCH).expect("session search fixture decodes");
    assert_eq!(reply.results.len(), 1);
    let hit = &reply.results[0];
    assert!(hit.session_id.starts_with("local-"));
    assert!(hit.snippet.contains("fixture"));
    assert_eq!(hit.profile.as_deref(), Some("default"));
    assert_eq!(hit.message_count, 2);
}

#[test]
fn routine_trigger_and_cancel_identify_the_same_sibling_job() {
    let trigger: hermes_proto::RoutineTrigger =
        decode_http_json(include_bytes!("../../../fixtures/http/cron_trigger.json")).unwrap();
    let cancel: hermes_proto::RoutineCancellation =
        decode_http_json(include_bytes!("../../../fixtures/http/cron_cancel.json")).unwrap();
    assert_eq!(trigger.profile, "helper");
    assert_eq!(trigger.profile, cancel.profile);
    assert_eq!(trigger.id, cancel.job_id);
    assert!(!trigger.fire_claim.unwrap().by.is_empty());
    assert!(!cancel.cancelled);
}

#[test]
fn routine_runs_fixture_decodes() {
    let reply: RoutineRunsReply = decode_http_json(CRON_RUNS).expect("cron runs fixture decodes");
    assert_eq!(reply.limit, 10);
    assert_eq!(reply.runs.len(), 1);
    let run = &reply.runs[0];
    assert_eq!(run.source, "cron");
    assert_eq!(run.end_reason.as_deref(), Some("cron_complete"));
    assert!(!run.is_active);
    assert!(run.ended_at.is_some());
}

#[test]
fn media_fixture_decodes_png_bytes() {
    let media: MediaBytes = decode_http_json(MEDIA).expect("media fixture decodes");
    assert_eq!(media.mime, "image/png");
    assert!(
        media
            .bytes
            .starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A])
    );
}

#[test]
fn config_model_aliases_fixture_decodes() {
    let config: ConfigModelAliases =
        decode_http_json(CONFIG).expect("config fixture decodes model aliases");
    let map = config.into_map();
    assert_eq!(
        map.get("a1"),
        Some(&("custom:agents-alpha".to_owned(), "alpha-1".to_owned()))
    );
}
