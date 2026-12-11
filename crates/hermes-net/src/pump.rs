use std::collections::VecDeque;
use std::time::{Duration, Instant};

use async_channel::{Receiver, Sender, bounded};
use async_io::Timer;
use async_tungstenite::WebSocketStream;
use async_tungstenite::smol::{ConnectStream, connect_async};
use async_tungstenite::tungstenite::{Error, Message};
use futures_util::{FutureExt, StreamExt as _, pin_mut, select_biased};
use hermes_proto::{Call, CallId, ConnState, Connection, Input, Json, Output, RpcError};

use crate::endpoint::Endpoint;

const TICK_INTERVAL: Duration = Duration::from_secs(1);
const REFUSED_STATUSES: [u16; 2] = [401, 403];

type WsStream = WebSocketStream<ConnectStream>;

#[derive(Debug)]
pub enum Command {
    Send {
        call: Call,
        call_id: Sender<CallId>,
    },
    ReplyServerRequest {
        id: String,
        outcome: Result<Json, RpcError>,
    },
    Reconnect,
    Shutdown,
}

impl Command {
    pub fn send(call: Call) -> (Self, Receiver<CallId>) {
        let (tx, rx) = bounded(1);
        (Self::Send { call, call_id: tx }, rx)
    }
}

pub async fn run(endpoint: Endpoint, commands: Receiver<Command>, outputs: Sender<Output>) {
    let mut pump = Pump::new(endpoint, commands, outputs);
    pump.execute().await;
}

struct Pump {
    endpoint: Endpoint,
    commands: Receiver<Command>,
    outputs: Sender<Output>,
    conn: Connection,
    started: Instant,
    ws: Option<WsStream>,
    should_open: bool,
    retry_at: Option<Instant>,
}

impl Pump {
    fn new(endpoint: Endpoint, commands: Receiver<Command>, outputs: Sender<Output>) -> Self {
        Self {
            endpoint,
            commands,
            outputs,
            conn: Connection::new(),
            started: Instant::now(),
            ws: None,
            should_open: true,
            retry_at: None,
        }
    }

    fn now_ms(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }

    async fn execute(&mut self) {
        if self
            .outputs
            .send(Output::State(ConnState::Connecting))
            .await
            .is_err()
        {
            return;
        }
        loop {
            let keep_going = if self.ws.is_some() {
                self.step_connected().await
            } else if self.should_open {
                self.step_connecting().await
            } else {
                self.step_backoff().await
            };
            if !keep_going {
                self.close_ws().await;
                return;
            }
        }
    }

    async fn step_connecting(&mut self) -> bool {
        self.should_open = false;
        let url = self.endpoint.ws_url();
        let dial = FutureExt::fuse(connect_async(url));
        pin_mut!(dial);
        loop {
            let cmd_fut = FutureExt::fuse(self.commands.recv());
            pin_mut!(cmd_fut);
            select_biased! {
                cmd = cmd_fut => {
                    if !self.handle_command(cmd).await {
                        return false;
                    }
                }
                result = dial => {
                    return match result {
                        Ok((stream, _)) => {
                            self.ws = Some(stream);
                            self.drive(Input::Opened).await
                        }
                        Err(Error::Http(response))
                            if REFUSED_STATUSES.contains(&response.status().as_u16()) =>
                        {
                            self.drive(Input::Refused).await
                        }
                        Err(_) => self.drive(Input::Closed).await,
                    };
                }
            }
        }
    }

    async fn step_connected(&mut self) -> bool {
        let mut ws = self.ws.take().expect("ws must exist when connected");
        let tick = FutureExt::fuse(Timer::after(TICK_INTERVAL));
        let cmd_fut = FutureExt::fuse(self.commands.recv());
        let ws_fut = FutureExt::fuse(ws.next());
        pin_mut!(tick, cmd_fut, ws_fut);
        enum Event {
            Cmd(Result<Command, async_channel::RecvError>),
            Ws(Option<Result<Message, Error>>),
            Tick,
        }
        let event = select_biased! {
            cmd = cmd_fut => Event::Cmd(cmd),
            msg = ws_fut => Event::Ws(msg),
            _ = tick => Event::Tick,
        };
        self.ws = Some(ws);
        match event {
            Event::Cmd(cmd) => self.handle_command(cmd).await,
            Event::Ws(msg) => self.handle_ws_message(msg).await,
            Event::Tick => self.drive(Input::Tick).await,
        }
    }

    async fn step_backoff(&mut self) -> bool {
        let deadline = self
            .retry_at
            .unwrap_or_else(|| Instant::now() + TICK_INTERVAL);
        let timer = FutureExt::fuse(Timer::at(deadline));
        let cmd_fut = FutureExt::fuse(self.commands.recv());
        pin_mut!(timer, cmd_fut);
        select_biased! {
            cmd = cmd_fut => self.handle_command(cmd).await,
            _ = timer => {
                self.retry_at = None;
                self.drive(Input::Tick).await
            }
        }
    }

    async fn handle_command(&mut self, cmd: Result<Command, async_channel::RecvError>) -> bool {
        match cmd {
            Ok(Command::Send { call, call_id }) => {
                let id = self.conn.next_call_id();
                let _ = call_id.try_send(id);
                self.drive(Input::Send { call }).await
            }
            Ok(Command::ReplyServerRequest { id, outcome }) => {
                self.drive(Input::ReplyServerRequest { id, outcome }).await
            }
            Ok(Command::Reconnect) => {
                self.retry_at = None;
                self.drive(Input::Reconnect).await
            }
            Ok(Command::Shutdown) | Err(_) => false,
        }
    }

    async fn handle_ws_message(&mut self, msg: Option<Result<Message, Error>>) -> bool {
        match msg {
            Some(Ok(Message::Text(text))) => self.drive(Input::Text(text.to_string())).await,
            Some(Ok(Message::Ping(payload))) => {
                if let Some(ws) = self.ws.as_mut()
                    && ws.send(Message::Pong(payload)).await.is_err()
                {
                    self.ws = None;
                    return self.drive(Input::Closed).await;
                }
                true
            }
            Some(Ok(Message::Pong(_) | Message::Binary(_) | Message::Frame(_))) => true,
            Some(Ok(Message::Close(_))) | Some(Err(_)) | None => {
                self.ws = None;
                self.drive(Input::Closed).await
            }
        }
    }

    async fn drive(&mut self, initial: Input) -> bool {
        let mut queue = VecDeque::new();
        queue.push_back(initial);
        while let Some(input) = queue.pop_front() {
            let outs = self.conn.step(input, self.now_ms(), fastrand::f64());
            for out in outs {
                if !self.dispatch_output(out, &mut queue).await {
                    return false;
                }
            }
        }
        true
    }

    async fn dispatch_output(&mut self, out: Output, queue: &mut VecDeque<Input>) -> bool {
        match out {
            Output::Open => {
                self.should_open = true;
                true
            }
            Output::Close => {
                self.close_ws().await;
                true
            }
            Output::Send(text) => {
                if let Some(ws) = self.ws.as_mut()
                    && ws.send(Message::Text(text.into())).await.is_err()
                {
                    self.ws = None;
                    queue.push_back(Input::Closed);
                }
                true
            }
            Output::RetryAfter { millis } => {
                self.retry_at = Some(Instant::now() + Duration::from_millis(millis));
                self.outputs
                    .send(Output::RetryAfter { millis })
                    .await
                    .is_ok()
            }
            other => self.outputs.send(other).await.is_ok(),
        }
    }

    async fn close_ws(&mut self) {
        if let Some(mut ws) = self.ws.take() {
            let _ = ws.close(None).await;
        }
    }
}
