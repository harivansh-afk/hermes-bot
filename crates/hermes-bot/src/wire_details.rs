use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use async_channel::{Receiver, Sender, bounded};
use base64::prelude::{BASE64_STANDARD, Engine as _};
use gpui_kit::*;
use hermes_core::{Client, Input, RoutineEdit, RoutineEditRequest, RoutineHttp, RoutineOperation};
use hermes_net::{Endpoint, HttpClient, HttpError};
use hermes_proto::{MediaBytes, RoutineRun, SkillProvenance, SkillRow};
use hermes_ui::{BotWindow, HistoryHit, RoutineIntent, RoutineRunItem, SkillItem, SkillSource};

use crate::app::dispatch;

mod uploads;
pub(crate) use uploads::Uploads;

mod download;

const REQUEST_CAPACITY: usize = 64;
const EVENT_CAPACITY: usize = 64;
const ROUTINE_RUNS_LIMIT: u32 = 10;
const UPLOAD_LIMIT: usize = 16 * 1024 * 1024;
const TOO_LARGE: &str = "Over 16 MiB";
type UploadTarget = ((String, String), usize);

pub(crate) enum HttpRequest {
    Download(download::Request),
    Routine(RoutineHttp),
    EditRoutine(RoutineEditRequest),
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
    HttpBridge { requests, events }
}

async fn handle_request(
    http: &HttpClient,
    req: HttpRequest,
    tx: &Sender<HttpEvent>,
    ask: &Sender<Input>,
) {
    let event = match req {
        HttpRequest::Download(request) => return request.run(http).await,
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
        HttpRequest::EditRoutine(request) => {
            let _ = ask.send(edit_routine(http, request).await).await;
            return;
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

async fn edit_routine(http: &HttpClient, request: RoutineEditRequest) -> Input {
    let result = match request.edit {
        RoutineEdit::Load(job) => http
            .routine_detail(&request.profile, &job)
            .await
            .map_err(|_| "Could not load this routine. Reopen details and try again."),
        RoutineEdit::Save { original, draft } => http
            .save_routine(&request.profile, original.as_deref(), &draft)
            .await
            .map_err(|error| match error {
                HttpError::Invalid => {
                    "Hermes rejected the routine. Check the schedule and instructions."
                }
                HttpError::StaleRoutine | HttpError::NotFound => {
                    "This routine changed. Reopen details before editing."
                }
                _ => "Save not confirmed. Check the routine list before retrying.",
            }),
    };
    Input::RoutineEdited {
        ticket: request.ticket,
        result,
    }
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
    on_save_drafts: impl Fn(BTreeMap<String, String>) + 'static,
    cx: &mut Context<BotWindow>,
) {
    wire_composer(view, ask, on_save_drafts, cx);
    wire_details_panel(view, ask, requests);
    wire_media(view, requests, cx);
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

    let open_models = ask.clone();
    view.set_on_open_models(Rc::new(move |window, cx| {
        dispatch(&open_models, Input::ListModels, window, cx);
    }));

    let pick_model = ask.clone();
    view.set_on_pick_model(Rc::new(move |profile, choice, confirmed, window, cx| {
        dispatch(
            &pick_model,
            Input::PickModel {
                profile: profile.to_owned(),
                model: choice.model.clone(),
                provider: choice.provider.clone(),
                confirmed,
            },
            window,
            cx,
        );
    }));

    let dismiss_confirm = ask.clone();
    view.set_on_dismiss_model_confirm(Rc::new(move |_, _| {
        let _ = dismiss_confirm.try_send(Input::DismissModelConfirm);
    }));

    let actions = ask.clone();
    view.composer().update(cx, |composer, _| {
        composer.set_actions(move |action| actions.try_send(Input::Composer(action)).is_ok());
    });
}

fn wire_details_panel(view: &mut BotWindow, ask: &Sender<Input>, requests: &Sender<HttpRequest>) {
    let inspect_ask = ask.clone();
    let inspect_reqs = requests.clone();
    let session = ask.clone();
    view.set_on_inspect_session(Rc::new(move |owner, child| {
        let input = match child {
            Some(id) => Input::InspectChild(owner, id),
            None => Input::InspectSession(owner),
        };
        session.try_send(input).is_ok()
    }));
    view.set_on_inspect(Rc::new(move |profile, window, cx| {
        if dispatch(&inspect_ask, Input::Inspect(profile.into()), window, cx) {
            dispatch(
                &inspect_reqs,
                HttpRequest::Skills(profile.into()),
                window,
                cx,
            );
        }
    }));

    let edits = ask.clone();
    view.set_on_edit_routine(Rc::new(move |request| {
        edits.try_send(Input::EditRoutine(request)).is_ok()
    }));
    let skill_reqs = requests.clone();
    view.set_on_load_skill_content(Rc::new(move |profile, name, window, cx| {
        let request = HttpRequest::SkillContent {
            profile: profile.into(),
            name: name.into(),
        };
        dispatch(&skill_reqs, request, window, cx);
    }));

    let actions = ask.clone();
    let runs = requests.clone();
    let latest = Arc::new(AtomicU64::new(0));
    view.set_on_routine(Rc::new(move |profile, job_id, intent, window, cx| {
        let (profile, job_id) = (profile.to_owned(), job_id.to_owned());
        let input = match intent {
            RoutineIntent::Pause => Input::PauseRoutine { profile, job_id },
            RoutineIntent::Resume => Input::ResumeRoutine { profile, job_id },
            RoutineIntent::Delete => Input::DeleteRoutine { profile, job_id },
            RoutineIntent::Run => Input::RunRoutine { profile, job_id },
            RoutineIntent::Cancel => Input::CancelRoutine { profile, job_id },
            RoutineIntent::History => {
                let request = HttpRequest::RoutineRuns {
                    profile,
                    job_id,
                    generation: latest.fetch_add(1, Ordering::Relaxed) + 1,
                    latest: latest.clone(),
                };
                dispatch(&runs, request, window, cx);
                return;
            }
        };
        dispatch(&actions, input, window, cx);
    }));
}

fn wire_media(view: &mut BotWindow, requests: &Sender<HttpRequest>, cx: &mut Context<BotWindow>) {
    let owner = view.attachment_target();
    let loader = requests.clone();
    let entity = cx.entity_id();
    view.set_media_loader(Rc::new(move |path, window, cx| {
        let target = owner.borrow();
        let Some(((profile, _), _)) = target.as_ref() else {
            return Some(Err(media_unavailable()));
        };
        let source = GatewayImage {
            entity,
            profile: profile.clone(),
            path: path.to_owned(),
            requests: loader.clone(),
        };
        window.use_asset::<GatewayImage>(&source, cx)
    }));
    let requests = requests.clone();
    let view_id = cx.weak_entity();
    let open: hermes_ui::OpenFileHandler = Arc::new(move |target, window, cx| {
        if target.starts_with("http://") || target.starts_with("https://") {
            cx.open_url(target);
            return;
        }
        let Some(view) = view_id.upgrade() else {
            return;
        };
        let owner = view.read(cx).attachment_target();
        let Some((chat, _)) = owner.borrow().clone() else {
            warn(window, "Open a chat to download a file.", cx);
            return;
        };
        download::open(target, chat, &requests, view, window, cx);
    });
    view.set_on_open_url(open.clone(), cx);
    view.set_on_open_file(open, cx);
}

pub(crate) fn present(client: &Client, view: &mut BotWindow, cx: &mut Context<BotWindow>) {
    view.set_routine_error(client.routine_error(), cx);
    view.set_inbox(client.inbox(), cx);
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
    view.composer().update(cx, |composer, cx| {
        composer.present_actions(
            client.steer_target(),
            client.completion(),
            client.commands(),
            cx,
        );
    });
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
        HttpEvent::Skills { profile, items } if view.shows_profile(&profile) => {
            view.set_skills(Some(&items), cx);
        }
        HttpEvent::SkillContent {
            profile,
            name,
            content,
        } if view.shows_profile(&profile) => {
            view.set_skill_content(name, content, cx);
        }
        HttpEvent::RoutineRuns {
            profile,
            job_id,
            runs,
        } if view.shows_profile(&profile) => match runs {
            Ok(items) => view.set_routine_runs(job_id, items, cx),
            Err(message) => view.routine_history_failed(&job_id, message, cx),
        },
        HttpEvent::Skills { .. }
        | HttpEvent::SkillContent { .. }
        | HttpEvent::RoutineRuns { .. } => {}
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

enum Picker {
    File,
    Image,
}

impl Picker {
    fn accepts(&self, path: &Path) -> bool {
        matches!(self, Self::File) || guess_mime(path).starts_with("image/")
    }
}

fn prompt_and_stage(
    picker: Picker,
    target: Option<UploadTarget>,
    uploads: Uploads,
    window: &mut Window,
    cx: &mut App,
) {
    let handle = window.window_handle();
    let label = match picker {
        Picker::File => "Attach file",
        Picker::Image => "Attach image",
    };
    let rx = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: true,
        prompt: Some(label.into()),
    });
    cx.spawn(async move |cx| {
        let result = rx.await;
        let _ = handle.update(cx, |_, window, cx| match result {
            Ok(Ok(Some(paths))) if paths.iter().any(|path| !picker.accepts(path)) => {
                warn(window, "Choose image files only.", cx);
            }
            Ok(Ok(Some(paths))) => uploads.stage(
                paths.into_iter().map(Source::file).collect(),
                target,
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
    File(PathBuf, OnceLock<Box<[u8]>>),
    Clipboard(String, Vec<u8>),
}

impl Source {
    fn file(path: PathBuf) -> Self {
        Self::File(path, OnceLock::new())
    }

    fn name(&self) -> String {
        let path = match self {
            Self::File(path, _) => path.as_path(),
            Self::Clipboard(name, _) => Path::new(name),
        };
        path.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    }

    fn bytes(&self, progress: &mut impl FnMut(u8) -> bool) -> Result<&[u8], String> {
        match self {
            Self::Clipboard(_, bytes) => {
                check_size(bytes.len())?;
                Ok(bytes)
            }
            Self::File(path, saved) => {
                if let Some(bytes) = saved.get() {
                    return Ok(bytes);
                }
                let data = read_attachment(path, progress)?;
                check_size(data.len())?;
                Ok(saved.get_or_init(|| data.into_boxed_slice()))
            }
        }
    }

    fn encode(
        &self,
        mut progress: impl FnMut(u8) -> bool,
        preview: &OnceLock<Arc<RenderImage>>,
    ) -> Result<(String, String), String> {
        let bytes = self.bytes(&mut progress)?;
        if !progress(100) {
            return Err("Cancelled".into());
        }
        let mime = guess_mime(Path::new(&self.name()));
        if mime.starts_with("image/")
            && preview.get().is_none()
            && let Some(image) = uploads::preview_image(bytes, 48)
        {
            let _ = preview.set(image);
        }
        let mut payload = if mime.starts_with("image/") {
            String::new()
        } else {
            format!("data:{mime};base64,")
        };
        BASE64_STANDARD.encode_string(bytes, &mut payload);
        Ok((mime, payload))
    }
}

fn check_size(len: usize) -> Result<(), String> {
    match len {
        0 => Err("Empty file".into()),
        1..=UPLOAD_LIMIT => Ok(()),
        _ => Err(TOO_LARGE.into()),
    }
}

fn read_attachment(path: &Path, progress: &mut impl FnMut(u8) -> bool) -> Result<Vec<u8>, String> {
    let failed = |_| "Read failed".to_owned();
    let metadata = path.metadata().map_err(failed)?;
    if !metadata.is_file() {
        return Err("Not a file".into());
    }
    if metadata.len() > UPLOAD_LIMIT as u64 {
        return Err(TOO_LARGE.into());
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    let mut file = std::fs::File::open(path)
        .map_err(failed)?
        .take(UPLOAD_LIMIT as u64 + 1);
    let mut chunk = vec![0; 512 * 1024];
    loop {
        let read = file.read(&mut chunk).map_err(failed)?;
        if read == 0 {
            break;
        }
        bytes.extend_from_slice(&chunk[..read]);
        let percent = (100 * bytes.len() / (metadata.len() as usize).max(1)).min(99);
        if !progress(percent as u8) {
            return Err("Cancelled".into());
        }
    }
    Ok(bytes)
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
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    hermes_core::attachment_mime(name, false).to_owned()
}

#[cfg(test)]
mod tests {
    use super::{
        HttpRequest, MediaBytes, Picker, Source, TOO_LARGE, UPLOAD_LIMIT, bounded, fetch_image,
    };

    #[test]
    fn image_picker_rejects_documents_but_file_picker_accepts_them() {
        assert!(Picker::Image.accepts("photo.JPEG".as_ref()));
        assert!(!Picker::Image.accepts("photo.png.pdf".as_ref()));
        assert!(Picker::File.accepts("photo.png.pdf".as_ref()));
    }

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
        std::fs::write(&path, vec![1; 1024 * 1024]).unwrap();
        let source = Source::file(path.clone());
        assert_eq!(source.name(), path.file_name().unwrap().to_str().unwrap());
        let mut stopped = 0;
        let cancelled = source.encode(
            |percent| {
                stopped = percent;
                false
            },
            &Default::default(),
        );
        assert!(cancelled.is_err());
        assert_eq!(stopped, 50);
        std::fs::write(&path, b"retry").unwrap();
        let mut progress = Vec::new();
        let result = source.encode(
            |percent| {
                progress.push(percent);
                true
            },
            &Default::default(),
        );
        assert_eq!(progress.last(), Some(&100));
        std::fs::remove_file(&path).unwrap();
        assert_eq!(source.encode(|_| true, &Default::default()), result);
        assert_eq!(
            result.unwrap(),
            (
                "text/plain".into(),
                "data:text/plain;base64,cmV0cnk=".into()
            )
        );
        assert!(
            Source::file(path)
                .encode(|_| true, &Default::default())
                .is_err()
        );
    }

    #[test]
    fn image_uploads_reject_empty_and_oversize_before_encoding() {
        let image = |bytes| {
            Source::Clipboard("clip.png".into(), bytes).encode(|_| true, &Default::default())
        };
        assert_eq!(
            image(b"hello".to_vec()).unwrap(),
            ("image/png".into(), "aGVsbG8=".into())
        );
        assert!(image(Vec::new()).is_err());
        assert_eq!(image(vec![0; UPLOAD_LIMIT + 1]).unwrap_err(), TOO_LARGE);
    }
}
