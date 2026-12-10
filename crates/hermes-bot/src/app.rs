use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use async_channel::{Receiver, Sender, bounded};
use gpui_kit::*;
use hermes_cache::Cache;
use hermes_core::{Activity, Client, Effect, Input, SavedRoster, Tag};
use hermes_net::{Command, Endpoint};
use hermes_proto::{CallId, ConnState, Output, Reply, RpcError};
use hermes_ui::{Appearance, BotWindow, WindowState, tokens};

const COMMAND_CAPACITY: usize = 256;
const OUTPUT_CAPACITY: usize = 1024;
const ACTIVE_FRAME: Duration = Duration::from_millis(33);
const IDLE_FRAME: Duration = Duration::from_secs(1);
const RPC_ERR_CLOSED: i64 = -32000;
const RPC_ERR_METHOD_NOT_FOUND: i64 = -32601;

pub struct Config {
    pub endpoint: Option<Endpoint>,
    pub cache_dir: PathBuf,
    pub seed: u64,
}

struct Shell {
    client: Client,
    cache: Option<Cache>,
    commands: Sender<Command>,
    awaiting: Vec<(Receiver<CallId>, Tag)>,
    view: Entity<BotWindow>,
    window: AnyWindowHandle,
    started: Instant,
    saved: SavedRoster,
    busy: bool,
}

pub fn open(config: Config, cx: &mut App) -> Task<Result<AnyWindowHandle>> {
    let cache = Cache::open(&config.cache_dir).ok();
    let mut client = Client::new(config.seed);
    if let Some(roster) = cache.as_ref().and_then(Cache::roster) {
        client.restore(roster);
    }
    restore_selected(&mut client, cache.as_ref());

    let (commands, command_queue) = bounded(COMMAND_CAPACITY);
    let (output_queue, outputs) = bounded(OUTPUT_CAPACITY);
    match config.endpoint {
        Some(endpoint) => cx
            .background_executor()
            .spawn(hermes_net::run(endpoint, command_queue, output_queue))
            .detach(),
        None => {
            client.step(Input::Conn(ConnState::Backoff), now_unix());
        }
    }

    let state = WindowState {
        bots: client.bots(),
        selected: client.selected().map(str::to_owned),
        rows: client.rows(),
        link: client.link(),
        appearance: Appearance::Light,
        now_unix: now_unix(),
        avatar_t: 0.0,
    };
    let (ask, asked) = bounded::<Input>(COMMAND_CAPACITY);
    let opening = gpui_kit::open_window(window_options(), cx, {
        let ask = ask.clone();
        move |window, cx| {
            cx.new(|cx| {
                let send = ask.clone();
                let mut view = BotWindow::new(
                    state,
                    move |text, _, _| {
                        let _ = send.try_send(Input::Send(text));
                    },
                    window,
                    cx,
                );
                let select = ask.clone();
                view.set_on_select(Rc::new(move |profile, _, _| {
                    let _ = select.try_send(Input::Select(profile.to_owned()));
                }));
                let answer = ask.clone();
                let interrupt = ask.clone();
                view.set_on_interrupt(
                    Rc::new(move |_, _| {
                        let _ = interrupt.try_send(Input::Interrupt);
                    }),
                    cx,
                );
                view.set_on_answer(
                    Rc::new(move |prompt_id, choice, _, _| {
                        let _ = answer.try_send(Input::Answer {
                            prompt_id: prompt_id.to_owned(),
                            choice: choice.to_owned(),
                        });
                    }),
                    cx,
                );
                view
            })
        }
    });

    cx.spawn(async move |cx| {
        let (handle, view) = opening.await?;
        let saved = client.saved_roster();
        let shell = cx.new(|_| Shell {
            client,
            cache,
            commands,
            awaiting: Vec::new(),
            view,
            window: handle,
            started: Instant::now(),
            saved,
            busy: false,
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
        cx.spawn(async move |cx| {
            loop {
                let frame = shell.update(cx, |shell, cx| shell.tick(cx));
                cx.background_executor().timer(frame).await;
            }
        })
        .detach();
        Ok(handle)
    })
}

impl Shell {
    fn output(&mut self, output: Output, cx: &mut Context<Self>) {
        match output {
            Output::State(state) => self.input(Input::Conn(state), cx),
            Output::Event(envelope) => self.input(Input::Event(envelope), cx),
            Output::Reply { call_id, reply } => self.reply(call_id, reply, cx),
            Output::ServerRequest { id, method, .. } => {
                let _ = self.commands.try_send(Command::ReplyServerRequest {
                    id,
                    outcome: Err(RpcError {
                        code: RPC_ERR_METHOD_NOT_FOUND,
                        message: format!("unsupported server request: {method}"),
                    }),
                });
            }
            Output::Open | Output::Send(_) | Output::Close | Output::RetryAfter { .. } => {}
        }
    }

    fn reply(&mut self, call_id: CallId, reply: Result<Reply, RpcError>, cx: &mut Context<Self>) {
        let index = self
            .awaiting
            .iter()
            .position(|(sent, _)| sent.try_recv().ok() == Some(call_id));
        let Some(index) = index else {
            return;
        };
        let (_, tag) = self.awaiting.remove(index);
        self.input(Input::Reply { tag, reply }, cx);
    }

    fn input(&mut self, input: Input, cx: &mut Context<Self>) {
        if let Input::Select(profile) = &input
            && let Some(rows) = self.cache.as_ref().and_then(|cache| cache.chat(profile))
        {
            self.client.restore_chat(profile, rows);
        }
        let mut effects = self.client.step(input, now_unix());
        while !effects.is_empty() {
            let mut refused = Vec::new();
            for effect in effects {
                refused.extend(self.perform(effect));
            }
            effects = refused;
        }
        self.present(cx);
    }

    fn perform(&mut self, effect: Effect) -> Vec<Effect> {
        let (command, call_id) = Command::send(effect.call);
        if self.commands.try_send(command).is_ok() {
            self.awaiting.push((call_id, effect.tag));
            return Vec::new();
        }
        self.client.step(
            Input::Reply {
                tag: effect.tag,
                reply: Err(RpcError {
                    code: RPC_ERR_CLOSED,
                    message: "the connection is not accepting calls".to_owned(),
                }),
            },
            now_unix(),
        )
    }

    fn present(&mut self, cx: &mut Context<Self>) {
        let bots = self.client.bots();
        let rows = self.client.rows();
        let link = self.client.link();
        let was_busy = self.busy;
        self.busy = bots.iter().any(|bot| bot.activity != Activity::Idle);
        let selected = self.client.selected().map(str::to_owned);
        let view = self.view.clone();
        let _ = cx.update_window(self.window, |_, window, cx| {
            view.update(cx, |view, cx| {
                view.set_bots(&bots, cx);
                view.set_selected(selected, window, cx);
                view.set_rows(&rows, cx);
                view.set_link(link, cx);
            });
        });
        let roster = self.client.saved_roster();
        if (was_busy && !self.busy) || roster != self.saved {
            self.saved = roster;
            self.store(cx);
        }
    }

    fn store(&self, cx: &mut Context<Self>) {
        let Some(cache) = self.cache.clone() else {
            return;
        };
        let roster = self.saved.clone();
        let chats: Vec<_> = roster
            .bots
            .iter()
            .filter_map(|bot| Some((bot.profile.clone(), self.client.saved_chat(&bot.profile)?)))
            .collect();
        cx.background_executor()
            .spawn(async move {
                let _ = cache.store_roster(&roster);
                for (profile, rows) in chats {
                    let _ = cache.store_chat(&profile, &rows);
                }
            })
            .detach();
    }

    fn tick(&mut self, cx: &mut Context<Self>) -> Duration {
        let avatar_t = self.started.elapsed().as_secs_f32();
        self.view
            .update(cx, |view, cx| view.set_clock(now_unix(), avatar_t, cx));
        if self.busy { ACTIVE_FRAME } else { IDLE_FRAME }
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
    let size = size(px(tokens::WINDOW_WIDTH), px(tokens::WINDOW_HEIGHT));
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin: Point::default(),
            size,
        })),
        titlebar: Some(TitlebarOptions {
            title: Some("Hermes".into()),
            appears_transparent: true,
            traffic_light_position: Some(point(
                px(tokens::TRAFFIC_LIGHT_X),
                px(tokens::TRAFFIC_LIGHT_Y),
            )),
        }),
        ..Default::default()
    }
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs() as i64)
}
