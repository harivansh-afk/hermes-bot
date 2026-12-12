use std::cell::RefCell;
use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use async_channel::{Receiver, Sender, bounded};
use base64::prelude::{BASE64_STANDARD, Engine as _};
use gpui_kit::*;
use hermes_core::{Client, Input, RoutineHttp, RoutineOperation};
use hermes_net::{Endpoint, HttpClient};
use hermes_proto::{MediaBytes, RoutineRun, SkillProvenance, SkillRow};
use hermes_ui::{BotWindow, HistoryHit, RoutineRunItem, SkillItem, SkillSource};

const REQUEST_CAPACITY: usize = 64;
const EVENT_CAPACITY: usize = 64;
const ROUTINE_RUNS_LIMIT: u32 = 10;
const UPLOAD_LIMIT: usize = 16 * 1024 * 1024;
const TOO_LARGE: &str = "Over 16 MiB";
static NEXT_UPLOAD: AtomicU64 = AtomicU64::new(0);
type UploadTarget = ((String, String), usize);

pub(crate) enum HttpRequest {
    Routine(RoutineHttp),
    Media {
        profile: String,
        path: String,
        reply: Sender<MediaBytes>,
    },
    Search {
        profile: String,
        query: String,
        reply: Sender<Vec<HistoryHit>>,
    },
    Skills(String),
    SkillContent {
        profile: String,
        name: String,
    },
    RoutineRuns {
        profile: String,
        job_id: String,
        generation: u64,
        latest: Arc<AtomicU64>,
    },
    DeleteProfile(String),
}

pub(crate) enum HttpEvent {
    ModelAliases(BTreeMap<String, (String, String)>),
    Skills {
        profile: String,
        items: Vec<SkillItem>,
    },
    SkillContent {
        profile: String,
        name: String,
        content: String,
    },
    RoutineRuns {
        profile: String,
        job_id: String,
        runs: Result<Vec<RoutineRunItem>, String>,
    },
}

pub(crate) struct HttpBridge {
    pub requests: Sender<HttpRequest>,
    pub events: Receiver<HttpEvent>,
    pub active_profile: Rc<RefCell<Option<String>>>,
}

pub(crate) fn spawn_worker(
    endpoint_rx: Receiver<Endpoint>,
    ask: Sender<Input>,
    cx: &App,
) -> HttpBridge {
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
                        let _ = alias_tx.send(HttpEvent::ModelAliases(map)).await;
                    }
                }
            })
            .detach();

            for _ in 0..4 {
                let requests = request_rx.clone();
                let http = http.clone();
                let events = event_tx.clone();
                let ask = ask.clone();
                bg.spawn(async move {
                    while let Ok(req) = requests.recv().await {
                        handle_request(&http, req, &events, &ask).await;
                    }
                })
                .detach();
            }
        })
        .detach();
    HttpBridge {
        requests,
        events,
        active_profile: Rc::new(RefCell::new(None)),
    }
}

async fn handle_request(
    http: &HttpClient,
    req: HttpRequest,
    tx: &Sender<HttpEvent>,
    ask: &Sender<Input>,
) {
    let event = match req {
        HttpRequest::Media {
            profile,
            path,
            reply,
        } => {
            return load_media(http, &profile, &path, reply).await;
        }
        HttpRequest::Search {
            profile,
            query,
            reply,
        } => {
            return search_history(http, profile, query, reply).await;
        }
        HttpRequest::Skills(profile) => {
            let Ok(list) = http.skills(&profile).await else {
                return;
            };
            let items = list.skills.into_iter().map(convert_skill).collect();
            HttpEvent::Skills { profile, items }
        }
        HttpRequest::SkillContent { profile, name } => {
            let Ok(content) = http.skill_content(&profile, &name).await else {
                return;
            };
            HttpEvent::SkillContent {
                profile,
                name: content.name,
                content: content.content,
            }
        }
        HttpRequest::Routine(request) => {
            let _ = ask.send(routine_request(http, request).await).await;
            return;
        }
        HttpRequest::RoutineRuns {
            profile,
            job_id,
            generation,
            latest,
        } => {
            let runs = routine_history(http, &profile, &job_id).await;
            if latest.load(Ordering::Relaxed) != generation {
                return;
            }
            HttpEvent::RoutineRuns {
                profile,
                job_id,
                runs,
            }
        }
        HttpRequest::DeleteProfile(profile) => {
            return crate::wire_sidebar::delete_profile(http, &profile, ask).await;
        }
    };
    let _ = tx.send(event).await;
}

async fn load_media(http: &HttpClient, profile: &str, path: &str, reply: Sender<MediaBytes>) {
    if !reply.is_closed()
        && let Ok(media) = http.media(profile, path).await
    {
        let _ = reply.send(media).await;
    }
}

async fn routine_history(
    http: &HttpClient,
    profile: &str,
    job_id: &str,
) -> Result<Vec<RoutineRunItem>, String> {
    let reply = http
        .routine_runs(profile, job_id, ROUTINE_RUNS_LIMIT)
        .await
        .map_err(|_| "Could not load recent runs.".to_owned())?;
    if reply.runs.iter().any(|run| {
        run.profile.as_deref().is_some_and(|owner| owner != profile)
            || run.cron_job_id.as_deref().is_some_and(|id| id != job_id)
    }) {
        return Err("History does not belong to this bot.".into());
    }
    Ok(reply.runs.into_iter().map(convert_run).collect())
}

pub(crate) fn routine_failed(request: RoutineHttp) -> Input {
    match request.operation {
        RoutineOperation::Cancel(_) => Input::RoutineStopped {
            request,
            stopped: false,
        },
        _ => Input::RoutineResponse {
            request,
            result: None,
        },
    }
}

async fn routine_request(http: &HttpClient, request: RoutineHttp) -> Input {
    let profile = &request.profile;
    let job = &request.job;
    let result = match &request.operation {
        RoutineOperation::Trigger => http.trigger_routine(profile, job).await,
        RoutineOperation::Status(_) => http.routine_job(profile, job).await,
        RoutineOperation::Cancel(claim) => {
            let stopped = http
                .cancel_routine(profile, job, claim)
                .await
                .unwrap_or(false);
            return Input::RoutineStopped { request, stopped };
        }
    };
    Input::RoutineResponse {
        request,
        result: result.ok(),
    }
}

async fn search_history(
    http: &HttpClient,
    profile: String,
    query: String,
    reply: Sender<Vec<HistoryHit>>,
) {
    if reply.is_closed() {
        return;
    }
    let Ok(found) = http.session_search(&profile, &query, 25).await else {
        return;
    };
    let zone = jiff::tz::TimeZone::system();
    let hits = found
        .results
        .into_iter()
        .filter(|hit| {
            !hit.session_id.is_empty() && hit.profile.as_ref().is_none_or(|p| p == &profile)
        })
        .map(|hit| {
            let date = hit
                .last_active
                .or(hit.session_started)
                .or(hit.started_at)
                .and_then(|time| jiff::Timestamp::from_second(time as i64).ok())
                .map(|stamp| stamp.to_zoned_datetime(zone.clone()).date().to_string())
                .unwrap_or_default();
            HistoryHit {
                session: hit.session_id,
                title: hit
                    .title
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "Untitled chat".into()),
                snippet: hit.snippet,
                date,
            }
        })
        .collect();
    let _ = reply.try_send(hits);
}

pub(crate) fn wire(
    view: &mut BotWindow,
    ask: &Sender<Input>,
    requests: &Sender<HttpRequest>,
    active_profile: &Rc<RefCell<Option<String>>>,
    on_save_drafts: impl Fn(BTreeMap<String, String>) + 'static,
    cx: &mut Context<BotWindow>,
) {
    wire_composer(view, ask, on_save_drafts, cx);
    wire_details_panel(view, ask, requests, active_profile, cx);
    let requests = requests.clone();
    view.set_history_search(Rc::new(move |profile, query| {
        let (reply, result) = bounded(1);
        let sent = requests.try_send(HttpRequest::Search {
            profile,
            query,
            reply,
        });
        Box::pin(async move {
            sent.ok()?;
            result.recv().await.ok()
        })
    }));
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
        Rc::new(move |text, interrupt, _, _| {
            send.try_send(Input::Submit { text, interrupt }).is_ok()
        }),
        cx,
    );

    let open_models = ask.clone();
    view.set_on_open_models(Rc::new(move |_, _| {
        let _ = open_models.try_send(Input::ListModels);
    }));

    let pick_model = ask.clone();
    view.set_on_pick_model(Rc::new(move |profile, choice, confirmed, _, _| {
        let _ = pick_model.try_send(Input::PickModel {
            profile: profile.to_owned(),
            model: choice.model.clone(),
            provider: choice.provider.clone(),
            confirmed,
        });
    }));

    let dismiss_confirm = ask.clone();
    view.set_on_dismiss_model_confirm(Rc::new(move |_, _| {
        let _ = dismiss_confirm.try_send(Input::DismissModelConfirm);
    }));

    let open_cmds = ask.clone();
    view.set_on_open_commands(
        Rc::new(move |_, _| {
            let _ = open_cmds.try_send(Input::ListCommands);
        }),
        cx,
    );

    wire_uploads(view, ask, cx);
}

fn wire_uploads(view: &mut BotWindow, ask: &Sender<Input>, cx: &mut Context<BotWindow>) {
    let detach = ask.clone();
    view.set_on_detach(
        Rc::new(move |path, window, cx| {
            let input = Input::DetachAttachment {
                path: path.to_owned(),
            };
            if detach.try_send(input).is_err() {
                warn(window, "Could not remove attachment.", cx);
            }
        }),
        cx,
    );

    let paste = ask.clone();
    let target = view.attachment_target();
    view.set_on_paste_image(
        Rc::new(move |filename, bytes, window, cx| {
            stage(
                vec![Source::Clipboard(filename, bytes)],
                target.borrow().clone(),
                &paste,
                window,
                cx,
            );
        }),
        cx,
    );

    let drop_ask = ask.clone();
    let target = view.attachment_target();
    view.set_on_drop_paths(
        Rc::new(move |paths, window, cx| {
            stage(
                paths.into_iter().map(Source::File).collect(),
                target.borrow().clone(),
                &drop_ask,
                window,
                cx,
            )
        }),
        cx,
    );

    let file_ask = ask.clone();
    let target = view.attachment_target();
    view.set_on_pick_file(
        Rc::new(move |window, cx| {
            prompt_and_stage(
                "Attach file",
                target.borrow().clone(),
                &file_ask,
                window,
                cx,
            )
        }),
        cx,
    );

    let image_ask = ask.clone();
    let target = view.attachment_target();
    view.set_on_pick_image(
        Rc::new(move |window, cx| {
            prompt_and_stage(
                "Attach image",
                target.borrow().clone(),
                &image_ask,
                window,
                cx,
            )
        }),
        cx,
    );
}

fn wire_details_panel(
    view: &mut BotWindow,
    ask: &Sender<Input>,
    requests: &Sender<HttpRequest>,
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
            let _ = inspect_reqs.try_send(HttpRequest::Skills(profile));
        }
    }));

    let action = |input: fn(String, String) -> Input| -> hermes_ui::RoutineActionHandler {
        let ask = ask.clone();
        let owner = active_profile.clone();
        Rc::new(move |job_id, _, _| {
            if let Some(profile) = owner.borrow().clone() {
                let _ = ask.try_send(input(profile, job_id.to_owned()));
            }
        })
    };
    view.set_on_pause_routine(action(|profile, job_id| Input::PauseRoutine {
        profile,
        job_id,
    }));
    view.set_on_resume_routine(action(|profile, job_id| Input::ResumeRoutine {
        profile,
        job_id,
    }));
    view.set_on_delete_routine(action(|profile, job_id| Input::DeleteRoutine {
        profile,
        job_id,
    }));
    view.set_on_run_routine(action(|profile, job_id| Input::RunRoutine {
        profile,
        job_id,
    }));
    view.set_on_cancel_routine(action(|profile, job_id| Input::CancelRoutine {
        profile,
        job_id,
    }));

    let runs_reqs = requests.clone();
    let runs_profile = active_profile.clone();
    let latest = Arc::new(AtomicU64::new(0));
    view.set_on_load_routine_runs(Rc::new(move |job_id, _, cx| {
        if let Some(profile) = runs_profile.borrow().clone() {
            let req = HttpRequest::RoutineRuns {
                profile,
                job_id: job_id.to_owned(),
                generation: latest.fetch_add(1, Ordering::Relaxed) + 1,
                latest: latest.clone(),
            };
            let sender = runs_reqs.clone();
            cx.background_executor()
                .spawn(async move {
                    let _ = sender.send(req).await;
                })
                .detach();
        }
    }));

    let skill_reqs = requests.clone();
    let skill_profile = active_profile.clone();
    view.set_on_load_skill_content(Rc::new(move |name, _, _| {
        if let Some(profile) = skill_profile.borrow().clone() {
            let _ = skill_reqs.try_send(HttpRequest::SkillContent {
                profile,
                name: name.to_owned(),
            });
        }
    }));

    wire_media(view, requests, active_profile, cx);
}

fn wire_media(
    view: &mut BotWindow,
    requests: &Sender<HttpRequest>,
    active_profile: &Rc<RefCell<Option<String>>>,
    cx: &mut Context<BotWindow>,
) {
    let profile = active_profile.clone();
    let loader = requests.clone();
    let entity = cx.entity_id();
    view.set_media_loader(Rc::new(move |path, window, cx| {
        let Some(profile) = profile.borrow().clone() else {
            return Some(Err(media_unavailable()));
        };
        let source = GatewayImage {
            entity,
            profile,
            path: path.to_owned(),
            requests: loader.clone(),
        };
        window.use_asset::<GatewayImage>(&source, cx)
    }));
    let requests = requests.clone();
    let view_id = cx.weak_entity();
    view.set_on_open_file(
        Arc::new(move |target, window, cx| {
            if target.starts_with("http://") || target.starts_with("https://") {
                cx.open_url(target);
                return;
            }
            let Some(view) = view_id.upgrade() else {
                return;
            };
            let owner = view.read(cx).attachment_target();
            let Some(((profile, _), _)) = owner.borrow().clone() else {
                warn(window, "Open a chat to download an image.", cx);
                return;
            };
            save_image(target, profile, &requests, window, cx);
        }),
        cx,
    );
}

pub(crate) fn present(
    client: &Client,
    active_profile: &Rc<RefCell<Option<String>>>,
    view: &mut BotWindow,
    cx: &mut Context<BotWindow>,
) {
    *active_profile.borrow_mut() = client.selected().map(str::to_owned);
    view.set_routine_error(client.routine_error(), cx);
    view.set_models(client.models(), cx);
    view.set_model_confirm(client.model_confirm().cloned(), cx);
    let staged = client.draft_attachments();
    let uploads = client.upload_chips();
    let remaining =
        hermes_ui::tokens::COMPOSER_MAX_ATTACHMENTS.saturating_sub(staged.len() + uploads.len());
    *view.attachment_target().borrow_mut() = client
        .selected()
        .zip(client.selected_chat())
        .map(|(profile, session)| ((profile.to_owned(), session.to_owned()), remaining));
    view.set_attachments(&staged, cx);
    view.set_uploads(uploads, cx);
    view.set_commands(client.commands(), cx);
    view.set_mcp_servers(client.mcp_servers(), cx);
}

pub(crate) fn apply_event(
    event: HttpEvent,
    client: &mut Client,
    view: &mut BotWindow,
    cx: &mut Context<BotWindow>,
) {
    match event {
        HttpEvent::ModelAliases(map) => client.set_model_aliases(map),
        HttpEvent::Skills { profile, items } => {
            if client.selected() == Some(profile.as_str()) {
                view.set_skills(Some(&items), cx);
            }
        }
        HttpEvent::SkillContent {
            profile,
            name,
            content,
        } => {
            if client.selected() == Some(&profile) {
                view.set_skill_content(name, content, cx);
            }
        }
        HttpEvent::RoutineRuns {
            profile,
            job_id,
            runs,
        } => {
            if client.selected() == Some(&profile) {
                match runs {
                    Ok(items) => view.set_routine_runs(job_id, items, cx),
                    Err(message) => view.routine_history_failed(&job_id, message, cx),
                }
            }
        }
    }
}

#[derive(Clone)]
struct GatewayImage {
    entity: EntityId,
    profile: String,
    path: String,
    requests: Sender<HttpRequest>,
}

impl Hash for GatewayImage {
    fn hash<H: Hasher>(&self, state: &mut H) {
        (self.entity, &self.profile, &self.path).hash(state);
    }
}

fn media_unavailable() -> ImageCacheError {
    ImageCacheError::Asset("Image unavailable".into())
}

impl Asset for GatewayImage {
    type Source = Self;
    type Output = Result<Arc<RenderImage>, ImageCacheError>;

    fn load(source: Self, cx: &mut App) -> impl Future<Output = Self::Output> + Send + 'static {
        let renderer = cx.svg_renderer();
        async move {
            let media = fetch_image(&source.requests, source.profile, source.path)
                .await
                .ok_or_else(media_unavailable)?;
            if media.format() == ImageFormat::Svg {
                return Err(media_unavailable());
            }
            media.to_image_data(renderer).map_err(Into::into)
        }
    }
}

async fn fetch_image(
    requests: &Sender<HttpRequest>,
    profile: String,
    path: String,
) -> Option<Image> {
    if !guess_mime(Path::new(&path)).starts_with("image/") || path.contains("://") {
        return None;
    }
    let (reply, rx) = bounded(1);
    requests
        .send(HttpRequest::Media {
            profile,
            path,
            reply,
        })
        .await
        .ok()?;
    let media = rx.recv().await.ok()?;
    let format = match media.mime.as_str() {
        "image/x-icon" => ImageFormat::Ico,
        mime => ImageFormat::from_mime_type(mime)?,
    };
    Some(Image::from_bytes(format, media.bytes))
}

fn warn(window: &mut Window, message: &str, cx: &mut App) {
    drop(window.prompt(PromptLevel::Warning, message, None, &["OK"], cx));
}

fn save_image(
    target: &str,
    profile: String,
    requests: &Sender<HttpRequest>,
    window: &mut Window,
    cx: &mut App,
) {
    let path = target.strip_prefix("file://").unwrap_or(target).to_owned();
    if !guess_mime(Path::new(&path)).starts_with("image/") {
        warn(
            window,
            "This file is on the gateway. Only images can be downloaded here.",
            cx,
        );
        return;
    }
    let handle = window.window_handle();
    let requests = requests.clone();
    cx.spawn(async move |cx| {
        let Some(media) = fetch_image(&requests, profile, path).await else {
            let _ = handle.update(cx, |_, window, cx| {
                warn(window, "Could not download image.", cx)
            });
            return;
        };
        let ext = media.format().extension();
        let rx =
            cx.update(|cx| cx.prompt_for_new_path(Path::new(""), Some(&format!("image.{ext}"))));
        let destination = match rx.await {
            Ok(Ok(Some(destination))) => destination,
            Ok(Ok(None)) => return,
            _ => {
                let _ = handle.update(cx, |_, window, cx| {
                    warn(window, "Could not choose a destination.", cx)
                });
                return;
            }
        };
        let write = cx
            .background_executor()
            .spawn(async move { std::fs::write(destination, media.bytes) });
        if write.await.is_err() {
            let _ = handle.update(cx, |_, window, cx| {
                warn(window, "Could not save image.", cx)
            });
        }
    })
    .detach();
}

fn prompt_and_stage(
    label: &'static str,
    target: Option<UploadTarget>,
    ask: &Sender<Input>,
    window: &mut Window,
    cx: &mut App,
) {
    let handle = window.window_handle();
    let rx = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: true,
        prompt: Some(label.into()),
    });
    let ask = ask.clone();
    cx.spawn(async move |cx| {
        let result = rx.await;
        let _ = handle.update(cx, |_, window, cx| match result {
            Ok(Ok(Some(paths))) => stage(
                paths.into_iter().map(Source::File).collect(),
                target,
                &ask,
                window,
                cx,
            ),
            Ok(Ok(None)) => {}
            _ => warn(window, "Could not select attachments.", cx),
        });
    })
    .detach();
}

enum Source {
    File(PathBuf),
    Clipboard(String, Vec<u8>),
}

impl Source {
    fn name(&self) -> String {
        match self {
            Self::File(path) => path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            Self::Clipboard(name, _) => name.clone(),
        }
    }

    fn encode(self) -> Result<(String, String), String> {
        let name = self.name();
        let bytes = match self {
            Self::Clipboard(_, bytes) => bytes,
            Self::File(path) => read_attachment(&path)?,
        };
        if bytes.is_empty() {
            return Err("Empty file".into());
        }
        if bytes.len() > UPLOAD_LIMIT {
            return Err(TOO_LARGE.into());
        }
        let mime = guess_mime(Path::new(&name));
        let mut payload = if mime.starts_with("image/") {
            String::new()
        } else {
            format!("data:{mime};base64,")
        };
        BASE64_STANDARD.encode_string(bytes, &mut payload);
        Ok((mime, payload))
    }
}

fn read_attachment(path: &Path) -> Result<Vec<u8>, String> {
    let failed = |_| "Read failed".to_owned();
    let metadata = path.metadata().map_err(failed)?;
    if !metadata.is_file() {
        return Err("Not a file".into());
    }
    if metadata.len() > UPLOAD_LIMIT as u64 {
        return Err(TOO_LARGE.into());
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    std::fs::File::open(path)
        .map_err(failed)?
        .take(UPLOAD_LIMIT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(failed)?;
    Ok(bytes)
}

fn stage(
    sources: Vec<Source>,
    target: Option<UploadTarget>,
    ask: &Sender<Input>,
    window: &mut Window,
    cx: &mut App,
) {
    let Some((owner, remaining)) = target else {
        warn(window, "Open a chat before attaching files.", cx);
        return;
    };
    if sources.len() > remaining {
        warn(window, "A message can have up to six attachments.", cx);
        return;
    }
    let mut jobs = Vec::new();
    for source in sources {
        let id = format!(
            "upload:{:016x}",
            NEXT_UPLOAD.fetch_add(1, Ordering::Relaxed)
        );
        let begin = Input::BeginUpload {
            id: id.clone(),
            owner: owner.clone(),
            name: source.name(),
        };
        if ask.try_send(begin).is_err() {
            warn(
                window,
                "Could not queue all attachments. Check the draft.",
                cx,
            );
            break;
        }
        jobs.push((id, source));
    }
    let ask = ask.clone();
    cx.background_executor()
        .spawn(async move {
            for (id, source) in jobs {
                let result = source.encode();
                if ask.send(Input::UploadRead { id, result }).await.is_err() {
                    break;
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
    let status = match run.end_reason.as_deref() {
        _ if run.is_active => "Running".into(),
        Some("cron_complete") => "Completed".into(),
        Some(reason) if !reason.is_empty() => reason.replace('_', " "),
        _ if run.ended_at.is_some() => "Ended".into(),
        _ => "Status unavailable".into(),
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

#[cfg(test)]
mod tests {
    use super::{HttpRequest, MediaBytes, Source, TOO_LARGE, UPLOAD_LIMIT, bounded, fetch_image};

    #[test]
    fn preview_uses_the_gateway_profile_and_path() {
        let (requests, rx) = bounded(1);
        futures_lite::future::block_on(async {
            let path = "/gateway/cache/image.png";
            let preview = fetch_image(&requests, "work".into(), path.into());
            let gateway = async {
                let HttpRequest::Media {
                    profile,
                    path: requested,
                    reply,
                } = rx.recv().await.unwrap()
                else {
                    panic!("expected media request")
                };
                assert_eq!(profile, "work");
                assert_eq!(requested, path);
                reply
                    .send(MediaBytes {
                        mime: "image/png".into(),
                        bytes: vec![1, 2],
                    })
                    .await
                    .unwrap();
            };
            let (image, ()) = futures_lite::future::zip(preview, gateway).await;
            assert_eq!(image.unwrap().bytes(), &[1, 2]);
            for target in ["/gateway/private.txt", "https://example.com/remote.png"] {
                let fetch = fetch_image(&requests, "work".into(), target.into());
                assert!(matches!(
                    futures_lite::future::poll_once(fetch).await,
                    Some(None)
                ));
            }
            assert!(rx.is_empty());
        });
    }

    #[test]
    fn upload_sends_file_bytes_and_only_the_display_name() {
        let path = std::env::temp_dir().join(format!("notes-{}.txt", std::process::id()));
        std::fs::write(&path, b"hello").unwrap();
        let source = Source::File(path.clone());
        assert_eq!(source.name(), path.file_name().unwrap().to_str().unwrap());
        let result = source.encode();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(
            result.unwrap(),
            (
                "text/plain".into(),
                "data:text/plain;base64,aGVsbG8=".into()
            )
        );
        assert!(Source::File(path).encode().is_err());
    }

    #[test]
    fn image_uploads_reject_empty_and_oversize_before_encoding() {
        let image = |bytes| Source::Clipboard("clip.png".into(), bytes).encode();
        assert_eq!(
            image(b"hello".to_vec()).unwrap(),
            ("image/png".into(), "aGVsbG8=".into())
        );
        assert!(image(Vec::new()).is_err());
        assert_eq!(image(vec![0; UPLOAD_LIMIT + 1]).unwrap_err(), TOO_LARGE);
    }
}
