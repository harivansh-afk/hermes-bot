use std::cell::Cell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use async_channel::{Receiver, Sender, bounded, unbounded};
use gpui_kit::*;
use hermes_cache::{Cache, SavedPrefs};
use hermes_core::{Activity, Client, Effect, Input, Row, SavedRoster, Tag};
use hermes_net::{Command, Endpoint};
use hermes_proto::{CallId, ConnState, Output, Reply, RpcError};
use hermes_ui::{BotLook, BotWindow, ConnectView, WindowState, tokens};

use crate::wire_palette::{self, PaletteWire};

use crate::wire_chrome::{self, UnreadTracker};

use crate::wire_details::{self, HttpEvent};

use crate::wire_sidebar::{self, SidebarWiring};

mod chat_copy;

const COMMAND_CAPACITY: usize = 256;
const OUTPUT_CAPACITY: usize = 1024;
const ACTIVE_FRAME: Duration = Duration::from_millis(33);
const IDLE_FRAME: Duration = Duration::from_secs(1);
const RPC_ERR_CLOSED: i64 = -32000;

type Remember = Rc<dyn Fn(&str, &str) -> Result<Endpoint, String>>;
type Recall = Arc<dyn Fn() -> Option<Endpoint> + Send + Sync>;

#[derive(Clone)]
pub struct Account {
    pub remember: Remember,
    pub recall: Recall,
    pub forget: Rc<dyn Fn()>,
}

#[derive(Clone)]
pub struct Setup {
    pub support_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub seed: u64,
    pub account: Account,
}

enum Save {
    State(SavedRoster, Vec<(String, Vec<Row>)>),
    Prefs(SavedPrefs),
    Drafts(BTreeMap<String, String>),
}

#[derive(Default)]
struct OpenWindows(Vec<(AnyWindowHandle, WeakEntity<BotWindow>)>);

impl Global for OpenWindows {}

pub(crate) fn in_active_window(
    cx: &mut App,
    act: impl FnOnce(&mut BotWindow, &mut Window, &mut Context<BotWindow>),
) {
    let Some(active) = cx.active_window() else {
        return;
    };
    let view = cx.try_global::<OpenWindows>().and_then(|open| {
        let (_, view) = open.0.iter().find(|(handle, _)| *handle == active)?;
        view.upgrade()
    });
    if let Some(view) = view {
        let _ = cx.update_window(active, |_, window, cx| {
            view.update(cx, |view, cx| act(view, window, cx));
        });
    }
}

struct Awaiting {
    sent: Receiver<CallId>,
    call_id: Option<CallId>,
    tag: Tag,
}

struct Shell {
    client: Client,
    cache: Option<Cache>,
    saves: Sender<Save>,
    writer: Option<Task<()>>,
    setup: Setup,
    commands: Sender<Command>,
    asks: Sender<Input>,
    closed: bool,
    awaiting: Vec<Awaiting>,
    view: Entity<BotWindow>,
    window: AnyWindowHandle,
    started: Instant,
    saved: SavedRoster,
    busy: bool,
    stream_pending: bool,
    unread: UnreadTracker,
    palette: PaletteWire,
    uploads: wire_details::Uploads,
    next_routine_poll: Duration,
    routine_requests: Sender<wire_details::HttpRequest>,
    sidebar: SidebarWiring,
}

pub fn ask(setup: Setup, cx: &mut App) -> Task<Result<AnyWindowHandle>> {
    let opening = gpui_kit::open_window(window_options(), cx, move |window, cx| {
        cx.new(|cx| {
            let connecting = Cell::new(false);
            ConnectView::new(
                move |server, token, window, cx| {
                    if connecting.get() {
                        return Ok(());
                    }
                    let endpoint = (setup.account.remember)(server, token)?;
                    connecting.set(true);
                    let opened = open(endpoint, setup.clone(), cx);
                    let connect = window.window_handle();
                    cx.spawn(async move |cx| {
                        if opened.await.is_ok() {
                            let _ =
                                cx.update_window(connect, |_, window, _| window.remove_window());
                        }
                    })
                    .detach();
                    Ok(())
                },
                window,
                cx,
            )
        })
    });
    cx.spawn(async move |_| Ok(opening.await?.0))
}

pub fn open(endpoint: Endpoint, setup: Setup, cx: &mut App) -> Task<Result<AnyWindowHandle>> {
    let host = endpoint.host().to_owned();
    show(host, async move { Some(endpoint) }, setup, cx)
}

pub fn reopen(host: String, setup: Setup, cx: &mut App) -> Task<Result<AnyWindowHandle>> {
    let recall = setup.account.recall.clone();
    show(host, async move { recall() }, setup, cx)
}

fn show(
    host: String,
    endpoint: impl Future<Output = Option<Endpoint>> + Send + 'static,
    setup: Setup,
    cx: &mut App,
) -> Task<Result<AnyWindowHandle>> {
    let cache = Cache::open_with_support(&setup.cache_dir, &setup.support_dir).ok();
    let mut client = Client::new(setup.seed);
    if let Some(roster) = cache.as_ref().and_then(Cache::roster) {
        client.restore(roster);
    }
    restore_selected(&mut client, cache.as_ref());

    let (commands, command_queue) = bounded(COMMAND_CAPACITY);
    let (output_queue, outputs) = bounded(OUTPUT_CAPACITY);
    let (endpoint_tx, endpoint_rx) = bounded(1);
    cx.background_executor()
        .spawn(async move {
            match endpoint.await {
                Some(endpoint) => {
                    let _ = endpoint_tx.try_send(endpoint.clone());
                    hermes_net::run(endpoint, command_queue, output_queue).await;
                }
                None => {
                    let _ = output_queue.send(Output::State(ConnState::Refused)).await;
                }
            }
        })
        .detach();
    let (ask, asked) = bounded::<Input>(COMMAND_CAPACITY);
    let uploads = wire_details::Uploads::new(ask.clone());
    let http = wire_details::spawn_worker(endpoint_rx, ask.clone(), cx);
    let initial_drafts = cache.as_ref().map(Cache::drafts).unwrap_or_default();

    let saved_prefs = cache.as_ref().and_then(Cache::prefs).unwrap_or_default();
    let prefs = wire_palette::saved_to_window_prefs(saved_prefs);
    let state = WindowState {
        bots: client.bots(),
        selected: client.selected().map(str::to_owned),
        rows: client.rows_without_steps(),
        link: client.link(),
        server: host,
        now_unix: now_unix(),
        utc_offset: utc_offset(),
        avatar_t: 0.0,
        prefs,
    };
    let (saves, pending) = unbounded::<Save>();
    let writer = cx
        .background_executor()
        .spawn(write(cache.clone(), pending));
    let (sign_out, signed_out) = bounded::<()>(1);
    let (sidebar_tx, sidebar_rx) = bounded::<BotLook>(COMMAND_CAPACITY);
    let opening = gpui_kit::open_window(window_options(), cx, {
        let ask = ask.clone();
        let pref_saves = saves.clone();
        let wire_commands = commands.clone();
        let draft_saves = saves.clone();
        let http_requests = http.requests.clone();
        let uploads = uploads.clone();
        let sidebar_tx = sidebar_tx.clone();
        move |window, cx| {
            cx.new(|cx| {
                let send = ask.clone();
                let mut view = BotWindow::new(
                    state,
                    move |draft, window, cx| dispatch(&send, Input::Submit(draft), window, cx),
                    window,
                    cx,
                );
                view.transcript().update(cx, |transcript, cx| {
                    transcript.set_time_zone(jiff::tz::TimeZone::system(), cx);
                });
                wire(&mut view, &ask, sign_out, cx);
                let save_cb = Rc::new(move |prefs| {
                    let _ = pref_saves.try_send(Save::Prefs(prefs));
                });
                wire_palette::wire_view(
                    &mut view,
                    wire_palette::WirePaletteSpec {
                        initial: saved_prefs,
                        commands: &wire_commands,
                        on_save_prefs: save_cb,
                    },
                    window,
                    cx,
                );
                view.set_drafts(initial_drafts, window, cx);
                uploads.wire(&mut view, cx);
                wire_details::wire(
                    &mut view,
                    &ask,
                    &http_requests,
                    move |drafts| {
                        let _ = draft_saves.try_send(Save::Drafts(drafts));
                    },
                    cx,
                );
                wire_sidebar::wire(&mut view, &ask, &sidebar_tx, &http_requests);
                chat_copy::wire(&mut view, ask.clone());
                view
            })
        }
    });

    cx.spawn(async move |cx| {
        let (handle, view) = opening.await?;
        cx.update(|cx| {
            let open = cx.default_global::<OpenWindows>();
            open.0.retain(|(_, view)| view.upgrade().is_some());
            open.0.push((handle, view.downgrade()));
        });
        let saved = client.saved_roster();
        let shell = cx.new(|_| Shell {
            client,
            cache,
            saves,
            writer: Some(writer),
            setup,
            commands,
            asks: ask,
            closed: false,
            awaiting: Vec::new(),
            view,
            window: handle,
            started: Instant::now(),
            saved,
            busy: false,
            stream_pending: false,
            unread: UnreadTracker::default(),
            palette: PaletteWire::default(),
            uploads,
            next_routine_poll: Duration::ZERO,
            routine_requests: http.requests,
            sidebar: SidebarWiring::default(),
        });
        run(
            &shell,
            outputs,
            asked,
            signed_out,
            http.events,
            sidebar_rx,
            cx,
        );
        Ok(handle)
    })
}

async fn write(cache: Option<Cache>, pending: Receiver<Save>) {
    while let Ok(item) = pending.recv().await {
        let Some(cache) = &cache else {
            continue;
        };
        match item {
            Save::State(roster, chats) => {
                let _ = cache.store_roster(&roster);
                for (profile, rows) in chats {
                    let _ = cache.store_chat(&profile, &rows);
                }
            }
            Save::Prefs(prefs) => {
                let _ = cache.store_prefs(prefs);
            }
            Save::Drafts(drafts) => {
                let _ = cache.store_drafts(&drafts);
            }
        }
    }
}

pub(crate) fn dispatch<T>(
    sender: &Sender<T>,
    action: T,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    if sender.try_send(action).is_ok() {
        return true;
    }
    drop(window.prompt(
        PromptLevel::Warning,
        "Hermes could not accept this action. Please try again.",
        None,
        &["OK"],
        cx,
    ));
    false
}

fn wire(
    view: &mut BotWindow,
    ask: &Sender<Input>,
    sign_out: Sender<()>,
    cx: &mut Context<BotWindow>,
) {
    let select = ask.clone();
    view.set_on_select(Rc::new(move |profile, window, cx| {
        dispatch(&select, Input::Select(profile.to_owned()), window, cx);
    }));
    let interrupt = ask.clone();
    let queue = ask.clone();
    view.set_on_queue(Rc::new(move |action, window, cx| {
        dispatch(&queue, Input::Queue(action), window, cx);
    }));
    view.set_on_interrupt(
        Rc::new(move |window, cx| {
            dispatch(&interrupt, Input::Interrupt, window, cx);
        }),
        cx,
    );
    let answer = ask.clone();
    view.set_on_answer(
        Rc::new(move |prompt_id, choice, window, cx| {
            dispatch(
                &answer,
                Input::Answer {
                    prompt_id: prompt_id.to_owned(),
                    choice: choice.to_owned(),
                },
                window,
                cx,
            )
        }),
        cx,
    );
    crate::wire_cards::wire_window(view, ask, cx);
    view.set_on_sign_out(Rc::new(move |_, _| {
        let _ = sign_out.try_send(());
    }));
    wire_chrome::wire_handlers(view, ask, cx);
}

fn run(
    shell: &Entity<Shell>,
    outputs: Receiver<Output>,
    asked: Receiver<Input>,
    signed_out: Receiver<()>,
    http_events: Receiver<HttpEvent>,
    sidebar_events: Receiver<BotLook>,
    cx: &mut AsyncApp,
) {
    let weak = shell.downgrade();
    let closed = cx.update(|cx| {
        let id = shell.read(cx).window.window_id();
        cx.on_window_closed(move |cx, window| {
            if window == id {
                let _ = weak.update(cx, |shell, _| shell.shutdown());
            }
        })
    });
    cx.spawn({
        let shell = shell.clone();
        async move |cx| {
            while let Ok(output) = outputs.recv().await {
                shell.update(cx, |shell, cx| shell.output(output, cx));
            }
        }
    })
    .detach();
    cx.spawn({
        let shell = shell.clone();
        async move |cx| {
            while let Ok(input) = asked.recv().await {
                shell.update(cx, |shell, cx| shell.input(input, cx));
            }
        }
    })
    .detach();
    cx.spawn({
        let shell = shell.downgrade();
        async move |cx| {
            if signed_out.recv().await.is_ok() {
                let _ = shell.update(cx, |shell, cx| shell.sign_out(cx));
            }
        }
    })
    .detach();
    cx.spawn({
        let shell = shell.clone();
        async move |cx| {
            while let Ok(event) = http_events.recv().await {
                shell.update(cx, |shell, cx| shell.http_event(event, cx));
            }
        }
    })
    .detach();
    cx.spawn({
        let shell = shell.downgrade();
        async move |cx| {
            while let Ok(look) = sidebar_events.recv().await {
                let _ = shell.update(cx, |shell, _| shell.sidebar.set_pending_look(look));
            }
        }
    })
    .detach();
    cx.spawn({
        let shell = shell.clone();
        async move |cx| {
            let _closed = closed;
            while let Some(frame) = shell.update(cx, |shell, cx| shell.tick(cx)) {
                cx.background_executor().timer(frame).await;
            }
        }
    })
    .detach();
}

impl Shell {
    fn output(&mut self, output: Output, cx: &mut Context<Self>) {
        match output {
            Output::Capabilities(caps) => {
                self.client.set_clarify_batch(caps.canonical_clarify_batch)
            }
            Output::State(state) => {
                if state != ConnState::Ready {
                    self.client.set_clarify_batch(false);
                }
                self.input(Input::Conn(state), cx);
            }
            Output::Event(envelope) => self.input(Input::Event(envelope), cx),
            Output::Reply { call_id, reply } => self.reply(call_id, reply, cx),
            Output::ServerRequest { id, method, params } => {
                self.input(Input::ServerRequest { id, method, params }, cx);
            }
            Output::Open | Output::Send(_) | Output::Close | Output::RetryAfter { .. } => {}
        }
    }

    fn reply(&mut self, call_id: CallId, reply: Result<Reply, RpcError>, cx: &mut Context<Self>) {
        for waiting in &mut self.awaiting {
            if waiting.call_id.is_none() {
                waiting.call_id = waiting.sent.try_recv().ok();
            }
        }
        let index = self
            .awaiting
            .iter()
            .position(|waiting| waiting.call_id == Some(call_id));
        let Some(index) = index else {
            return;
        };
        let tag = self.awaiting.remove(index).tag;
        self.input(Input::Reply { tag, reply }, cx);
    }

    fn input(&mut self, input: Input, cx: &mut Context<Self>) {
        let streaming = matches!(&input, Input::Event(frame) if matches!(frame.event,
            hermes_proto::Event::MessageDelta(_) | hermes_proto::Event::ThinkingDelta(_)));
        if let Input::Select(profile) = &input
            && let Some(rows) = self.cache.as_ref().and_then(|cache| cache.chat(profile))
        {
            self.client.restore_chat(profile, rows);
        }
        self.uploads.observe(&input);
        let mut effects = wire_chrome::step_client(&mut self.client, input);
        while !effects.is_empty() {
            let mut refused = Vec::new();
            for effect in effects {
                refused.extend(self.perform(effect));
            }
            effects = refused;
        }
        self.uploads.sync(&self.client, cx);
        crate::wire_cards::drain_server_replies(&mut self.client, &self.commands);
        for request in self.client.take_routine_edits() {
            let ticket = request.ticket;
            if self
                .routine_requests
                .try_send(wire_details::HttpRequest::EditRoutine(request))
                .is_err()
            {
                let _ = self.client.step(
                    Input::RoutineEdited {
                        ticket,
                        result: Err("Hermes is busy. Try again."),
                    },
                    now_unix(),
                );
            }
        }
        for request in self.client.take_routine_http() {
            if self
                .routine_requests
                .try_send(wire_details::HttpRequest::Routine(request.clone()))
                .is_err()
            {
                let _ = self
                    .client
                    .step(wire_details::routine_failed(request), now_unix());
            }
        }
        if !streaming {
            self.present(cx);
        } else if !self.stream_pending {
            self.stream_pending = true;
            cx.spawn(async move |shell, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(8))
                    .await;
                let _ = shell.update(cx, |shell, cx| {
                    if shell.stream_pending && !shell.closed {
                        shell.present(cx);
                    }
                });
            })
            .detach();
        }
    }

    fn perform(&mut self, effect: Effect) -> Vec<Effect> {
        let (command, call_id) = Command::send(effect.call);
        if self.commands.try_send(command).is_ok() {
            self.awaiting.push(Awaiting {
                sent: call_id,
                call_id: None,
                tag: effect.tag,
            });
            return Vec::new();
        }
        wire_chrome::step_client(
            &mut self.client,
            Input::Reply {
                tag: effect.tag,
                reply: Err(RpcError {
                    code: RPC_ERR_CLOSED,
                    message: "the connection is not accepting calls".to_owned(),
                    data: None,
                }),
            },
        )
    }

    fn present(&mut self, cx: &mut Context<Self>) {
        self.stream_pending = false;
        let bots = self.client.bots();
        let rows = self.client.rows_without_steps();
        let link = self.client.link();
        let was_busy = self.busy;
        self.busy = bots.iter().any(|bot| bot.activity != Activity::Idle);
        let selected = self.client.selected().map(str::to_owned);
        let chats = selected
            .as_deref()
            .map(|profile| self.client.chats(profile))
            .unwrap_or_default();
        let selected_chat = self.client.selected_chat().map(str::to_owned);
        self.sidebar.on_present(&self.client, &self.asks);
        let view = self.view.clone();
        let _ = cx.update_window(self.window, |_, window, cx| {
            if let Some(message) = self.client.take_model_error() {
                drop(window.prompt(PromptLevel::Warning, &message, None, &["OK"], cx));
            }
            if let Some(result) = self.client.take_chat_copy() {
                chat_copy::present(result, window, cx);
            }
            view.update(cx, |view, cx| {
                if let Some(accepted) = self.client.take_submission_result() {
                    view.finish_submission(accepted, window, cx);
                }
                view.set_bots(&bots, cx);
                view.set_selected(selected, window, cx);
                view.set_chats(&chats, cx);
                view.sync_preview(|profile| self.client.chats(profile), cx);
                view.set_selected_chat(selected_chat, window, cx);
                view.set_conversation(self.client.active_session(), self.client.inspection(), cx);
                view.set_link(link, window, cx);
                view.set_routines(self.client.routines(), cx);
                if let Some(result) = self.client.take_routine_edit_result() {
                    view.routine_edited(result, window, cx);
                }
                view.set_creation(self.client.creation(), window, cx);
                wire_chrome::present_chrome(&self.client, &mut self.unread, &rows, view, cx);
                let load = self.client.selected().zip(self.client.selected_chat()).map(
                    |(profile, session_id)| {
                        let ask = self.asks.clone();
                        let input = Input::LoadOlder {
                            profile: profile.into(),
                            session_id: session_id.into(),
                        };
                        Rc::new(move || {
                            let _ = ask.try_send(input.clone());
                        }) as Rc<dyn Fn()>
                    },
                );
                view.present_history(rows, self.client.history(), load, cx);
                view.set_branch_points(self.client.branch_points(), cx);
                view.set_queue(self.client.queue_items(), cx);
                wire_details::present(&self.client, view, cx);
                self.uploads.present(&self.client, view, cx);
            });
        });
        self.palette
            .sync(&self.client, &bots, &view, self.window, cx);
        let roster = self.client.saved_roster();
        if (was_busy && !self.busy) || roster != self.saved {
            self.saved = roster;
            self.store();
        }
    }

    fn store(&self) {
        let roster = self.saved.clone();
        let chats = roster
            .bots
            .iter()
            .filter_map(|bot| Some((bot.profile.clone(), self.client.saved_chat(&bot.profile)?)))
            .collect();
        let _ = self.saves.try_send(Save::State(roster, chats));
    }

    fn http_event(&mut self, event: HttpEvent, cx: &mut Context<Self>) {
        let view = self.view.clone();
        let _ = cx.update_window(self.window, |_, _, cx| {
            view.update(cx, |view, cx| {
                wire_details::apply_event(event, &mut self.client, view, cx);
            });
        });
    }

    fn tick(&mut self, cx: &mut Context<Self>) -> Option<Duration> {
        if self.closed {
            return None;
        }
        let elapsed = self.started.elapsed();
        if elapsed >= self.next_routine_poll {
            self.next_routine_poll = elapsed + Duration::from_secs(2);
            if self.client.routines_to_poll() {
                self.input(Input::PollRoutines, cx);
            }
        }
        let avatar_t = elapsed.as_secs_f32();
        self.view.update(cx, |view, cx| {
            view.set_clock(now_unix(), utc_offset(), avatar_t, cx);
            wire_chrome::tick_if_running(&mut self.client, self.busy, view, cx);
        });
        Some(if self.busy { ACTIVE_FRAME } else { IDLE_FRAME })
    }

    fn shutdown(&mut self) {
        self.closed = true;
        self.uploads.clear();
        self.routine_requests.close();
        self.commands.close();
        self.asks.close();
        self.saves.close();
    }

    fn sign_out(&mut self, cx: &mut Context<Self>) {
        self.shutdown();
        let cache = self.cache.take();
        let writer = self.writer.take();
        let setup = self.setup.clone();
        let window = self.window;
        cx.spawn(async move |_, cx| {
            if let Some(writer) = writer {
                writer.await;
            }
            if let Some(cache) = cache {
                let _ = cache.clear();
            }
            (setup.account.forget)();
            let asking = cx.update(|cx| ask(setup, cx));
            if asking.await.is_ok() {
                let _ = cx.update_window(window, |_, window, _| window.remove_window());
            }
        })
        .detach();
    }
}

fn restore_selected(client: &mut Client, cache: Option<&Cache>) {
    let Some(profile) = client.selected().map(str::to_owned) else {
        return;
    };
    if let Some(rows) = cache.and_then(|cache| cache.chat(&profile)) {
        client.restore_chat(&profile, rows);
    }
}

pub fn window_options() -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin: Point::default(),
            size: size(px(tokens::WINDOW_WIDTH), px(tokens::WINDOW_HEIGHT)),
        })),
        window_min_size: Some(size(
            px(tokens::WINDOW_MIN_WIDTH),
            px(tokens::WINDOW_MIN_HEIGHT),
        )),
        titlebar: Some(TitlebarOptions {
            title: Some("Hermes Bot".into()),
            appears_transparent: true,
            traffic_light_position: Some(point(
                px(tokens::TRAFFIC_LIGHT_X),
                px(tokens::TRAFFIC_LIGHT_Y),
            )),
        }),
        app_owns_titlebar_drag: true,
        ..Default::default()
    }
}

fn utc_offset() -> i64 {
    jiff::ZonedDateTime::now().offset().seconds().into()
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs() as i64)
}

#[cfg(test)]
mod tests {
    #[test]
    fn titlebar_presses_reach_the_app_instead_of_appkit() {
        assert!(super::window_options().app_owns_titlebar_drag);
    }
}
