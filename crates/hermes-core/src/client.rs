use std::collections::BTreeMap;

use hermes_proto::{
    ApprovalRespondParams, Call, ClarifyRespondParams, ConnState, CronJob, CronListParams,
    Envelope, PluginRow, ProfileRow, ProfilesCreateParams, ProfilesListReply, PromptSubmitParams,
    Reply, RpcError, SessionCreateParams, SessionEventsSinceParams, SessionEventsSinceReply,
    SessionInterruptParams, SessionResumeParams, SessionSnapshot,
};

use crate::plain::plain_text;
use crate::roster::{
    Attention, BotSummary, Creation, Link, Plugin, Routine, SavedBot, SavedRoster,
};
use crate::row::{Question, Row, RowBody, RowId};
use crate::schedule::schedule_words;
use crate::session::{Activity, Applied, Session};

const CHAT_TITLE: &str = "Bot Chat";
const SAVED_ROWS: usize = 200;
const PREVIEW_SOURCE_CHARS: usize = 400;
const CREATE_OFFLINE: &str = "Hermes is offline. Try again when it reconnects.";
const CREATE_DROPPED: &str = "The connection dropped before Hermes answered.";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Tag(pub u64);

#[derive(Debug, Clone, PartialEq)]
pub enum Input {
    Conn(ConnState),
    Event(Box<Envelope>),
    Reply {
        tag: Tag,
        reply: Result<Reply, RpcError>,
    },
    Select(String),
    Send(String),
    Answer {
        prompt_id: String,
        choice: String,
    },
    Interrupt,
    Create {
        name: String,
        description: String,
    },
    Inspect,
    Plugins,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Effect {
    pub tag: Tag,
    pub call: Call,
}

#[derive(Debug, Clone, PartialEq)]
enum Purpose {
    Profiles,
    Attach {
        profile: String,
    },
    CatchUp {
        profile: String,
    },
    Submit {
        profile: String,
        submission_id: String,
    },
    Fire,
    Create {
        name: String,
    },
    Created {
        name: String,
    },
    Routines {
        profile: String,
    },
    Plugins,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Attach {
    Detached,
    Requested,
    CatchingUp,
    Live,
}

#[derive(Debug)]
struct Chat {
    id: String,
    session: Session,
}

#[derive(Debug)]
struct Outgoing {
    submission_id: String,
    text: String,
    sent: bool,
}

#[derive(Debug)]
struct Bot {
    profile: String,
    name: String,
    description: String,
    model: String,
    is_default: bool,
    stored_session: Option<String>,
    preview: String,
    last_active_unix: Option<i64>,
    attach: Attach,
    chat: Option<Chat>,
    saved_rows: Vec<Row>,
    outbox: Vec<Outgoing>,
    unread: bool,
    routines: Option<Vec<Routine>>,
}

#[derive(Debug)]
pub struct Client {
    seed: u64,
    link: Link,
    bots: Vec<Bot>,
    selected: Option<String>,
    calls: BTreeMap<Tag, Purpose>,
    next_tag: u64,
    next_submission: u64,
    effects: Vec<Effect>,
    creation: Creation,
    plugins: Option<Vec<Plugin>>,
}

impl Client {
    pub fn new(seed: u64) -> Self {
        Self {
            seed,
            link: Link::Connecting,
            bots: Vec::new(),
            selected: None,
            calls: BTreeMap::new(),
            next_tag: 0,
            next_submission: 0,
            effects: Vec::new(),
            creation: Creation::Idle,
            plugins: None,
        }
    }

    pub fn restore(&mut self, roster: SavedRoster) {
        self.selected = roster.selected;
        self.bots = roster.bots.into_iter().map(Bot::restored).collect();
    }

    pub fn restore_chat(&mut self, profile: &str, rows: Vec<Row>) {
        if let Some(bot) = self.bot_mut(profile) {
            bot.saved_rows = rows;
        }
    }

    pub fn saved_roster(&self) -> SavedRoster {
        SavedRoster {
            selected: self.selected.clone(),
            bots: self.bots.iter().map(Bot::saved).collect(),
        }
    }

    pub fn saved_chat(&self, profile: &str) -> Option<Vec<Row>> {
        let bot = self.bots.iter().find(|bot| bot.profile == profile)?;
        let rows = bot.chat.as_ref()?.session.rows();
        let settled: Vec<Row> = rows
            .iter()
            .filter(|row| {
                !matches!(
                    row.body,
                    RowBody::Assistant {
                        streaming: true,
                        ..
                    }
                )
            })
            .cloned()
            .collect();
        let start = settled.len().saturating_sub(SAVED_ROWS);
        Some(settled[start..].to_vec())
    }

    pub fn link(&self) -> Link {
        self.link
    }

    pub fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    pub fn bots(&self) -> Vec<BotSummary> {
        self.bots.iter().map(Bot::summary).collect()
    }

    pub fn creation(&self) -> &Creation {
        &self.creation
    }

    pub fn routines(&self) -> Option<&[Routine]> {
        self.selected_bot()?.routines.as_deref()
    }

    pub fn plugins(&self) -> Option<&[Plugin]> {
        self.plugins.as_deref()
    }

    pub fn rows(&self) -> Vec<Row> {
        let Some(bot) = self.selected_bot() else {
            return Vec::new();
        };
        let mut rows = bot
            .chat
            .as_ref()
            .map_or(bot.saved_rows.as_slice(), |chat| chat.session.rows())
            .to_vec();
        let queued = bot
            .chat
            .iter()
            .flat_map(|chat| chat.session.pending())
            .map(|prompt| (prompt.input_id.clone(), prompt.text.clone()));
        let unsent = bot
            .outbox
            .iter()
            .map(|outgoing| (outgoing.submission_id.clone(), outgoing.text.clone()));
        for (offset, (submission_id, text)) in queued.chain(unsent).enumerate() {
            rows.push(Row {
                id: RowId(u64::MAX - offset as u64),
                body: RowBody::User {
                    submission_id,
                    text,
                },
            });
        }
        rows
    }

    pub fn step(&mut self, input: Input, now_unix: i64) -> Vec<Effect> {
        match input {
            Input::Conn(state) => self.conn(state),
            Input::Event(envelope) => self.event(&envelope, now_unix),
            Input::Reply { tag, reply } => self.reply(tag, reply),
            Input::Select(profile) => self.select(&profile),
            Input::Send(text) => self.send(text),
            Input::Answer { prompt_id, choice } => self.answer(&prompt_id, choice),
            Input::Interrupt => self.interrupt(),
            Input::Create { name, description } => self.create(name, description),
            Input::Inspect => self.inspect(),
            Input::Plugins => self.list_plugins(),
        }
        std::mem::take(&mut self.effects)
    }

    fn selected_bot(&self) -> Option<&Bot> {
        let profile = self.selected.as_deref()?;
        self.bots.iter().find(|bot| bot.profile == profile)
    }

    fn bot_mut(&mut self, profile: &str) -> Option<&mut Bot> {
        self.bots.iter_mut().find(|bot| bot.profile == profile)
    }

    fn call(&mut self, purpose: Purpose, call: Call) {
        self.next_tag += 1;
        let tag = Tag(self.next_tag);
        self.calls.insert(tag, purpose);
        self.effects.push(Effect { tag, call });
    }

    fn conn(&mut self, state: ConnState) {
        self.link = match (state, self.link) {
            (ConnState::Ready, _) => Link::Online,
            (ConnState::Refused, _) | (_, Link::Refused) => Link::Refused,
            (ConnState::Connecting | ConnState::Handshaking, _) => Link::Connecting,
            (ConnState::Backoff, _) => Link::Offline,
        };
        self.calls.clear();
        if let Creation::Pending { name } = &self.creation {
            self.creation = Creation::Failed {
                name: name.clone(),
                message: CREATE_DROPPED.to_owned(),
            };
        }
        for bot in &mut self.bots {
            bot.attach = Attach::Detached;
            for outgoing in &mut bot.outbox {
                outgoing.sent = false;
            }
        }
        if state == ConnState::Ready {
            self.call(Purpose::Profiles, Call::ProfilesList);
        }
    }

    fn reply(&mut self, tag: Tag, reply: Result<Reply, RpcError>) {
        let Some(purpose) = self.calls.remove(&tag) else {
            return;
        };
        match (purpose, reply) {
            (Purpose::Profiles, Ok(Reply::ProfilesList(list))) => self.profiles(list),
            (
                Purpose::Attach { profile },
                Ok(Reply::SessionResume(snapshot) | Reply::SessionCreate(snapshot)),
            ) => self.attached(&profile, &snapshot),
            (Purpose::Attach { profile }, Err(_)) => self.attach_failed(&profile),
            (Purpose::CatchUp { profile }, Ok(Reply::SessionEventsSince(replay))) => {
                self.caught_up(&profile, &replay);
            }
            (Purpose::CatchUp { profile }, Err(_)) => self.attach_failed(&profile),
            (
                Purpose::Submit {
                    profile,
                    submission_id,
                },
                Err(_),
            ) => self.submit_failed(&profile, &submission_id),
            (Purpose::Create { name }, reply) => self.created(name, reply),
            (Purpose::Created { name }, reply) => {
                if let Ok(Reply::ProfilesList(list)) = reply {
                    self.profiles(list);
                    self.select(&name);
                }
                self.creation = Creation::Idle;
            }
            (Purpose::Routines { profile }, reply) => self.routines_listed(&profile, reply),
            (Purpose::Plugins, Ok(Reply::PluginsList(list))) => {
                self.plugins = Some(list.plugins.into_iter().map(plugin).collect());
            }
            _ => {}
        }
    }

    fn profiles(&mut self, list: ProfilesListReply) {
        let mut known = std::mem::take(&mut self.bots);
        for row in list.profiles {
            let existing = known
                .iter()
                .position(|bot| bot.profile == row.name)
                .map(|index| known.remove(index));
            self.bots.push(Bot::merged(existing, row));
        }
        if self.selected_bot().is_none() {
            self.selected = self.bots.first().map(|bot| bot.profile.clone());
        }
        let profiles: Vec<String> = self.bots.iter().map(|bot| bot.profile.clone()).collect();
        for profile in profiles {
            self.attach(&profile);
        }
    }

    fn attach(&mut self, profile: &str) {
        if self.link != Link::Online {
            return;
        }
        let Some(bot) = self.bot_mut(profile) else {
            return;
        };
        if bot.attach != Attach::Detached {
            return;
        }
        let target = bot
            .chat
            .as_ref()
            .map(|chat| chat.id.clone())
            .or_else(|| bot.stored_session.clone());
        let call = match target {
            Some(session_id) => Call::SessionResume(SessionResumeParams {
                profile: profile.to_owned(),
                session_id,
                display_projection: true,
            }),
            None if bot.outbox.is_empty() => return,
            None => Call::SessionCreate(SessionCreateParams {
                profile: profile.to_owned(),
                title: CHAT_TITLE.to_owned(),
                hidden: true,
                follow_profile_config: true,
            }),
        };
        bot.attach = Attach::Requested;
        self.call(
            Purpose::Attach {
                profile: profile.to_owned(),
            },
            call,
        );
    }

    fn attached(&mut self, profile: &str, snapshot: &SessionSnapshot) {
        let Some(bot) = self.bot_mut(profile) else {
            return;
        };
        let behind = bot.chat.as_ref().and_then(|chat| {
            let same = chat.id == snapshot.session_id
                && chat.session.replay_epoch() == Some(snapshot.replay_epoch.as_str());
            same.then(|| chat.session.last_seq())
        });
        match behind {
            Some(last_seen) if last_seen < snapshot.last_sequence => {
                self.catch_up(profile, last_seen);
            }
            Some(_) => self.live(profile),
            None => {
                bot.chat = Some(Chat {
                    id: snapshot.session_id.clone(),
                    session: Session::from_snapshot(snapshot),
                });
                bot.refresh_preview();
                self.live(profile);
            }
        }
    }

    fn attach_failed(&mut self, profile: &str) {
        let Some(bot) = self.bot_mut(profile) else {
            return;
        };
        bot.attach = Attach::Detached;
        if bot.chat.take().is_some() {
            self.attach(profile);
            return;
        }
        bot.stored_session = None;
    }

    fn catch_up(&mut self, profile: &str, last_seen: u64) {
        let Some(bot) = self.bot_mut(profile) else {
            return;
        };
        let Some(chat) = &bot.chat else {
            return;
        };
        let call = Call::SessionEventsSince(SessionEventsSinceParams {
            profile: profile.to_owned(),
            session_id: chat.id.clone(),
            last_seen,
            replay_epoch: chat.session.replay_epoch().map(str::to_owned),
        });
        bot.attach = Attach::CatchingUp;
        self.call(
            Purpose::CatchUp {
                profile: profile.to_owned(),
            },
            call,
        );
    }

    fn caught_up(&mut self, profile: &str, replay: &SessionEventsSinceReply) {
        let Some(bot) = self.bot_mut(profile) else {
            return;
        };
        let Some(chat) = &mut bot.chat else {
            return;
        };
        if replay.snapshot_required {
            let id = chat.id.clone();
            bot.chat = None;
            bot.stored_session = Some(id);
            bot.attach = Attach::Detached;
            self.attach(profile);
            return;
        }
        for envelope in &replay.events {
            chat.session.apply(envelope);
        }
        bot.refresh_preview();
        self.live(profile);
    }

    fn live(&mut self, profile: &str) {
        let Some(bot) = self.bot_mut(profile) else {
            return;
        };
        let Some(chat) = &bot.chat else {
            return;
        };
        bot.attach = Attach::Live;
        bot.outbox
            .retain(|outgoing| !chat.session.has_submission(&outgoing.submission_id));
        let session_id = chat.id.clone();
        let mut submits = Vec::new();
        for outgoing in bot.outbox.iter_mut().filter(|outgoing| !outgoing.sent) {
            outgoing.sent = true;
            submits.push((outgoing.submission_id.clone(), outgoing.text.clone()));
        }
        for (submission_id, text) in submits {
            self.call(
                Purpose::Submit {
                    profile: profile.to_owned(),
                    submission_id: submission_id.clone(),
                },
                Call::PromptSubmit(PromptSubmitParams {
                    profile: profile.to_owned(),
                    session_id: session_id.clone(),
                    text,
                    submission_id,
                }),
            );
        }
    }

    fn submit_failed(&mut self, profile: &str, submission_id: &str) {
        let Some(bot) = self.bot_mut(profile) else {
            return;
        };
        for outgoing in &mut bot.outbox {
            if outgoing.submission_id == submission_id {
                outgoing.sent = false;
            }
        }
    }

    fn event(&mut self, envelope: &Envelope, now_unix: i64) {
        let Some(session_id) = envelope.session_id.as_deref() else {
            return;
        };
        let selected = self.selected.clone();
        let Some(bot) = self
            .bots
            .iter_mut()
            .find(|bot| bot.chat.as_ref().is_some_and(|chat| chat.id == session_id))
        else {
            return;
        };
        let Some(chat) = &mut bot.chat else {
            return;
        };
        if bot.attach != Attach::Live {
            return;
        }
        let profile = bot.profile.clone();
        let before = chat.session.rows().len();
        match chat.session.apply(envelope) {
            Applied::Changed => {
                bot.outbox
                    .retain(|outgoing| !chat.session.has_submission(&outgoing.submission_id));
                if chat.session.rows().len() != before {
                    bot.last_active_unix = Some(now_unix);
                    bot.unread = selected.as_deref() != Some(profile.as_str());
                }
                bot.refresh_preview();
            }
            Applied::Duplicate => {}
            Applied::Gap { last_seen } => self.catch_up(&profile, last_seen),
            Applied::EpochChanged => {
                bot.chat = None;
                bot.stored_session = Some(session_id.to_owned());
                bot.attach = Attach::Detached;
                self.attach(&profile);
            }
        }
    }

    fn select(&mut self, profile: &str) {
        let Some(bot) = self.bot_mut(profile) else {
            return;
        };
        bot.unread = false;
        self.selected = Some(profile.to_owned());
        self.attach(profile);
    }

    fn send(&mut self, text: String) {
        let Some(profile) = self.selected.clone() else {
            return;
        };
        self.next_submission += 1;
        let submission_id = format!("hb-{:016x}-{}", self.seed, self.next_submission);
        let Some(bot) = self.bot_mut(&profile) else {
            return;
        };
        bot.outbox.push(Outgoing {
            submission_id,
            text,
            sent: false,
        });
        match bot.attach {
            Attach::Live => self.live(&profile),
            Attach::Detached => self.attach(&profile),
            Attach::Requested | Attach::CatchingUp => {}
        }
    }

    fn answer(&mut self, prompt: &str, choice: String) {
        let Some(bot) = self.selected_bot() else {
            return;
        };
        let Some(chat) = &bot.chat else {
            return;
        };
        let asked = chat.session.rows().iter().find_map(|row| match &row.body {
            RowBody::Ask {
                prompt_id,
                generation,
                question,
                settled: false,
            } if prompt_id == prompt => Some((*generation, question)),
            _ => None,
        });
        let Some((execution_generation, question)) = asked else {
            return;
        };
        let call = match question {
            Question::Approval { .. } => Call::ApprovalRespond(ApprovalRespondParams {
                profile: bot.profile.clone(),
                session_id: chat.id.clone(),
                execution_generation,
                prompt_id: prompt.to_owned(),
                choice,
            }),
            Question::Clarify { .. } => Call::ClarifyRespond(ClarifyRespondParams {
                session_id: chat.id.clone(),
                execution_generation,
                prompt_id: prompt.to_owned(),
                answer: choice,
            }),
        };
        self.call(Purpose::Fire, call);
    }

    fn interrupt(&mut self) {
        let Some(bot) = self.selected_bot() else {
            return;
        };
        let Some(chat) = &bot.chat else {
            return;
        };
        let call = Call::SessionInterrupt(SessionInterruptParams {
            profile: bot.profile.clone(),
            session_id: chat.id.clone(),
            execution_generation: chat.session.generation(),
        });
        self.call(Purpose::Fire, call);
    }

    fn create(&mut self, name: String, description: String) {
        if matches!(self.creation, Creation::Pending { .. }) {
            return;
        }
        if self.link != Link::Online {
            self.creation = Creation::Failed {
                name,
                message: CREATE_OFFLINE.to_owned(),
            };
            return;
        }
        let clone_from = self
            .bots
            .iter()
            .find(|bot| bot.is_default)
            .map(|bot| bot.profile.clone());
        self.creation = Creation::Pending { name: name.clone() };
        self.call(
            Purpose::Create { name: name.clone() },
            Call::ProfilesCreate(ProfilesCreateParams {
                name,
                clone_from,
                description,
            }),
        );
    }

    fn created(&mut self, name: String, reply: Result<Reply, RpcError>) {
        match reply {
            Ok(Reply::ProfilesCreate(created)) => {
                self.call(Purpose::Created { name: created.name }, Call::ProfilesList);
            }
            Ok(_) => {}
            Err(error) => {
                self.creation = Creation::Failed {
                    name,
                    message: without_cli_hint(&error.message).to_owned(),
                };
            }
        }
    }

    fn inspect(&mut self) {
        if self.link != Link::Online {
            return;
        }
        let Some(profile) = self.selected_bot().map(|bot| bot.profile.clone()) else {
            return;
        };
        self.call(
            Purpose::Routines {
                profile: profile.clone(),
            },
            Call::CronList(CronListParams { profile }),
        );
    }

    fn routines_listed(&mut self, profile: &str, reply: Result<Reply, RpcError>) {
        let Some(bot) = self.bot_mut(profile) else {
            return;
        };
        match reply {
            Ok(Reply::CronList(list)) => {
                let jobs = list.jobs.unwrap_or_default();
                bot.routines = Some(jobs.into_iter().map(routine).collect());
            }
            _ => {
                bot.routines.get_or_insert_default();
            }
        }
    }

    fn list_plugins(&mut self) {
        if self.link != Link::Online {
            return;
        }
        self.call(Purpose::Plugins, Call::PluginsList);
    }
}

fn without_cli_hint(message: &str) -> &str {
    let Some(hint) = message.find('`') else {
        return message;
    };
    match message[..hint].rfind(". ") {
        Some(end) => &message[..=end],
        None => message,
    }
}

fn routine(job: CronJob) -> Routine {
    Routine {
        id: job.job_id,
        name: job.name,
        schedule: schedule_words(&job.schedule),
        enabled: job.enabled,
        next_run: job.next_run_at,
    }
}

fn plugin(row: PluginRow) -> Plugin {
    Plugin {
        name: row.name,
        version: row.version,
        enabled: row.enabled,
    }
}

fn preview_of(text: &str) -> String {
    let end = text
        .char_indices()
        .nth(PREVIEW_SOURCE_CHARS)
        .map_or(text.len(), |(index, _)| index);
    plain_text(&text[..end])
}

impl Bot {
    fn blank(profile: String) -> Self {
        Self {
            profile,
            name: String::new(),
            description: String::new(),
            model: String::new(),
            is_default: false,
            stored_session: None,
            preview: String::new(),
            last_active_unix: None,
            attach: Attach::Detached,
            chat: None,
            saved_rows: Vec::new(),
            outbox: Vec::new(),
            unread: false,
            routines: None,
        }
    }

    fn merged(existing: Option<Self>, row: ProfileRow) -> Self {
        let summary = row.canonical_session;
        let listed_active = summary
            .as_ref()
            .and_then(|session| session.last_active)
            .map(|seconds| seconds as i64);
        let name = if row.display_name.is_empty() {
            row.name.clone()
        } else {
            row.display_name
        };
        let known = existing.unwrap_or_else(|| Self::blank(row.name));
        let mut bot = Self {
            name,
            description: row.description,
            model: row.model.unwrap_or_default(),
            is_default: row.is_default,
            stored_session: summary
                .as_ref()
                .and_then(|session| session.resolved_id.clone().or_else(|| session.id.clone())),
            preview: summary
                .as_ref()
                .and_then(|session| session.preview.as_deref())
                .map(preview_of)
                .unwrap_or_default(),
            last_active_unix: known.last_active_unix.max(listed_active),
            ..known
        };
        bot.refresh_preview();
        bot
    }

    fn restored(saved: SavedBot) -> Self {
        Self {
            name: saved.name,
            description: saved.description,
            model: saved.model,
            stored_session: saved.stored_session,
            preview: saved.preview,
            last_active_unix: saved.last_active_unix,
            unread: saved.unread,
            ..Self::blank(saved.profile)
        }
    }

    fn saved(&self) -> SavedBot {
        SavedBot {
            profile: self.profile.clone(),
            name: self.name.clone(),
            preview: self.preview.clone(),
            last_active_unix: self.last_active_unix,
            stored_session: self.stored_session.clone(),
            unread: self.unread,
            description: self.description.clone(),
            model: self.model.clone(),
        }
    }

    fn summary(&self) -> BotSummary {
        let activity = self
            .chat
            .as_ref()
            .map_or(Activity::Idle, |chat| chat.session.activity());
        let attention = match (&activity, self.unread) {
            (Activity::Blocked, _) => Attention::NeedsAnswer,
            (_, true) => Attention::Unread,
            (_, false) => Attention::None,
        };
        BotSummary {
            profile: self.profile.clone(),
            name: self.name.clone(),
            preview: self.preview.clone(),
            last_active_unix: self.last_active_unix,
            activity,
            attention,
            pinned: false,
            section: None,
            description: self.description.clone(),
            model: self.model.clone(),
            is_default: self.is_default,
        }
    }

    fn refresh_preview(&mut self) {
        let Some(chat) = &self.chat else {
            return;
        };
        let latest = chat
            .session
            .rows()
            .iter()
            .rev()
            .find_map(|row| match &row.body {
                RowBody::Assistant { text, .. }
                | RowBody::User { text, .. }
                | RowBody::Failed { text }
                | RowBody::Routine { text, .. }
                | RowBody::Relay { text, .. } => Some(text.as_str()),
                _ => None,
            });
        if let Some(text) = latest {
            self.preview = preview_of(text);
        }
    }
}
