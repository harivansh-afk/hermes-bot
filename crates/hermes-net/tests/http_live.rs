use std::env;
use std::io::{BufRead as _, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::Duration;

use futures_lite::future::block_on;
use hermes_net::{Endpoint, HttpClient, HttpError};
use hermes_proto::SkillProvenance;

struct HttpFixtureServer {
    child: Child,
    port: u16,
    token: String,
    profile: String,
    skill_name: String,
    search_query: String,
    job_id: String,
    media_path: String,
    oversized_media_path: String,
}

impl Drop for HttpFixtureServer {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        for _ in 0..20 {
            if self.child.try_wait().ok().flatten().is_some() {
                return;
            }
            thread::sleep(Duration::from_millis(100));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn spawn_http_hermes() -> Option<HttpFixtureServer> {
    let bin = env::var("HERMES_BIN").ok().filter(|s| !s.is_empty())?;
    let python = env::var("HERMES_PYTHON").ok().filter(|s| !s.is_empty())?;
    let src = env::var("HERMES_SRC").ok().filter(|s| !s.is_empty())?;
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/record_http.py");
    let mut child = Command::new(python)
        .arg(script)
        .arg("--serve")
        .env("HERMES_BIN", bin)
        .env("PYTHONPATH", src)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .expect("spawn http fixture launcher");
    let stdout = child.stdout.take().expect("launcher stdout");
    let mut line = String::new();
    BufReader::new(stdout)
        .read_line(&mut line)
        .expect("read launcher startup json");
    let parsed: serde_json::Value =
        serde_json::from_str(&line).expect("parse launcher startup json");
    Some(HttpFixtureServer {
        child,
        port: parsed["port"].as_u64().expect("port") as u16,
        token: parsed["token"].as_str().expect("token").to_owned(),
        profile: parsed["profile"].as_str().expect("profile").to_owned(),
        skill_name: parsed["skill_name"]
            .as_str()
            .expect("skill_name")
            .to_owned(),
        search_query: parsed["search_query"]
            .as_str()
            .expect("search_query")
            .to_owned(),
        job_id: parsed["job_id"].as_str().expect("job_id").to_owned(),
        media_path: parsed["media_path"]
            .as_str()
            .expect("media_path")
            .to_owned(),
        oversized_media_path: parsed["oversized_media_path"]
            .as_str()
            .expect("oversized_media_path")
            .to_owned(),
    })
}

#[test]
fn live_http_client_exercises_all_endpoints_and_errors() {
    let Some(server) = spawn_http_hermes() else {
        eprintln!("SKIPPED: live test requires HERMES_BIN, HERMES_PYTHON, and HERMES_SRC");
        return;
    };

    let base_url = format!("http://127.0.0.1:{}", server.port);
    let endpoint = Endpoint::new(&base_url, server.token.clone()).expect("build endpoint");
    let client = HttpClient::new(endpoint);
    assert!(!format!("{client:?}").contains(&server.token));

    let wrong_token = format!("{}-wrong-secret-xyz", server.token);
    let refused_client =
        HttpClient::new(Endpoint::new(&base_url, wrong_token.clone()).expect("bad endpoint"));

    block_on(async {
        let skills = client
            .skills(&server.profile)
            .await
            .expect("GET /api/skills");
        let agent = skills
            .skills
            .iter()
            .find(|s| s.name == server.skill_name)
            .expect("agent skill present");
        assert_eq!(agent.provenance, SkillProvenance::Agent);
        assert!(
            skills
                .skills
                .iter()
                .any(|s| s.provenance == SkillProvenance::Bundled)
        );

        let content = client
            .skill_content(&server.profile, &server.skill_name)
            .await
            .expect("GET /api/skills/content");
        assert_eq!(content.name, server.skill_name);
        assert!(content.content.contains("# Fixture Skill"));

        let search = client
            .session_search(&server.profile, &server.search_query, 10)
            .await
            .expect("GET /api/sessions/search");
        assert!(!search.results.is_empty());
        assert!(search.results[0].snippet.contains(&server.search_query));

        let runs = client
            .routine_runs(&server.profile, &server.job_id, 10)
            .await
            .expect("GET /api/cron/jobs/{id}/runs");
        assert!(!runs.runs.is_empty());
        assert_eq!(runs.runs[0].source, "cron");
        assert_eq!(runs.runs[0].end_reason.as_deref(), Some("cron_complete"));

        let media = client
            .media(&server.profile, &server.media_path)
            .await
            .expect("GET /api/media");
        assert_eq!(media.mime, "image/png");
        assert!(
            media
                .bytes
                .starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A])
        );

        let session = &search.results[0].session_id;
        let downloaded = client
            .download(&server.profile, session, &server.media_path)
            .await
            .expect("GET /api/fs/download");
        assert_eq!(downloaded, media.bytes);
        assert_eq!(
            client
                .download(&server.profile, "missing-session", &server.media_path)
                .await,
            Err(HttpError::NotFound)
        );

        let missing = client
            .skill_content(&server.profile, "no-such-skill-xyz")
            .await;
        assert_eq!(missing, Err(HttpError::NotFound));

        let refused = refused_client.skills(&server.profile).await;
        assert_eq!(refused, Err(HttpError::Refused));
        let err = refused.unwrap_err();
        assert!(!format!("{err}").contains(&wrong_token));
        assert!(!format!("{err:?}").contains(&wrong_token));

        let server_too_large = client
            .media(&server.profile, &server.oversized_media_path)
            .await;
        assert_eq!(server_too_large, Err(HttpError::TooLarge));

        let client_too_large = client
            .clone()
            .with_max_bytes(32)
            .media(&server.profile, &server.media_path)
            .await;
        assert_eq!(client_too_large, Err(HttpError::TooLarge));
    });
}
