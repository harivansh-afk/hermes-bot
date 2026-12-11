use std::collections::{BTreeMap, BTreeSet};

use hermes_proto::{
    ApprovalRequest, ClarifyBatchRequest, ClarifyRequest, Envelope, Event, Json, MessageComplete,
    MessageDelta, MessageReaction, MessageReactionEvent, OpenRequest, PendingPrompt, SecretRequest,
    SessionInfo, SessionSnapshot, SnapshotPrompt, SubagentEvent, SubagentEventKind, SudoRequest,
    TodoItem, TodoUpdated, ToolComplete, ToolStart, TranscriptRow,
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

#[derive(Debug, Clone, PartialEq)]
pub enum Applied {
    Changed,
    Duplicate,
    Gap { last_seen: u64 },
    EpochChanged,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Activity {
    Idle,
    Thinking { status: String },
    Working { tool: String },
    Streaming,
    Blocked,
}

#[derive(Debug, Default)]
pub struct Session {
    rows: Vec<Row>,
    next_row: u64,
    next_turn: u64,
    active_turn: Option<String>,
    steps_by_turn: BTreeMap<String, Vec<Step>>,
    replay_epoch: Option<String>,
    last_seq: u64,
    generation: u64,
    running: bool,
    status: String,
    pending: Vec<PendingPrompt>,
    admitted: Vec<PendingPrompt>,
    inputs: BTreeSet<String>,
    submitted_attachments: BTreeMap<String, Vec<Attachment>>,
    submitted_at: BTreeMap<String, i64>,
    server_row_ids: BTreeMap<u64, RowId>,
    row_to_server_id: BTreeMap<RowId, u64>,
    activity_shown: Option<ActivityLine>,
    activity_pending: Option<String>,
}

impl Session {
    pub fn from_snapshot(snapshot: &SessionSnapshot) -> Self {
        let mut session = Self {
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
            title: snapshot.info.title.clone(),
            model: snapshot.info.model.clone(),
            provider: snapshot.info.provider.clone(),
        });
        let snapshot_at = snapshot.info.last_active_at.map(|ts| ts as i64);
        for prompt in &snapshot.prompts {
            session.open_prompt(prompt, snapshot_at);
        }
        if let Some(requests) = &snapshot.open_requests {
            session.apply_open_requests(requests, snapshot_at);
        }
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
        self.generation = generation;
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
        if !self.running {
            return Activity::Idle;
        }
        if self
            .rows
            .iter()
            .any(|row| matches!(row.body, RowBody::Ask { settled: false, .. }))
        {
            return Activity::Blocked;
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

    pub fn apply_open_requests(&mut self, requests: &[OpenRequest], at_unix: Option<i64>) {
        for req in requests {
            let _ = self.apply_server_request(&req.id, &req.method, &req.params, at_unix);
        }
    }

    pub fn apply_server_request(
        &mut self,
        id: &str,
        method: &str,
        params: &Json,
        at_unix: Option<i64>,
    ) -> bool {
        let Some(question) = parse_server_question(method, params) else {
            return false;
        };
        let exists = self
            .rows
            .iter()
            .any(|row| matches!(&row.body, RowBody::Ask { prompt_id, .. } if prompt_id == id));
        if !exists {
            self.push(
                RowBody::Ask {
                    prompt_id: id.to_owned(),
                    generation: self.generation,
                    question,
                    settled: false,
                    answer: None,
                },
                at_unix,
            );
        }
        true
    }

    pub fn settle_prompt(&mut self, prompt: &str) {
        self.settled(prompt);
    }

    pub fn record_answer(&mut self, prompt: &str, choice: &str) {
        for row in &mut self.rows {
            if let RowBody::Ask {
                prompt_id,
                question,
                answer,
                ..
            } = &mut row.body
                && prompt_id == prompt
                && !matches!(question, Question::Masked { .. })
            {
                *answer = Some(choice.to_owned());
            }
        }
    }

    pub fn settle_batch(&mut self, prompt: &str, chosen: &BTreeMap<String, Option<String>>) {
        for row in &mut self.rows {
            if let RowBody::Ask {
                prompt_id,
                question: Question::ClarifyBatch { answers, .. },
                settled,
                ..
            } = &mut row.body
                && prompt_id == prompt
            {
                *answers = chosen.clone();
                *settled = true;
            }
        }
    }

    pub fn apply_reactions(
        &mut self,
        server_row_id: u64,
        role: Option<&str>,
        reactions: &[MessageReaction],
    ) {
        let mapped: Vec<Reaction> = reactions
            .iter()
            .map(|r| Reaction {
                emoji: r.emoji.clone(),
                author: r.author.clone(),
            })
            .collect();
        let target_id = self
            .server_row_ids
            .get(&server_row_id)
            .copied()
            .or_else(|| self.latest_row_id_for_role(role));
        let Some(row_id) = target_id else {
            return;
        };
        self.bind_server_row_id(server_row_id, row_id);
        if let Some(row) = self.rows.iter_mut().find(|row| row.id == row_id) {
            row.reactions = mapped;
        }
    }

    fn apply_with_time(&mut self, envelope: &Envelope, now_ms: Option<i64>) -> Applied {
        if let Some(order) = self.order(envelope) {
            return order;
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
            Event::ThinkingDelta(delta) => self.status.clone_from(&delta.text),
            Event::MessageStart(start) => {
                self.turn_started(&start.turn_id, envelope.admission_id.as_deref(), at_unix);
            }
            Event::ToolStart(start) => self.tool_started(start, at_unix),
            Event::ToolComplete(complete) => self.tool_completed(complete),
            Event::MessageDelta(delta) => self.delta(delta, at_unix),
            Event::MessageComplete(complete) => self.completed(complete, at_unix),
            Event::ApprovalRequest(request) => self.approval(request, at_unix),
            Event::ClarifyRequest(request) => self.clarify(request, at_unix),
            Event::ApprovalSettled(settled) | Event::ClarifySettled(settled) => {
                self.settled(&settled.prompt_id);
            }
            Event::RequestCancel(cancel) => self.settled(&cancel.id),
            Event::TodoUpdated(todo) => self.todo_updated(todo, at_unix),
            Event::Subagent(sub) => self.subagent_updated(sub, at_unix),
            Event::MessageReaction(ev) => self.reaction_event(ev),
            Event::GatewayReady(_)
            | Event::SessionUpdated(_)
            | Event::SessionTitle(_)
            | Event::AgentStep(_)
            | Event::ToolGenerating(_)
            | Event::CronChanged
            | Event::SessionReplayGap(_)
            | Event::SessionsChanged(_)
            | Event::AgentPrint(_)
            | Event::StatusUpdate(_)
            | Event::Error(_)
            | Event::Unknown(_) => {}
        }
    }

    fn desired_activity_label(&self) -> String {
        let running_tool = self.rows.iter().rev().find_map(|row| match &row.body {
            RowBody::Tools { calls } => calls
                .iter()
                .rev()
                .find(|call| call.outcome == ToolOutcome::Running),
            _ => None,
        });
        running_tool.map_or_else(
            || THINKING_PHRASE.to_owned(),
            |call| working_phrase(&call.name),
        )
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
            self.generation = generation;
        }
        None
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
        if let Some(items) = row.reactions.as_deref()
            && let Some(target) = self.rows.iter_mut().find(|r| r.id == row_id)
        {
            target.reactions = items
                .iter()
                .map(|r| Reaction {
                    emoji: r.emoji.clone(),
                    author: r.author.clone(),
                })
                .collect();
        }
    }

    fn history_tool(&mut self, row: &TranscriptRow, at_unix: Option<i64>) {
        let call = ToolCall {
            call_id: String::new(),
            name: row.name.clone().unwrap_or_default(),
            context: row.context.clone().unwrap_or_default(),
            outcome: ToolOutcome::Succeeded { seconds: 0.0 },
        };
        let turn_id = self.ensure_turn_id();
        self.record_step(&turn_id, Step::Tool(call.clone()));
        if let Some(RowBody::Tools { calls }) = self.rows.last_mut().map(|row| &mut row.body) {
            calls.push(call);
            return;
        }
        self.push(RowBody::Tools { calls: vec![call] }, at_unix);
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
        self.push(
            RowBody::Ask {
                prompt_id: prompt.prompt_id.clone(),
                generation: prompt.execution_generation,
                question,
                settled: false,
                answer: None,
            },
            at_unix,
        );
    }

    fn thinking(&self) -> Activity {
        Activity::Thinking {
            status: self.status.clone(),
        }
    }

    fn info(&mut self, info: &SessionInfo) {
        if let Some(running) = info.running {
            self.running = running;
        }
        if let Some(generation) = info.execution_generation {
            self.generation = generation;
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
        self.push(
            RowBody::Ask {
                prompt_id: request.prompt_id.clone(),
                generation: request.execution_generation,
                question: Question::Approval {
                    command: request.command.clone(),
                    description: request.description.clone(),
                    choices: request.choices.clone(),
                },
                settled: false,
                answer: None,
            },
            at_unix,
        );
    }

    fn clarify(&mut self, request: &ClarifyRequest, at_unix: Option<i64>) {
        self.push(
            RowBody::Ask {
                prompt_id: request.prompt_id.clone(),
                generation: request.execution_generation,
                question: Question::Clarify {
                    question: request.question.clone(),
                    choices: request.choices.clone(),
                    multi_select: request.multi_select,
                },
                settled: false,
                answer: None,
            },
            at_unix,
        );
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
            if !sub.goal.is_empty() {
                title.clone_from(&sub.goal);
            }
            *row_status = status;
            return;
        }
        self.push(
            RowBody::Subagent {
                id,
                title: sub.goal.clone(),
                status,
            },
            at_unix,
        );
    }

    fn reaction_event(&mut self, ev: &MessageReactionEvent) {
        self.apply_reactions(ev.row_id, Some(&ev.role), &ev.reactions);
    }

    fn tool_started(&mut self, start: &ToolStart, at_unix: Option<i64>) {
        let call = ToolCall {
            call_id: start.tool_call_id.clone(),
            name: start.name.clone(),
            context: start.context.clone(),
            outcome: ToolOutcome::Running,
        };
        let turn_id = self.ensure_turn_id();
        self.record_step(&turn_id, Step::Tool(call.clone()));
        if let Some(RowBody::Tools { calls }) = self.rows.last_mut().map(|row| &mut row.body) {
            calls.push(call);
            return;
        }
        self.push(RowBody::Tools { calls: vec![call] }, at_unix);
    }

    fn tool_completed(&mut self, complete: &ToolComplete) {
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

    fn completed(&mut self, complete: &MessageComplete, at_unix: Option<i64>) {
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
        let Some(index) = self.rows.iter().rposition(is_streaming) else {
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
    }

    fn latest_row_id_for_role(&self, role: Option<&str>) -> Option<RowId> {
        let role = role?;
        self.rows
            .iter()
            .rev()
            .find_map(|row| match (&row.body, role) {
                (RowBody::User { .. }, "user") | (RowBody::Assistant { .. }, "assistant") => {
                    Some(row.id)
                }
                _ => None,
            })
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
        "clarify" => {
            let req: ClarifyBatchRequest = serde::Deserialize::deserialize(params).ok()?;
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
                answers: req.answers,
            })
        }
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
    let mime = guess_mime(&name, is_image).to_owned();
    Attachment { name, mime, path }
}

fn guess_mime(name: &str, is_image: bool) -> &'static str {
    let ext = name.rsplit('.').next().unwrap_or("");
    if ext.eq_ignore_ascii_case("png") {
        return "image/png";
    }
    if ext.eq_ignore_ascii_case("jpg") || ext.eq_ignore_ascii_case("jpeg") {
        return "image/jpeg";
    }
    if ext.eq_ignore_ascii_case("gif") {
        return "image/gif";
    }
    if ext.eq_ignore_ascii_case("webp") {
        return "image/webp";
    }
    if ext.eq_ignore_ascii_case("txt") {
        return "text/plain";
    }
    if is_image {
        "image/png"
    } else {
        "application/octet-stream"
    }
}
