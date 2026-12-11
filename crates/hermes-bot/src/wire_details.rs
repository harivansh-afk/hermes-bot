use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use async_channel::{Receiver, Sender, bounded};
use gpui_kit::*;
use hermes_core::{Client, Input};
use hermes_net::{Endpoint, HttpClient};
use hermes_proto::{RoutineRun, SkillProvenance, SkillRow};
use hermes_ui::{BotWindow, RoutineRunItem, SkillItem, SkillSource};

const REQUEST_CAPACITY: usize = 64;
const EVENT_CAPACITY: usize = 64;
const ROUTINE_RUNS_LIMIT: u32 = 10;
const BASE64_TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub(crate) enum DetailsRequest {
    Skills(String),
    SkillContent { profile: String, name: String },
    RoutineRuns { profile: String, job_id: String },
}

pub(crate) enum DetailsEvent {
    ModelAliases(BTreeMap<String, (String, String)>),
    Skills {
        profile: String,
        items: Vec<SkillItem>,
    },
    SkillContent {
        name: String,
        content: String,
    },
    RoutineRuns {
        job_id: String,
        runs: Vec<RoutineRunItem>,
    },
}

pub(crate) struct DetailsBridge {
    pub requests: Sender<DetailsRequest>,
    pub events: Receiver<DetailsEvent>,
    pub active_profile: Rc<RefCell<Option<String>>>,
}

pub(crate) fn spawn_worker(endpoint_rx: Receiver<Endpoint>, cx: &App) -> DetailsBridge {
    let (requests, request_rx) = bounded(REQUEST_CAPACITY);
    let (event_tx, events) = bounded(EVENT_CAPACITY);
    let bg = cx.background_executor().clone();
    bg.clone()
        .spawn(async move {
            let Ok(endpoint) = endpoint_rx.recv().await else {
                return;
            };
            let http = HttpClient::new(endpoint);
            let alias_http = http.clone();
            let alias_tx = event_tx.clone();
            bg.spawn(async move {
                if let Ok(config) = alias_http.config_model_aliases().await {
                    let map = config.into_map();
                    if !map.is_empty() {
                        let _ = alias_tx.send(DetailsEvent::ModelAliases(map)).await;
                    }
                }
            })
            .detach();

            while let Ok(req) = request_rx.recv().await {
                let http = http.clone();
                let tx = event_tx.clone();
                bg.spawn(async move {
                    handle_request(http, req, tx).await;
                })
                .detach();
            }
        })
        .detach();
    DetailsBridge {
        requests,
        events,
        active_profile: Rc::new(RefCell::new(None)),
    }
}

async fn handle_request(http: HttpClient, req: DetailsRequest, tx: Sender<DetailsEvent>) {
    match req {
        DetailsRequest::Skills(profile) => {
            if let Ok(list) = http.skills(&profile).await {
                let items = list.skills.into_iter().map(convert_skill).collect();
                let _ = tx.send(DetailsEvent::Skills { profile, items }).await;
            }
        }
        DetailsRequest::SkillContent { profile, name } => {
            if let Ok(content) = http.skill_content(&profile, &name).await {
                let _ = tx
                    .send(DetailsEvent::SkillContent {
                        name: content.name,
                        content: content.content,
                    })
                    .await;
            }
        }
        DetailsRequest::RoutineRuns { profile, job_id } => {
            if let Ok(reply) = http
                .routine_runs(&profile, &job_id, ROUTINE_RUNS_LIMIT)
                .await
            {
                let runs = reply.runs.into_iter().map(convert_run).collect();
                let _ = tx.send(DetailsEvent::RoutineRuns { job_id, runs }).await;
            }
        }
    }
}

pub(crate) fn wire(
    view: &mut BotWindow,
    ask: &Sender<Input>,
    requests: &Sender<DetailsRequest>,
    active_profile: &Rc<RefCell<Option<String>>>,
    on_save_drafts: impl Fn(BTreeMap<String, String>) + 'static,
    cx: &mut Context<BotWindow>,
) {
    wire_composer(view, ask, on_save_drafts, cx);
    wire_details_panel(view, ask, requests, active_profile, cx);
}

fn wire_composer(
    view: &mut BotWindow,
    ask: &Sender<Input>,
    on_save_drafts: impl Fn(BTreeMap<String, String>) + 'static,
    cx: &mut Context<BotWindow>,
) {
    view.set_on_drafts_change(Rc::new(move |drafts, _, _| {
        on_save_drafts(drafts.clone());
    }));

    let send = ask.clone();
    view.set_on_send_with_attachments(
        Rc::new(move |text, _, _| {
            let _ = send.try_send(Input::SendWithAttachments {
                text,
                attachments: Vec::new(),
                clarify_batch: false,
            });
        }),
        cx,
    );

    let open_models = ask.clone();
    view.set_on_open_models(
        Rc::new(move |_, _| {
            let _ = open_models.try_send(Input::ListModels);
        }),
        cx,
    );

    let pick_model = ask.clone();
    view.set_on_pick_model(
        Rc::new(move |model, provider, _, _| {
            let _ = pick_model.try_send(Input::PickModel { model, provider });
        }),
        cx,
    );

    let open_cmds = ask.clone();
    view.set_on_open_commands(
        Rc::new(move |_, _| {
            let _ = open_cmds.try_send(Input::ListCommands);
        }),
        cx,
    );

    let detach = ask.clone();
    view.set_on_detach(
        Rc::new(move |path, _, _| {
            let _ = detach.try_send(Input::DetachAttachment {
                path: path.to_owned(),
            });
        }),
        cx,
    );

    let paste = ask.clone();
    view.set_on_paste_image(
        Rc::new(move |filename, bytes, _, _| {
            let _ = paste.try_send(Input::AttachImage {
                content_base64: encode_base64(&bytes),
                filename,
            });
        }),
        cx,
    );

    let drop_ask = ask.clone();
    view.set_on_drop_paths(
        Rc::new(move |paths, _, cx| stage_paths(paths, &drop_ask, cx)),
        cx,
    );

    let file_ask = ask.clone();
    view.set_on_pick_file(
        Rc::new(move |_, cx| prompt_and_stage("Attach file", &file_ask, cx)),
        cx,
    );

    let image_ask = ask.clone();
    view.set_on_pick_image(
        Rc::new(move |_, cx| prompt_and_stage("Attach image", &image_ask, cx)),
        cx,
    );
}

fn wire_details_panel(
    view: &mut BotWindow,
    ask: &Sender<Input>,
    requests: &Sender<DetailsRequest>,
    active_profile: &Rc<RefCell<Option<String>>>,
    cx: &mut Context<BotWindow>,
) {
    let inspect_ask = ask.clone();
    let inspect_reqs = requests.clone();
    let inspect_profile = active_profile.clone();
    view.set_on_inspect(Rc::new(move |_, _| {
        let _ = inspect_ask.try_send(Input::Inspect);
        let _ = inspect_ask.try_send(Input::ListMcpServers);
        if let Some(profile) = inspect_profile.borrow().clone() {
            let _ = inspect_reqs.try_send(DetailsRequest::Skills(profile));
        }
    }));

    let pause = ask.clone();
    view.set_on_pause_routine(Rc::new(move |job_id, _, _| {
        let _ = pause.try_send(Input::PauseRoutine {
            job_id: job_id.to_owned(),
        });
    }));

    let resume = ask.clone();
    view.set_on_resume_routine(Rc::new(move |job_id, _, _| {
        let _ = resume.try_send(Input::ResumeRoutine {
            job_id: job_id.to_owned(),
        });
    }));

    let delete = ask.clone();
    view.set_on_delete_routine(Rc::new(move |job_id, _, _| {
        let _ = delete.try_send(Input::DeleteRoutine {
            job_id: job_id.to_owned(),
        });
    }));

    let run = ask.clone();
    view.set_on_run_routine(Rc::new(move |job_id, _, _| {
        let _ = run.try_send(Input::RunRoutine {
            job_id: job_id.to_owned(),
        });
    }));

    let rename = ask.clone();
    view.set_on_rename_bot(Rc::new(move |profile, display_name, _, _| {
        let _ = rename.try_send(Input::RenameBot {
            profile: profile.to_owned(),
            display_name,
        });
    }));

    let runs_reqs = requests.clone();
    let runs_profile = active_profile.clone();
    view.set_on_load_routine_runs(Rc::new(move |job_id, _, _| {
        if let Some(profile) = runs_profile.borrow().clone() {
            let _ = runs_reqs.try_send(DetailsRequest::RoutineRuns {
                profile,
                job_id: job_id.to_owned(),
            });
        }
    }));

    let skill_reqs = requests.clone();
    let skill_profile = active_profile.clone();
    view.set_on_load_skill_content(Rc::new(move |name, _, _| {
        if let Some(profile) = skill_profile.borrow().clone() {
            let _ = skill_reqs.try_send(DetailsRequest::SkillContent {
                profile,
                name: name.to_owned(),
            });
        }
    }));

    view.set_on_open_file(
        Arc::new(move |target, _, cx| {
            if target.starts_with("http://") || target.starts_with("https://") {
                cx.open_url(target);
            } else {
                cx.open_with_system(Path::new(target));
            }
        }),
        cx,
    );
}

pub(crate) fn present(
    client: &Client,
    active_profile: &Rc<RefCell<Option<String>>>,
    view: &mut BotWindow,
    window: &mut Window,
    cx: &mut Context<BotWindow>,
) {
    *active_profile.borrow_mut() = client.selected().map(str::to_owned);
    view.set_selected_chat(client.selected_chat().map(str::to_owned), window, cx);
    view.set_models(client.models(), cx);
    view.set_selected_model(client.selected_model().map(str::to_owned), cx);
    view.set_pending_model(client.pending_model().map(str::to_owned), cx);
    view.set_attachments(&client.draft_attachments(), cx);
    view.set_commands(client.commands(), cx);
    view.set_mcp_servers(client.mcp_servers(), cx);
    let steps = client
        .current_turn()
        .map(|turn| client.steps(turn))
        .unwrap_or_default();
    view.set_steps(&steps, cx);
}

pub(crate) fn apply_event(
    event: DetailsEvent,
    client: &mut Client,
    view: &mut BotWindow,
    cx: &mut Context<BotWindow>,
) {
    match event {
        DetailsEvent::ModelAliases(map) => client.set_model_aliases(map),
        DetailsEvent::Skills { profile, items } => {
            if client.selected() == Some(profile.as_str()) {
                view.set_skills(Some(&items), cx);
            }
        }
        DetailsEvent::SkillContent { name, content } => {
            view.set_skill_content(name, content, cx);
        }
        DetailsEvent::RoutineRuns { job_id, runs } => {
            view.set_routine_runs(job_id, runs, cx);
        }
    }
}

fn prompt_and_stage(label: &'static str, ask: &Sender<Input>, cx: &mut App) {
    let rx = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: true,
        prompt: Some(label.into()),
    });
    let ask = ask.clone();
    cx.spawn(async move |cx| {
        let Ok(Ok(Some(paths))) = rx.await else {
            return;
        };
        cx.update(|cx| stage_paths(paths, &ask, cx));
    })
    .detach();
}

fn stage_paths(paths: Vec<PathBuf>, ask: &Sender<Input>, cx: &App) {
    let ask = ask.clone();
    cx.background_executor()
        .spawn(async move {
            for path in paths {
                let name = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("attachment")
                    .to_owned();
                let mime = guess_mime(&path);
                if mime.starts_with("image/") {
                    if let Ok(bytes) = std::fs::read(&path) {
                        let _ = ask
                            .send(Input::AttachImage {
                                content_base64: encode_base64(&bytes),
                                filename: name,
                            })
                            .await;
                    }
                } else {
                    let _ = ask
                        .send(Input::AttachFile {
                            path: Some(path.to_string_lossy().into_owned()),
                            data_url: None,
                            name,
                            mime,
                        })
                        .await;
                }
            }
        })
        .detach();
}

fn convert_skill(row: SkillRow) -> SkillItem {
    let provenance = match row.provenance {
        SkillProvenance::Agent => SkillSource::Agent,
        SkillProvenance::External => SkillSource::External,
        SkillProvenance::Bundled => SkillSource::Bundled,
        SkillProvenance::Hub => SkillSource::Hub,
    };
    SkillItem {
        name: row.name,
        description: row.description,
        provenance,
        enabled: row.enabled,
    }
}

fn convert_run(run: RoutineRun) -> RoutineRunItem {
    let title = run
        .title
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| run.id.clone());
    let status = if run.is_active {
        "Running".to_owned()
    } else {
        run.end_reason
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Completed".to_owned())
    };
    RoutineRunItem {
        id: run.id,
        title,
        status,
        preview: run.preview.unwrap_or_default(),
        started_at: run.started_at.map(|ts| ts as i64),
    }
}

fn guess_mime(path: &Path) -> String {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(str::to_ascii_lowercase);
    match ext.as_deref() {
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("bmp") => "image/bmp",
        Some("svg") => "image/svg+xml",
        Some("ico") => "image/x-icon",
        Some("pdf") => "application/pdf",
        Some("json") => "application/json",
        Some("md" | "txt" | "csv" | "log" | "rs" | "py" | "ts" | "js") => "text/plain",
        _ => "application/octet-stream",
    }
    .to_owned()
}

pub(crate) fn encode_base64(input: &[u8]) -> String {
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let a = chunk[0];
        let b = chunk.get(1).copied().unwrap_or(0);
        let c = chunk.get(2).copied().unwrap_or(0);
        let n = ((a as u32) << 16) | ((b as u32) << 8) | (c as u32);
        out.push(BASE64_TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(BASE64_TABLE[((n >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(BASE64_TABLE[((n >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(BASE64_TABLE[(n & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::encode_base64;

    #[test]
    fn base64_encodes_all_padding_cases() {
        assert_eq!(encode_base64(b""), "");
        assert_eq!(encode_base64(b"a"), "YQ==");
        assert_eq!(encode_base64(b"ab"), "YWI=");
        assert_eq!(encode_base64(b"abc"), "YWJj");
        assert_eq!(encode_base64(b"hello"), "aGVsbG8=");
    }
}
