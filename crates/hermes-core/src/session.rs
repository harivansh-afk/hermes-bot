use std::collections::{BTreeMap, BTreeSet};

use hermes_proto::{
    ApprovalRequest, ClarifyBatchRequest, ClarifyRequest, Envelope, Event, Json, MessageComplete,
    MessageDelta, MessageReaction, OpenRequest, PendingPrompt, SecretRequest, SessionInfo,
    SessionSnapshot, SnapshotPrompt, SubagentEvent, SubagentEventKind, SudoRequest, TodoItem,
    TodoUpdated, ToolComplete, ToolStart, TranscriptRow,
};

use crate::row::{
    ActivityLine, Attachment, ChecklistItem, ChecklistStatus, ClarifyItem, MaskedKind, Question,
    Reaction, Row, RowBody, RowId, Step, SubagentStatus, ToolCall, ToolOutcome,
};
use crate::spoken::{Spoken, classify};
use crate::working::{THINKING_PHRASE, working_phrase};

const FAILED_STATUS: &str = "error";
const FAILED_DISPLAY_KIND: &str = "failed_turn";
const APPROVAL_KIND: &str = "approval";
const ACTIVITY_DWELL_MS: i64 = 800;

pub(crate) enum AnswerRoute {
    Approval,
    Clarify,
    Server(&'static str),
}

pub(crate) enum AnswerOutcome {
    Accepted(String),
    Closed,
    Retry,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Applied {
    Changed,
    Duplicate,
    Gap { last_seen: u64 },
    EpochChanged,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Activity {
    Idle,
    Thinking { status: String },
    Working { tool: String },
    Streaming,
    Blocked,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Usage {
    pub model: String,
    pub input: u64,
    pub output: u64,
    pub total: u64,
    pub context: Option<(u64, u64)>,
    pub estimated: bool,
}

#[derive(Debug, Default)]
pub struct Session {
    pub(crate) pages: crate::client::history::Pages,
    history_len: usize,
    session_id: Option<String>,
    rows: Vec<Row>,
    next_row: u64,
    next_turn: u64,
    active_turn: Option<String>,
    steps_by_turn: BTreeMap<String, Vec<Step>>,
    usage: Option<Usage>,
    subagents: BTreeMap<String, String>,
    generating: Option<String>,
    replay_epoch: Option<String>,
    last_seq: u64,
    generation: u64,
    server_requests: BTreeMap<String, Option<String>>,
    cancelled: BTreeSet<String>,
    running: bool,
    status: String,
    pending: Vec<PendingPrompt>,
    pub(crate) queue_held: bool,
    admitted: Vec<PendingPrompt>,
    inputs: BTreeSet<String>,
    submitted_attachments: BTreeMap<String, Vec<Attachment>>,
    submitted_at: BTreeMap<String, i64>,
    server_row_ids: BTreeMap<u64, RowId>,
    pending_reactions: BTreeMap<u64, Vec<MessageReaction>>,
    pub(crate) row_to_server_id: BTreeMap<RowId, u64>,
    activity_shown: Option<ActivityLine>,
    activity_pending: Option<String>,
}

impl Session {
    pub fn from_snapshot(snapshot: &SessionSnapshot) -> Self {
        let mut session = Self {
            pages: crate::client::history::Pages::new(snapshot.messages_omitted),
            session_id: Some(snapshot.session_id.clone()),
            replay_epoch: Some(snapshot.replay_epoch.clone()),
            last_seq: snapshot.last_sequence,
            generation: snapshot.execution_generation,
            ..Self::default()
        };
        let history = snapshot
            .display_messages
            .as_ref()
            .unwrap_or(&snapshot.messages);
        for row in history {
            session.history_row(row);
        }
        session.info(&SessionInfo {
            running: Some(snapshot.running),
            revision: Some(snapshot.revision),
            execution_generation: Some(snapshot.execution_generation),
            pending: Some(snapshot.pending.clone()),
            queue_held: Some(snapshot.queue_held),
            title: snapshot.info.title.clone(),
            model: snapshot.info.model.clone(),
            provider: snapshot.info.provider.clone(),
        });
        session.restore_questions(snapshot);
        let snapshot_at = snapshot.info.last_active_at.map(|ts| ts as i64);
        if let Some(todo) = &snapshot.todo_state
            && !todo.todos.is_empty()
        {
            session.todo_updated(todo, snapshot_at);
        }
        session
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    pub fn usage(&self) -> Option<&Usage> {
        self.usage.as_ref()
    }

    pub fn subagents(&self) -> &BTreeMap<String, String> {
        &self.subagents
    }

    pub fn rows_without_steps(&self) -> Vec<Row> {
        self.rows
            .iter()
            .filter(|row| !matches!(row.body, RowBody::Reasoning { .. } | RowBody::Tools { .. }))
            .cloned()
            .collect()
    }

    pub fn steps(&self, turn: &str) -> &[Step] {
        self.steps_by_turn.get(turn).map_or(&[], Vec::as_slice)
    }

    pub fn current_turn(&self) -> Option<&str> {
        self.active_turn.as_deref()
    }

    pub fn replay_epoch(&self) -> Option<&str> {
        self.replay_epoch.as_deref()
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn set_generation(&mut self, generation: u64) {
        if generation <= self.generation {
            return;
        }
        self.generation = generation;
        for row in &mut self.rows {
            if let RowBody::Ask {
                generation: asked,
                settled,
                ..
            } = &mut row.body
                && *asked < generation
            {
                *settled = true;
            }
        }
    }

    pub fn is_running(&self) -> bool {
        self.running
    }

    pub fn has_submission(&self, submission_id: &str) -> bool {
        let queued = self
            .pending
            .iter()
            .chain(&self.admitted)
            .any(|prompt| prompt.input_id == submission_id);
        queued || self.has_row_for(submission_id)
    }

    pub fn last_seq(&self) -> u64 {
        self.last_seq
    }

    pub fn pending(&self) -> &[PendingPrompt] {
        &self.pending
    }

    pub(crate) fn waiting(&self, prompt: &PendingPrompt) -> bool {
        prompt.steering
            || (prompt.status == "queued"
                && (self.running || self.queue_held || self.pending.first() != Some(prompt)))
    }

    pub fn submitted_at(&self, submission_id: &str) -> Option<i64> {
        self.submitted_at.get(submission_id).copied()
    }

    pub fn register_submission(
        &mut self,
        submission_id: String,
        attachments: Vec<Attachment>,
        at_unix: i64,
    ) {
        self.submitted_at.insert(submission_id.clone(), at_unix);
        if !attachments.is_empty() {
            self.submitted_attachments
                .insert(submission_id, attachments);
        }
    }

    pub fn server_row_id(&self, row_id: RowId) -> Option<u64> {
        self.row_to_server_id.get(&row_id).copied()
    }

    pub fn row_role(&self, row_id: RowId) -> Option<&'static str> {
        self.rows.iter().find_map(|row| {
            if row.id != row_id {
                return None;
            }
            match row.body {
                RowBody::User { .. } => Some("user"),
                RowBody::Assistant { .. } => Some("assistant"),
                _ => None,
            }
        })
    }

    pub fn activity(&self) -> Activity {
        if self
            .rows
            .iter()
            .any(|row| matches!(row.body, RowBody::Ask { settled: false, .. }))
        {
            return Activity::Blocked;
        }
        if !self.running {
            return Activity::Idle;
        }
        match self.rows.last().map(|row| &row.body) {
            Some(RowBody::Tools { calls }) => match calls.last() {
                Some(call) if call.outcome == ToolOutcome::Running => Activity::Working {
                    tool: call.name.clone(),
                },
                _ => self.thinking(),
            },
            Some(RowBody::Assistant {
                streaming: true, ..
            }) => Activity::Streaming,
            _ => self.thinking(),
        }
    }

    pub fn activity_line(&self) -> Option<ActivityLine> {
        if !self.running {
            return None;
        }
        self.activity_shown.clone().or_else(|| {
            Some(ActivityLine {
                label: self.desired_activity_label(),
                since: 0,
            })
        })
    }

    pub fn activity_line_at(&self, now_ms: i64) -> Option<ActivityLine> {
        if !self.running {
            return None;
        }
        let Some(shown) = &self.activity_shown else {
            return Some(ActivityLine {
                label: self.desired_activity_label(),
                since: now_ms,
            });
        };
        if let Some(pending) = &self.activity_pending
            && now_ms.saturating_sub(shown.since) >= ACTIVITY_DWELL_MS
        {
            return Some(ActivityLine {
                label: pending.clone(),
                since: now_ms,
            });
        }
        Some(shown.clone())
    }

    pub fn tick_activity(&mut self, now_ms: i64) {
        if !self.running {
            self.activity_shown = None;
            self.activity_pending = None;
            return;
        }
        let desired = self.desired_activity_label();
        match &self.activity_shown {
            None => {
                self.activity_shown = Some(ActivityLine {
                    label: desired,
                    since: now_ms,
                });
                self.activity_pending = None;
            }
            Some(shown) if shown.label == desired => {
                self.activity_pending = None;
            }
            Some(shown) if now_ms.saturating_sub(shown.since) >= ACTIVITY_DWELL_MS => {
                self.activity_shown = Some(ActivityLine {
                    label: desired,
                    since: now_ms,
                });
                self.activity_pending = None;
            }
            Some(_) => {
                self.activity_pending = Some(desired);
            }
        }
    }

    pub fn apply(&mut self, envelope: &Envelope) -> Applied {
        self.apply_with_time(envelope, None)
    }

    pub fn apply_at(&mut self, envelope: &Envelope, now_ms: i64) -> Applied {
        self.apply_with_time(envelope, Some(now_ms))
    }

    pub(crate) fn restore_questions(&mut self, snapshot: &SessionSnapshot) {
        self.set_generation(snapshot.execution_generation);
        let at = snapshot.info.last_active_at.map(|ts| ts as i64);
        for row in &mut self.rows {
            if let RowBody::Ask {
                prompt_id, settled, ..
            } = &mut row.body
                && !self.server_requests.contains_key(prompt_id)
                && !snapshot.prompts.iter().any(|p| p.prompt_id == *prompt_id)
            {
                *settled = true;
            }
        }
        for prompt in &snapshot.prompts {
            self.open_prompt(prompt, at);
        }
        if let Some(requests) = &snapshot.open_requests {
            self.apply_open_requests(requests, at);
        }
    }

    pub fn apply_open_requests(&mut self, requests: &[OpenRequest], at_unix: Option<i64>) {
        let missing: Vec<_> = self
            .server_requests
            .keys()
            .filter(|id| !requests.iter().any(|req| req.id == **id))
            .cloned()
            .collect();
        for id in missing {
            self.cancel_request(&id);
        }
        for req in requests {
            if self.apply_server_request(&req.id, &req.method, &req.params, at_unix) {
                self.reopen_request(&req.id);
            }
        }
    }

    pub fn apply_server_request(
        &mut self,
        id: &str,
        method: &str,
        params: &Json,
        at_unix: Option<i64>,
    ) -> bool {
        if self
            .session_id
            .as_deref()
            .is_some_and(|sid| params["session_id"].as_str() != Some(sid))
        {
            return false;
        }
        if self.cancelled.contains(id) {
            return true;
        }
        let Some(question) = parse_server_question(method, params) else {
            return false;
        };
        if self.server_requests.contains_key(id) {
            self.merge_locks(id, question);
            return true;
        }
        let queue = (method == APPROVAL_KIND)
            .then(|| params["request_id"].as_str().unwrap_or_default().to_owned());
        if let Some(key) = &queue
            && self
                .server_requests
                .values()
                .flatten()
                .any(|known| known == key)
        {
            return true;
        }
        if !self.ask(id, self.generation, question, at_unix) {
            return false;
        }
        self.server_requests.insert(id.to_owned(), queue);
        true
    }

    fn merge_locks(&mut self, id: &str, question: Question) {
        let Question::ClarifyBatch {
            questions, answers, ..
        } = question
        else {
            return;
        };
        for row in &mut self.rows {
            if let RowBody::Ask {
                prompt_id,
                question:
                    Question::ClarifyBatch {
                        questions: known,
                        answers: locked,
                        ..
                    },
                ..
            } = &mut row.body
                && prompt_id == id
                && *known == questions
            {
                locked.extend(answers);
                return;
            }
        }
    }

    fn is_server_request(&self, id: &str) -> bool {
        self.server_requests.contains_key(id)
    }

    fn cancel_request(&mut self, id: &str) {
        self.cancelled.insert(id.to_owned());
        if self.server_requests.remove(id).is_some() {
            self.settled(id);
        }
    }

    pub(crate) fn reopen_request(&mut self, id: &str) {
        if !self.is_server_request(id) {
            return;
        }
        for row in &mut self.rows {
            if let RowBody::Ask {
                prompt_id,
                generation,
                settled,
                attempt,
                ..
            } = &mut row.body
                && prompt_id == id
                && *generation == self.generation
                && *settled
            {
                *attempt += 1;
                *settled = false;
            }
        }
    }

    fn question(&mut self, id: &str) -> Option<&mut RowBody> {
        self.rows.iter_mut().map(|row| &mut row.body).find(|body| {
            matches!(body, RowBody::Ask { prompt_id, generation, .. }
                if prompt_id == id && *generation == self.generation)
        })
    }

    pub(crate) fn open_question(&mut self, id: &str) -> Option<&mut RowBody> {
        self.question(id)
            .filter(|body| matches!(body, RowBody::Ask { settled: false, .. }))
    }

    pub(crate) fn answer(&mut self, prompt: &str, choice: &str) -> Option<AnswerRoute> {
        let server = self.is_server_request(prompt);
        let RowBody::Ask {
            question,
            answer,
            settled,
            ..
        } = self.open_question(prompt)?
        else {
            return None;
        };
        let route = match question {
            Question::Approval { choices, .. } => {
                if !choices.iter().any(|c| c == choice) {
                    return None;
                }
                if server {
                    AnswerRoute::Server("choice")
                } else {
                    AnswerRoute::Approval
                }
            }
            Question::Clarify { .. } => AnswerRoute::Clarify,
            Question::Masked { .. } => AnswerRoute::Server("value"),
            Question::ClarifyBatch { .. } => return None,
        };
        if server && !matches!(question, Question::Masked { .. }) {
            *answer = Some(choice.to_owned());
        }
        *settled = server;
        Some(route)
    }

    pub(crate) fn settle_batch(
        &mut self,
        prompt: &str,
        chosen: &mut BTreeMap<String, Option<String>>,
    ) -> bool {
        let Some(RowBody::Ask {
            question: Question::ClarifyBatch {
                questions, answers, ..
            },
            settled,
            ..
        }) = self.open_question(prompt)
        else {
            return false;
        };
        if !chosen.is_empty() {
            if chosen
                .keys()
                .any(|key| !questions.iter().any(|q| q.qid == *key))
            {
                return false;
            }
            answers.extend(std::mem::take(chosen));
            if answers.len() != questions.len() {
                return false;
            }
            chosen.clone_from(answers);
        }
        *settled = true;
        true
    }

    pub(crate) fn apply_reactions(&mut self, server_id: u64, reactions: &[MessageReaction]) {
        if let Some(&row_id) = self.server_row_ids.get(&server_id) {
            self.set_reactions(row_id, reactions);
        } else if self.running {
            self.pending_reactions.insert(server_id, reactions.to_vec());
        }
    }

    fn set_reactions(&mut self, row_id: RowId, reactions: &[MessageReaction]) {
        if let Some(row) = self.rows.iter_mut().find(|row| row.id == row_id) {
            row.reactions = reactions
                .iter()
                .map(|r| Reaction {
                    emoji: r.emoji.clone(),
                    author: r.author.clone(),
                })
                .collect();
        }
    }

    fn apply_with_time(&mut self, envelope: &Envelope, now_ms: Option<i64>) -> Applied {
        if let Some(order) = self.order(envelope) {
            return order;
        }
        if matches!(
            envelope.event,
            Event::SessionUsage(_) | Event::MessageInterim(_) | Event::ToolGenerating(_)
        ) && envelope
            .execution_generation
            .is_some_and(|g| g < self.generation)
        {
            return Applied::Duplicate;
        }
        let at_unix = now_ms.map(|ms| ms / 1000);
        self.dispatch_event(envelope, at_unix);
        if let Some(ms) = now_ms {
            self.tick_activity(ms);
        } else if !self.running {
            self.activity_shown = None;
            self.activity_pending = None;
        }
        Applied::Changed
    }

    fn dispatch_event(&mut self, envelope: &Envelope, at_unix: Option<i64>) {
        match &envelope.event {
            Event::SessionInfo(info) => self.info(info),
            Event::SessionUsage(update) => {
                if let Some(tokens) = &update.usage {
                    self.usage = (tokens.total > 0).then(|| Usage {
                        model: tokens.model.clone(),
                        input: tokens.input,
                        output: tokens.output,
                        total: tokens.total,
                        context: update
                            .context_tokens
                            .zip(update.context_length.filter(|&n| n > 0)),
                        estimated: tokens.context_estimated.unwrap_or(false),
                    });
                }
            }
            Event::MessageInterim(interim) => self.interim(
                &interim.turn_id,
                interim.segment,
                &interim.text,
                interim.already_streamed,
                at_unix,
            ),
            Event::ThinkingDelta(delta) => self.status.clone_from(&delta.text),
            Event::MessageStart(start) => {
                self.turn_started(&start.turn_id, envelope.admission_id.as_deref(), at_unix);
            }
            Event::ToolGenerating(tool) => self.generating = Some(tool.name.clone()),
            Event::ToolStart(start) => self.tool_started(start, at_unix),
            Event::ToolComplete(complete) => self.tool_completed(complete),
            Event::MessageDelta(delta) => self.delta(delta, at_unix),
            Event::MessageComplete(complete) => self.completed(complete, at_unix),
            Event::QueueCancelled(id) => {
                self.admitted.retain(|prompt| prompt.admission_id != *id);
                self.pending.retain(|prompt| prompt.admission_id != *id);
            }
            Event::ApprovalRequest(request) => self.approval(request, at_unix),
            Event::ClarifyRequest(request) => self.clarify(request, at_unix),
            Event::ApprovalSettled(settled) | Event::ClarifySettled(settled) => {
                self.finish_answer(
                    &settled.prompt_id,
                    settled.execution_generation,
                    AnswerOutcome::Closed,
                );
            }
            Event::RequestCancel(cancel) => self.cancel_request(&cancel.id),
            Event::TodoUpdated(todo) => self.todo_updated(todo, at_unix),
            Event::Subagent(sub) => self.subagent_updated(sub, at_unix),
            Event::MessageReaction(ev) => self.apply_reactions(ev.row_id, &ev.reactions),
            Event::GatewayReady(_)
            | Event::SessionUpdated(_)
            | Event::SessionTitle(_)
            | Event::AgentStep(_)
            | Event::CronChanged
            | Event::SkillsChanged
            | Event::SessionReclaimed(_)
            | Event::SessionReplayGap(_)
            | Event::SessionsChanged(_)
            | Event::AgentPrint(_)
            | Event::StatusUpdate(_)
            | Event::Error(_)
            | Event::Unknown(_) => {}
        }
    }

    fn desired_activity_label(&self) -> String {
        let steps = self.current_turn().map_or(&[][..], |turn| self.steps(turn));
        let running_tool = steps.iter().rev().find_map(|step| match step {
            Step::Tool(call) if call.outcome == ToolOutcome::Running => Some(call.name.as_str()),
            _ => None,
        });
        if let Some(tool) = running_tool {
            return working_phrase(tool);
        }
        match self.generating.as_deref() {
            Some("terminal") => "Preparing a command".into(),
            Some(tool) => format!("Preparing {}", tool.replace(['_', '-'], " ")),
            None => THINKING_PHRASE.to_owned(),
        }
    }

    fn order(&mut self, envelope: &Envelope) -> Option<Applied> {
        let (Some(seq), Some(epoch)) = (envelope.seq, envelope.replay_epoch.as_deref()) else {
            return None;
        };
        if self
            .replay_epoch
            .as_deref()
            .is_some_and(|known| known != epoch)
        {
            return Some(Applied::EpochChanged);
        }
        if seq <= self.last_seq {
            return Some(Applied::Duplicate);
        }
        if seq > self.last_seq + 1 {
            return Some(Applied::Gap {
                last_seen: self.last_seq,
            });
        }
        self.replay_epoch = Some(epoch.to_owned());
        self.last_seq = seq;
        if let Some(generation) = envelope.execution_generation {
            self.set_generation(generation);
        }
        None
    }

    pub(crate) fn prepend_history(&mut self, rows: &[TranscriptRow], reset: bool) {
        if reset {
            self.clear_history();
        }
        let mut page = Self {
            next_row: self.next_row,
            next_turn: self.next_turn,
            ..Self::default()
        };
        for row in rows {
            if row
                .row_id
                .is_some_and(|id| self.server_row_ids.contains_key(&id))
                || row
                    .row_id
                    .is_some_and(|id| page.server_row_ids.contains_key(&id))
            {
                continue;
            }
            if row.role == "user"
                && row
                    .display_metadata
                    .as_ref()
                    .and_then(|meta| meta["submission_id"].as_str())
                    .is_some_and(|id| self.inputs.contains(id))
            {
                break;
            }
            page.history_row(row);
        }
        self.next_row = page.next_row;
        self.next_turn = page.next_turn;
        self.active_turn = self.active_turn.take().or(page.active_turn);
        self.steps_by_turn.extend(page.steps_by_turn);
        self.inputs.extend(page.inputs);
        self.server_row_ids.extend(page.server_row_ids);
        self.row_to_server_id.extend(page.row_to_server_id);
        self.history_len += page.rows.len();
        self.rows.splice(..0, page.rows);
    }

    fn clear_history(&mut self) {
        for row in self.rows.drain(..std::mem::take(&mut self.history_len)) {
            if let Some(id) = self.row_to_server_id.remove(&row.id) {
                self.server_row_ids.remove(&id);
            }
            match row.body {
                RowBody::User { submission_id, .. } => {
                    self.inputs.remove(&submission_id);
                }
                RowBody::Assistant { turn_id, .. } => {
                    self.steps_by_turn.remove(&turn_id);
                    if self.active_turn.as_ref() == Some(&turn_id) {
                        self.active_turn = None;
                    }
                }
                _ => {}
            }
        }
    }

    fn history_row(&mut self, row: &TranscriptRow) {
        let at_unix = row.timestamp.map(|ts| ts as i64);
        let text = row.text.clone().unwrap_or_default();
        match row.role.as_str() {
            "user" => {
                let submission_id = row
                    .display_metadata
                    .as_ref()
                    .and_then(|meta| meta["submission_id"].as_str())
                    .unwrap_or_default()
                    .to_owned();
                self.active_turn = Some(self.alloc_turn_id());
                let (clean_text, parsed_attachments) = extract_user_attachments(&text);
                let row_id = self.said(
                    submission_id,
                    clean_text,
                    row.display_kind.as_deref(),
                    parsed_attachments,
                    at_unix,
                );
                self.hydrate_row_meta(row_id, row);
            }
            "tool" => self.history_tool(row, at_unix),
            "assistant" if row.display_kind.as_deref() == Some(FAILED_DISPLAY_KIND) => {
                let row_id = self.push(RowBody::Failed { text }, at_unix);
                self.hydrate_row_meta(Some(row_id), row);
            }
            "assistant" if !text.is_empty() => {
                let turn_id = self.ensure_turn_id();
                if let Some(reasoning) = row.reasoning.as_ref().filter(|r| !r.is_empty()) {
                    self.record_step(
                        &turn_id,
                        Step::Reasoning {
                            text: reasoning.clone(),
                        },
                    );
                    self.push(
                        RowBody::Reasoning {
                            text: reasoning.clone(),
                        },
                        at_unix,
                    );
                }
                let row_id = self.push(
                    RowBody::Assistant {
                        turn_id,
                        segment: 0,
                        text,
                        streaming: false,
                    },
                    at_unix,
                );
                self.hydrate_row_meta(Some(row_id), row);
            }
            _ => {}
        }
    }

    fn hydrate_row_meta(&mut self, row_id: Option<RowId>, row: &TranscriptRow) {
        let Some(row_id) = row_id else {
            return;
        };
        if let Some(server_id) = row.row_id {
            self.bind_server_row_id(server_id, row_id);
        }
        if let Some(items) = row.reactions.as_deref() {
            self.set_reactions(row_id, items);
        }
    }

    fn history_tool(&mut self, row: &TranscriptRow, at_unix: Option<i64>) {
        self.record_tool(
            ToolCall {
                call_id: String::new(),
                name: row.name.clone().unwrap_or_default(),
                context: row.context.clone().unwrap_or_default(),
                outcome: ToolOutcome::Succeeded { seconds: 0.0 },
            },
            at_unix,
        );
        if row.name.as_deref() == Some("clarify")
            && let Some(result) = row
                .result
                .as_deref()
                .and_then(hermes_proto::BatchResult::decode)
        {
            self.push(
                RowBody::Ask {
                    prompt_id: String::new(),
                    generation: self.generation,
                    attempt: 0,
                    question: batch_result(result),
                    settled: true,
                    answer: None,
                },
                at_unix,
            );
        }
    }

    fn open_prompt(&mut self, prompt: &SnapshotPrompt, at_unix: Option<i64>) {
        let question = if prompt.kind == APPROVAL_KIND {
            Question::Approval {
                command: prompt.command.clone().unwrap_or_default(),
                description: prompt.description.clone().unwrap_or_default(),
                choices: prompt.choices.clone(),
            }
        } else {
            Question::Clarify {
                question: prompt.question.clone().unwrap_or_default(),
                choices: prompt.choices.clone(),
                multi_select: prompt.multi_select.unwrap_or_default(),
            }
        };
        self.ask(
            &prompt.prompt_id,
            prompt.execution_generation,
            question,
            at_unix,
        );
    }

    fn thinking(&self) -> Activity {
        Activity::Thinking {
            status: self.status.clone(),
        }
    }

    fn info(&mut self, info: &SessionInfo) {
        if let Some(held) = info.queue_held {
            self.queue_held = held;
        }
        if let (Some(model), Some(usage)) = (&info.model, &self.usage)
            && model != &usage.model
        {
            self.usage = None;
        }
        if let Some(running) = info.running {
            self.running = running;
        }
        if let Some(generation) = info.execution_generation {
            self.set_generation(generation);
        }
        let Some(pending) = &info.pending else {
            return;
        };
        for prompt in pending {
            if !self.knows(prompt) {
                self.admitted.push(prompt.clone());
            }
        }
        self.pending = pending
            .iter()
            .filter(|prompt| !self.has_row_for(&prompt.input_id))
            .cloned()
            .collect();
    }

    fn knows(&self, prompt: &PendingPrompt) -> bool {
        let admitted = self
            .admitted
            .iter()
            .any(|known| known.admission_id == prompt.admission_id);
        admitted || self.has_row_for(&prompt.input_id)
    }

    fn has_row_for(&self, input_id: &str) -> bool {
        self.inputs.contains(input_id)
    }

    fn said(
        &mut self,
        submission_id: String,
        text: String,
        display_kind: Option<&str>,
        mut attachments: Vec<Attachment>,
        at_unix: Option<i64>,
    ) -> Option<RowId> {
        if attachments.is_empty()
            && !submission_id.is_empty()
            && let Some(registered) = self.submitted_attachments.get(&submission_id)
        {
            attachments = registered.clone();
        }
        let body = match classify(&text, display_kind) {
            Spoken::Words => Some(RowBody::User {
                submission_id: submission_id.clone(),
                text,
                attachments,
            }),
            Spoken::Routine { name, text } => Some(RowBody::Routine { name, text }),
            Spoken::Relay { from, text } => Some(RowBody::Relay { from, text }),
            Spoken::Plumbing => None,
        };
        if !submission_id.is_empty() {
            self.inputs.insert(submission_id);
        }
        body.map(|body| self.push(body, at_unix))
    }

    fn turn_started(&mut self, turn_id: &str, admission_id: Option<&str>, at_unix: Option<i64>) {
        self.generating = None;
        self.active_turn = Some(if turn_id.is_empty() {
            self.alloc_turn_id()
        } else {
            turn_id.to_owned()
        });
        let Some(index) = self
            .admitted
            .iter()
            .position(|prompt| Some(prompt.admission_id.as_str()) == admission_id)
        else {
            return;
        };
        let prompt = self.admitted.remove(index);
        self.pending
            .retain(|queued| queued.admission_id != prompt.admission_id);
        self.said(prompt.input_id, prompt.text, None, Vec::new(), at_unix);
    }

    fn approval(&mut self, request: &ApprovalRequest, at_unix: Option<i64>) {
        self.ask(
            &request.prompt_id,
            request.execution_generation,
            Question::Approval {
                command: request.command.clone(),
                description: request.description.clone(),
                choices: request.choices.clone(),
            },
            at_unix,
        );
    }

    fn clarify(&mut self, request: &ClarifyRequest, at_unix: Option<i64>) {
        self.ask(
            &request.prompt_id,
            request.execution_generation,
            Question::Clarify {
                question: request.question.clone(),
                choices: request.choices.clone(),
                multi_select: request.multi_select,
            },
            at_unix,
        );
    }

    fn ask(&mut self, id: &str, generation: u64, question: Question, at_unix: Option<i64>) -> bool {
        if id.trim().is_empty()
            || generation != self.generation
            || self
                .rows
                .iter()
                .any(|row| matches!(&row.body, RowBody::Ask { prompt_id, .. } if prompt_id == id))
        {
            return false;
        }
        self.push(
            RowBody::Ask {
                prompt_id: id.to_owned(),
                attempt: 0,
                generation,
                question,
                settled: false,
                answer: None,
            },
            at_unix,
        );
        true
    }

    pub(crate) fn finish_answer(&mut self, id: &str, generation: u64, outcome: AnswerOutcome) {
        if self.generation != generation || self.is_server_request(id) {
            return;
        }
        let Some(RowBody::Ask {
            answer,
            settled,
            attempt,
            ..
        }) = self.question(id)
        else {
            return;
        };
        match outcome {
            AnswerOutcome::Accepted(choice) => {
                *answer = Some(choice);
                *settled = true;
            }
            AnswerOutcome::Closed => *settled = true,
            AnswerOutcome::Retry if !*settled => *attempt += 1,
            AnswerOutcome::Retry => {}
        }
    }

    fn settled(&mut self, prompt: &str) {
        for row in &mut self.rows {
            if let RowBody::Ask {
                prompt_id, settled, ..
            } = &mut row.body
                && prompt_id == prompt
            {
                *settled = true;
            }
        }
    }

    fn todo_updated(&mut self, todo: &TodoUpdated, at_unix: Option<i64>) {
        let items: Vec<ChecklistItem> = todo.todos.iter().map(checklist_item).collect();
        if let Some(RowBody::Checklist {
            revision,
            items: existing,
        }) = self
            .rows
            .iter_mut()
            .rev()
            .find_map(|row| match &mut row.body {
                RowBody::Checklist { .. } => Some(&mut row.body),
                _ => None,
            })
        {
            if todo.revision >= *revision {
                *revision = todo.revision;
                *existing = items;
            }
            return;
        }
        self.push(
            RowBody::Checklist {
                revision: todo.revision,
                items,
            },
            at_unix,
        );
    }

    fn subagent_updated(&mut self, sub: &SubagentEvent, at_unix: Option<i64>) {
        let id = sub
            .subagent_id
            .clone()
            .or_else(|| sub.child_session_id.clone())
            .or_else(|| sub.delegation_id.clone())
            .unwrap_or_else(|| sub.goal.clone());
        let status = map_subagent_status(sub.kind, sub.status.as_deref());
        let existing = self
            .rows
            .iter_mut()
            .rev()
            .find_map(|row| match &mut row.body {
                RowBody::Subagent {
                    id: row_id,
                    title,
                    status: row_status,
                } if *row_id == id => Some((title, row_status)),
                _ => None,
            });
        if let Some((title, row_status)) = existing {
            if matches!(
                row_status,
                SubagentStatus::Completed | SubagentStatus::Failed
            ) {
                return;
            }
            if !sub.goal.is_empty() {
                title.clone_from(&sub.goal);
            }
            *row_status = status;
        } else {
            self.push(
                RowBody::Subagent {
                    id: id.clone(),
                    title: sub.goal.clone(),
                    status,
                },
                at_unix,
            );
        }
        let detail = subagent_detail(sub);
        if !detail.is_empty() {
            self.subagents.insert(id, detail);
        }
    }

    fn tool_started(&mut self, start: &ToolStart, at_unix: Option<i64>) {
        self.generating = None;
        self.record_tool(
            ToolCall {
                call_id: start.tool_call_id.clone(),
                name: start.name.clone(),
                context: start.context.clone(),
                outcome: ToolOutcome::Running,
            },
            at_unix,
        );
    }

    fn record_tool(&mut self, call: ToolCall, at_unix: Option<i64>) {
        let turn_id = self.ensure_turn_id();
        self.record_step(&turn_id, Step::Tool(call.clone()));
        if let Some(RowBody::Tools { calls }) = self.rows.last_mut().map(|row| &mut row.body) {
            calls.push(call);
            return;
        }
        self.push(RowBody::Tools { calls: vec![call] }, at_unix);
    }

    fn tool_completed(&mut self, complete: &ToolComplete) {
        if complete.name == "clarify"
            && let Some(result) = hermes_proto::BatchResult::decode(&complete.result)
        {
            self.finish_batch(&complete.tool_call_id, result);
        }
        let outcome = if complete.is_error {
            ToolOutcome::Failed {
                seconds: complete.duration_s,
            }
        } else {
            ToolOutcome::Succeeded {
                seconds: complete.duration_s,
            }
        };
        let call = self
            .rows
            .iter_mut()
            .rev()
            .find_map(|row| match &mut row.body {
                RowBody::Tools { calls } => calls
                    .iter_mut()
                    .find(|call| call.call_id == complete.tool_call_id),
                _ => None,
            });
        if let Some(call) = call {
            call.outcome = outcome;
        }
        for steps in self.steps_by_turn.values_mut() {
            for step in steps {
                if let Step::Tool(call) = step
                    && call.call_id == complete.tool_call_id
                {
                    call.outcome = outcome;
                }
            }
        }
    }

    fn finish_batch(&mut self, call_id: &str, result: hermes_proto::BatchResult) {
        let Some(start) = self.rows.iter().rposition(|row| {
            matches!(&row.body,
            RowBody::Tools { calls } if calls.iter().any(|call| call.call_id == call_id))
        }) else {
            return;
        };
        for row in &mut self.rows[start + 1..] {
            let RowBody::Ask {
                question, settled, ..
            } = &mut row.body
            else {
                continue;
            };
            let Question::ClarifyBatch {
                questions,
                outcome: None,
                ..
            } = question
            else {
                continue;
            };
            if questions
                .iter()
                .map(|q| &q.question)
                .eq(result.responses.iter().map(|r| &r.question))
            {
                *question = batch_result(result);
                *settled = true;
                break;
            }
        }
    }

    fn delta(&mut self, delta: &MessageDelta, at_unix: Option<i64>) {
        if self.active_turn.is_none() && !delta.turn_id.is_empty() {
            self.active_turn = Some(delta.turn_id.clone());
        }
        let open = self.rows.last_mut().and_then(|row| match &mut row.body {
            RowBody::Assistant {
                turn_id,
                segment,
                text,
                streaming: true,
            } if *turn_id == delta.turn_id && *segment == delta.segment => Some(text),
            _ => None,
        });
        if let Some(text) = open {
            text.push_str(&delta.text);
            return;
        }
        self.push(
            RowBody::Assistant {
                turn_id: delta.turn_id.clone(),
                segment: delta.segment,
                text: delta.text.clone(),
                streaming: true,
            },
            at_unix,
        );
    }

    fn interim(
        &mut self,
        turn: &str,
        segment: u64,
        text: &str,
        already_streamed: bool,
        at_unix: Option<i64>,
    ) {
        if self.current_turn() != Some(turn) {
            return;
        }
        for row in self.rows.iter_mut().rev() {
            if let RowBody::Assistant {
                turn_id,
                segment: index,
                streaming,
                ..
            } = &mut row.body
                && turn_id == turn
                && *index == segment
            {
                *streaming = false;
                return;
            }
        }
        if !already_streamed && !text.is_empty() {
            self.push(
                RowBody::Assistant {
                    turn_id: turn.to_owned(),
                    segment,
                    text: text.to_owned(),
                    streaming: false,
                },
                at_unix,
            );
        }
    }

    fn bind_turn(&mut self, turn: &hermes_proto::PersistedTurn, assistant: Option<usize>) {
        if let (Some(id), Some(submission)) = (turn.user_row_id, &turn.submission_id)
            && !submission.is_empty()
            && let Some(row) = self.rows.iter().rev().find(|row| {
                matches!(&row.body, RowBody::User { submission_id, .. } if submission_id == submission)
            })
        {
            self.bind_server_row_id(id, row.id);
        }
        if let (Some(id), Some(index)) = (turn.final_assistant_row_id, assistant) {
            self.bind_server_row_id(id, self.rows[index].id);
        }
    }

    fn completed(&mut self, complete: &MessageComplete, at_unix: Option<i64>) {
        self.generating = None;
        let assistant = self.rows.iter().rposition(is_streaming);
        if let Some(turn) = &complete.persisted_turn {
            self.bind_turn(turn, assistant);
        }
        self.pending_reactions.clear();
        if complete.status == FAILED_STATUS {
            self.rows.retain(|row| !is_streaming(row));
            self.push(
                RowBody::Failed {
                    text: complete.text.clone(),
                },
                at_unix,
            );
            return;
        }
        let Some(index) = assistant else {
            return;
        };
        let mut completed_turn = String::new();
        if let RowBody::Assistant {
            turn_id,
            text,
            streaming,
            ..
        } = &mut self.rows[index].body
        {
            text.clone_from(&complete.text);
            *streaming = false;
            completed_turn.clone_from(turn_id);
        }
        if let Some(reasoning) = complete.reasoning.clone().filter(|text| !text.is_empty()) {
            let turn = if completed_turn.is_empty() {
                self.ensure_turn_id()
            } else {
                completed_turn
            };
            self.record_step(
                &turn,
                Step::Reasoning {
                    text: reasoning.clone(),
                },
            );
            let id = self.next_id();
            let row_time = self.rows[index].at_unix.or(at_unix);
            self.rows.insert(
                index,
                Row {
                    id,
                    at_unix: row_time,
                    reactions: Vec::new(),
                    body: RowBody::Reasoning { text: reasoning },
                },
            );
        }
    }

    fn record_step(&mut self, turn_id: &str, step: Step) {
        self.steps_by_turn
            .entry(turn_id.to_owned())
            .or_default()
            .push(step);
    }

    fn ensure_turn_id(&mut self) -> String {
        if let Some(turn) = &self.active_turn {
            return turn.clone();
        }
        let turn = self.alloc_turn_id();
        self.active_turn = Some(turn.clone());
        turn
    }

    fn alloc_turn_id(&mut self) -> String {
        self.next_turn += 1;
        format!("turn-{}", self.next_turn)
    }

    fn bind_server_row_id(&mut self, server_id: u64, row_id: RowId) {
        self.server_row_ids.insert(server_id, row_id);
        self.row_to_server_id.insert(row_id, server_id);
        if let Some(reactions) = self.pending_reactions.remove(&server_id) {
            self.set_reactions(row_id, &reactions);
        }
    }

    fn push(&mut self, body: RowBody, at_unix: Option<i64>) -> RowId {
        let id = self.next_id();
        self.rows.push(Row {
            id,
            at_unix,
            reactions: Vec::new(),
            body,
        });
        id
    }

    fn next_id(&mut self) -> RowId {
        self.next_row += 1;
        RowId(self.next_row)
    }
}

fn is_streaming(row: &Row) -> bool {
    matches!(
        row.body,
        RowBody::Assistant {
            streaming: true,
            ..
        }
    )
}

fn parse_server_question(method: &str, params: &Json) -> Option<Question> {
    match method {
        APPROVAL_KIND => server_approval(params),
        "clarify" => server_batch(params),
        "secret" => {
            let req: SecretRequest = serde::Deserialize::deserialize(params).ok()?;
            Some(Question::Masked {
                kind: MaskedKind::Secret,
                label: req.env_var,
                detail: req.prompt,
            })
        }
        "sudo" => {
            let req: SudoRequest = serde::Deserialize::deserialize(params).ok()?;
            Some(Question::Masked {
                kind: MaskedKind::Sudo,
                label: "sudo".to_owned(),
                detail: req.command,
            })
        }
        _ => None,
    }
}

fn decode_batch(params: &Json) -> Option<ClarifyBatchRequest> {
    let mut params = params.clone();
    for item in params.get_mut("questions")?.as_array_mut()? {
        if item["choices"].is_null() {
            item.as_object_mut()?.remove("choices");
        }
    }
    if params["answers"].is_null() {
        params.as_object_mut()?.remove("answers");
    }
    serde::Deserialize::deserialize(params).ok()
}

fn server_batch(params: &Json) -> Option<Question> {
    let req = decode_batch(params)?;
    let mut ids = BTreeSet::new();
    if req.questions.is_empty()
        || req
            .questions
            .iter()
            .any(|q| q.qid.trim().is_empty() || q.question.trim().is_empty() || !ids.insert(&q.qid))
        || req.answers.keys().any(|id| !ids.contains(id))
    {
        return None;
    }
    let questions = req
        .questions
        .into_iter()
        .map(|q| ClarifyItem {
            qid: q.qid,
            question: q.question,
            choices: q.choices,
            multi_select: q.multi_select,
        })
        .collect();
    Some(Question::ClarifyBatch {
        questions,
        outcome: None,
        answers: req.answers,
    })
}

fn batch_result(result: hermes_proto::BatchResult) -> Question {
    use hermes_proto::BatchValue;
    let mut answers = BTreeMap::new();
    let mut questions = Vec::new();
    for (index, response) in result.responses.into_iter().enumerate() {
        let qid = format!("q{index}");
        let multi_select = matches!(response.user_response, Some(BatchValue::Many(_)));
        let value = response.user_response.map(|value| match value {
            BatchValue::One(text) => text,
            BatchValue::Many(parts) => hermes_proto::encode_multi_answer(&parts),
        });
        answers.insert(qid.clone(), value);
        questions.push(ClarifyItem {
            qid,
            question: response.question,
            choices: response.choices_offered.unwrap_or_default(),
            multi_select,
        });
    }
    Question::ClarifyBatch {
        questions,
        answers,
        outcome: Some(result.outcome),
    }
}

fn server_approval(params: &Json) -> Option<Question> {
    let text = |field: &str| params[field].as_str().unwrap_or_default();
    let mut choices: Vec<String> = match params.get("choices") {
        Some(value) => serde::Deserialize::deserialize(value).ok()?,
        None => Vec::new(),
    };
    if choices.is_empty() {
        choices.push("deny".to_owned());
    }
    if text("request_id").trim().is_empty() {
        return None;
    }
    let (command, description) = match text("kind") {
        "" | "command" if text("command").trim().is_empty() => (text("description"), String::new()),
        "" | "command" => (text("command"), text("description").to_owned()),
        "access" => (
            text("path"),
            format!("Folder access: {} {}", text("access"), text("risk")),
        ),
        "network" => (
            text("host"),
            format!("Network access: {} {}", text("label"), text("risk")),
        ),
        _ => return None,
    };
    if command.trim().is_empty() {
        return None;
    }
    Some(Question::Approval {
        command: command.to_owned(),
        description,
        choices,
    })
}

fn checklist_item(item: &TodoItem) -> ChecklistItem {
    let status = match item.status.as_str() {
        "in_progress" => ChecklistStatus::InProgress,
        "completed" => ChecklistStatus::Completed,
        "cancelled" => ChecklistStatus::Cancelled,
        _ => ChecklistStatus::Pending,
    };
    ChecklistItem {
        id: item.id.clone(),
        content: item.content.clone(),
        status,
        parent: item.parent.clone(),
    }
}

fn subagent_detail(sub: &SubagentEvent) -> String {
    let mut lines = Vec::new();
    if let Some(source) = &sub.child_session_id {
        lines.push(format!("Session: {source}"));
    }
    if let Some(seconds) = sub.duration_seconds {
        lines.push(format!("Duration: {seconds:.2}s"));
    }
    if let Some(text) = sub
        .summary
        .as_ref()
        .or(sub.tool_name.as_ref())
        .or(sub.text.as_ref())
        && !text.is_empty()
        && text != &sub.goal
    {
        lines.push(text.clone());
    }
    lines.join("\n")
}

fn map_subagent_status(kind: SubagentEventKind, status: Option<&str>) -> SubagentStatus {
    match kind {
        SubagentEventKind::SpawnRequested => SubagentStatus::Queued,
        SubagentEventKind::Start
        | SubagentEventKind::Progress
        | SubagentEventKind::Thinking
        | SubagentEventKind::Tool => SubagentStatus::Running,
        SubagentEventKind::Complete => match status {
            Some("failed" | "error" | "timeout" | "interrupted") => SubagentStatus::Failed,
            _ => SubagentStatus::Completed,
        },
    }
}

fn extract_user_attachments(text: &str) -> (String, Vec<Attachment>) {
    let mut kept = Vec::new();
    let mut attachments = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(path) = trimmed.strip_prefix("@image:") {
            attachments.push(attachment_from_path(path, true));
            continue;
        }
        if let Some(path) = trimmed.strip_prefix("@file:") {
            attachments.push(attachment_from_path(path, false));
        }
        kept.push(line);
    }
    (kept.join("\n"), attachments)
}

fn attachment_from_path(raw: &str, is_image: bool) -> Attachment {
    let path = raw.trim().trim_matches('"').to_owned();
    let name = path
        .rsplit('/')
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(&path)
        .to_owned();
    let mime = attachment_mime(&name, is_image).to_owned();
    Attachment { name, mime, path }
}

pub fn attachment_mime(name: &str, is_image: bool) -> &'static str {
    let ext = name
        .rsplit_once('.')
        .filter(|(stem, _)| !stem.is_empty())
        .map(|(_, ext)| ext.to_ascii_lowercase());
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
        _ if is_image => "image/png",
        _ => "application/octet-stream",
    }
}
