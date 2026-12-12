use std::sync::Arc;

use hermes_proto::{
    Call, Reply, RpcError, SessionDetails, SessionRead, SessionStats, SessionTranscriptParams,
    SessionTranscriptReply,
};

use super::{Client, Link, Purpose, RowBody};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InspectTarget {
    pub profile: String,
    pub session_id: Option<String>,
}

impl InspectTarget {
    fn selected(&self, client: &Client) -> bool {
        client.link == Link::Online
            && client.selected() == Some(&self.profile)
            && client.selected_chat() == self.session_id.as_deref()
    }

    fn session(&self) -> Option<SessionRead> {
        Some(SessionRead {
            profile: self.profile.clone(),
            session_id: self.session_id.clone()?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Part {
    Info,
    Stats,
    Context,
    Agents,
    Tail,
    Transcript,
}

#[derive(Debug, Clone)]
pub struct Inspection {
    owner: InspectTarget,
    info: Option<SessionDetails>,
    stats: Option<SessionStats>,
    loading_stats: bool,
    pub profile: String,
    pub context: String,
    pub agents: Vec<(String, String, String)>,
    pub agent_status: String,
    child: String,
    tail: String,
    transcript: String,
}

impl Client {
    pub fn inspection(&self) -> Option<&Arc<Inspection>> {
        self.inspection.as_ref().filter(|s| s.owner.selected(self))
    }

    pub(super) fn clear_inspection(&mut self) {
        self.inspection = None;
        self.calls
            .retain(|_, p| !matches!(p, Purpose::Inspection(..)));
    }

    pub(super) fn inspect_session(&mut self, owner: InspectTarget) {
        if !owner.selected(self) {
            return;
        }
        self.clear_inspection();
        let mut state = Inspection::new(owner.clone());
        state.agent_status = "Loading subagents…".into();
        self.inspection = Some(Arc::new(state));
        self.describe_profile(&owner.profile);
        let Some(session) = owner.session() else {
            return;
        };
        for (part, call) in [
            (Part::Info, Call::SessionInfo(session.clone())),
            (Part::Stats, Call::SessionStats(session.clone())),
            (Part::Context, Call::ContextBreakdown(session.clone())),
            (Part::Agents, Call::SubagentList(session)),
        ] {
            self.call(Purpose::Inspection(owner.clone(), part), call);
        }
    }

    pub(super) fn describe_profile(&mut self, name: &str) {
        self.calls
            .retain(|_, p| !matches!(p, Purpose::Profile(owner) if owner == name));
        self.call(
            Purpose::Profile(name.into()),
            Call::ProfilesDescribe { name: name.into() },
        );
    }

    pub(super) fn profile_reply(&mut self, name: &str, reply: Result<Reply, RpcError>) {
        let details = match reply {
            Ok(Reply::ProfilesDescribe(p)) if p.name == name => Some(p),
            _ => None,
        };
        if let Some(bot) = self.bot_mut(name) {
            if let Some(p) = &details {
                bot.model.clone_from(&p.model.default);
                bot.provider.clone_from(&p.model.provider);
            }
            if let Some(expected) = bot.verifying_model.take()
                && (details.is_none()
                    || bot.model != expected.model
                    || bot.provider != expected.provider)
            {
                self.model_error = Some(format!(
                    "Could not verify {} on {} for {name}. Reopen Details to check the default.",
                    expected.model, expected.provider
                ));
            }
        }
        if let Some(state) = self.inspection.as_mut().filter(|s| s.owner.profile == name) {
            Arc::make_mut(state).profile =
                details.map_or_else(|| "Profile unavailable.".into(), profile);
        }
    }

    fn known_child(&self, id: &str) -> bool {
        self.inspection()
            .is_some_and(|s| s.agents.iter().any(|a| a.0 == id))
            || self.active_session().is_some_and(|session| {
                session
                    .rows()
                    .iter()
                    .any(|r| matches!(&r.body, RowBody::Subagent { id: key, .. } if key == id))
            })
    }

    pub(super) fn inspect_child(&mut self, owner: InspectTarget, id: String) {
        let Some(parent) = owner.session() else {
            return;
        };
        if !owner.selected(self) || !self.known_child(&id) {
            return;
        }
        self.calls
            .retain(|_, p| !matches!(p, Purpose::Inspection(_, Part::Tail | Part::Transcript)));
        let state = self
            .inspection
            .get_or_insert_with(|| Arc::new(Inspection::new(owner.clone())));
        let state = Arc::make_mut(state);
        state.child.clone_from(&id);
        state.tail.clear();
        state.transcript = "Loading transcript…".into();
        self.call(
            Purpose::Inspection(owner.clone(), Part::Tail),
            Call::SubagentTail {
                parent: parent.clone(),
                subagent_id: id.clone(),
            },
        );
        self.call(
            Purpose::Inspection(owner, Part::Transcript),
            Call::SessionTranscript(SessionTranscriptParams {
                profile: parent.profile,
                session_id: parent.session_id,
                subagent_id: Some(id),
                cursor: None,
                limit: Some(40),
                order: Some("latest".into()),
            }),
        );
    }

    pub(super) fn inspection_reply(
        &mut self,
        owner: InspectTarget,
        part: Part,
        result: Result<Reply, RpcError>,
    ) {
        if !owner.selected(self) {
            return;
        }
        let Some(state) = self.inspection.as_mut().filter(|s| s.owner == owner) else {
            return;
        };
        Arc::make_mut(state).apply(part, result.ok());
    }
}

impl Inspection {
    fn new(owner: InspectTarget) -> Self {
        Self {
            owner,
            info: None,
            stats: None,
            loading_stats: true,
            profile: "Loading profile…".into(),
            context: "Loading context…".into(),
            agents: Vec::new(),
            agent_status: String::new(),
            child: String::new(),
            tail: String::new(),
            transcript: String::new(),
        }
    }

    fn apply(&mut self, part: Part, reply: Option<Reply>) {
        match (part, reply) {
            (Part::Info, Some(Reply::SessionInfo(info)))
                if info.profile_name == self.owner.profile =>
            {
                self.info = Some(info)
            }
            (Part::Stats, Some(Reply::SessionStats(stats))) => {
                self.loading_stats = false;
                self.stats = Some(stats);
            }
            (Part::Context, Some(Reply::ContextBreakdown(c))) => self.context = context(c),
            (Part::Agents, Some(Reply::SubagentList(list))) => {
                self.agents = list.subagents.into_iter().map(agent).collect();
                self.agent_status.clear();
            }
            (Part::Tail | Part::Transcript, reply) => self.apply_child(part, reply),
            _ => self.failed(part),
        }
    }

    fn failed(&mut self, part: Part) {
        match part {
            Part::Context => self.context = "Context unavailable.".into(),
            Part::Agents => self.agent_status = "Subagent list unavailable.".into(),
            Part::Stats => self.loading_stats = false,
            Part::Info | Part::Tail | Part::Transcript => {}
        }
    }

    fn apply_child(&mut self, part: Part, reply: Option<Reply>) {
        match (part, reply) {
            (Part::Tail, Some(Reply::SubagentTail(t)))
                if t.subagent_id == self.child && t.available =>
            {
                let title = if t.truncated {
                    "Live tail (truncated)"
                } else {
                    "Live tail"
                };
                self.tail = format!("{title}\n{}", t.text);
            }
            (Part::Transcript, Some(Reply::SessionTranscript(page)))
                if Some(&page.session_id) == self.owner.session_id.as_ref()
                    && page.subagent_id.as_ref() == Some(&self.child)
                    && page.available == Some(true) =>
            {
                self.transcript = transcript(page)
            }
            (Part::Transcript, _) => self.transcript = "Stored transcript unavailable.".into(),
            (Part::Tail, None) => self.tail = "Live tail unavailable.".into(),
            _ => {}
        }
    }

    pub fn child_detail(&self, id: &str) -> Option<String> {
        (self.child == id).then(|| join([self.tail.clone(), self.transcript.clone()]))
    }

    pub fn usage(&self) -> String {
        let info = self.info.as_ref();
        let stats = self.stats.as_ref();
        let model = match stats.filter(|s| !s.model.is_empty()) {
            Some(s) => model_name(&s.model, &s.provider),
            None => model_name(
                info.and_then(|i| i.model.as_deref()).unwrap_or_default(),
                info.and_then(|i| i.provider.as_deref()).unwrap_or_default(),
            ),
        };
        let mut lines = vec![model];
        match (stats, info.and_then(|i| i.usage.as_ref())) {
            (Some(s), _) if s.api_calls > 0 || s.total_tokens > 0 => lines.extend(counters(s)),
            (_, Some(u)) if u.total > 0 => lines.push(tokens(u.total, u.input, u.output)),
            _ if self.loading_stats => lines.push("Loading usage…".into()),
            (Some(_), _) => lines.push("No usage yet".into()),
            _ => lines.push("Usage unavailable".into()),
        }
        join(lines)
    }
}

fn join(lines: impl IntoIterator<Item = String>) -> String {
    lines
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn model_name(model: &str, provider: &str) -> String {
    if provider.is_empty() || model.is_empty() {
        model.into()
    } else {
        format!("{model} · {provider}")
    }
}

fn tokens(total: u64, input: u64, output: u64) -> String {
    format!("{total} tokens · {input} in · {output} out")
}

fn counters(s: &SessionStats) -> Vec<String> {
    let mut lines = vec![
        tokens(s.total_tokens, s.input_tokens, s.output_tokens),
        format!(
            "{} API calls · {} compressions",
            s.api_calls, s.compression_count
        ),
        format!(
            "Cache: {} read · {} written",
            s.cache_read_tokens, s.cache_write_tokens
        ),
        format!("Reasoning: {} tokens", s.reasoning_tokens),
    ];
    if s.fallback_model.is_some() {
        lines.push("Using fallback model".into());
    }
    if let Some(tps) = s.tokens_per_s {
        lines.push(format!("{tps:.1} tokens/s"));
    }
    if let Some(seconds) = s.avg_latency_s {
        lines.push(format!("{seconds:.2}s average latency"));
    }
    lines
}

fn context(c: hermes_proto::ContextBreakdown) -> String {
    let mut lines = Vec::new();
    if c.context_max > 0 {
        let prefix = if c.context_estimated { "≈" } else { "" };
        lines.push(format!(
            "{prefix}{} of {} tokens used",
            c.context_used, c.context_max
        ));
    }
    if c.categories.is_empty() {
        lines.push("No breakdown yet".into());
    } else {
        lines.push(format!(
            "Estimated composition: {} tokens",
            c.estimated_total
        ));
        lines.extend(
            c.categories
                .into_iter()
                .map(|v| format!("{}: {}", v.label, v.tokens)),
        );
    }
    for file in c.context_files {
        let count = file
            .est_tokens
            .map(|n| format!(" · ≈{n} tokens"))
            .unwrap_or_default();
        lines.push(format!("{} · {}{count}", file.label, file.status));
    }
    join(lines)
}

fn profile(p: hermes_proto::ProfileDetails) -> String {
    let tools = p
        .toolsets
        .into_iter()
        .filter(|t| t.enabled)
        .map(|t| t.name)
        .collect::<Vec<_>>();
    let enabled = p.skills.iter().filter(|s| s.enabled).count();
    join([
        p.name,
        p.description,
        model_name(&p.model.default, &p.model.provider),
        format!("{enabled} of {} skills enabled", p.skills.len()),
        format!("Toolsets: {}", tools.join(", ")),
        p.soul,
    ])
}

fn agent(a: hermes_proto::LiveSubagent) -> (String, String, String) {
    let title = a
        .goal
        .filter(|g| !g.is_empty())
        .unwrap_or_else(|| a.subagent_id.clone());
    let detail = join([
        a.status.unwrap_or_default(),
        a.model.unwrap_or_default(),
        a.tool_count
            .map(|n| format!("{n} tools"))
            .unwrap_or_default(),
        a.last_tool.unwrap_or_default(),
    ]);
    (a.subagent_id, title, detail)
}

fn transcript(page: SessionTranscriptReply) -> String {
    let mut lines = vec![
        if page.next_cursor.is_some() {
            "Recent messages"
        } else {
            "Stored transcript"
        }
        .into(),
    ];
    for row in page.rows {
        if let Some(text) = row.text.or(row.result).or(row.context).or(row.name) {
            lines.push(format!("{}: {text}", row.role));
        }
    }
    join(lines)
}
