use std::collections::BTreeSet;

use hermes_proto::{
    ApprovalRequest, ClarifyRequest, Envelope, Event, MessageComplete, MessageDelta, PendingPrompt,
    SessionInfo, SessionSnapshot, SnapshotPrompt, ToolComplete, ToolStart, TranscriptRow,
};

use crate::row::{Question, Row, RowBody, RowId, ToolCall, ToolOutcome};
use crate::spoken::{Spoken, classify};

const FAILED_STATUS: &str = "error";
const FAILED_DISPLAY_KIND: &str = "failed_turn";
const APPROVAL_KIND: &str = "approval";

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
    replay_epoch: Option<String>,
    last_seq: u64,
    generation: u64,
    running: bool,
    status: String,
    pending: Vec<PendingPrompt>,
    admitted: Vec<PendingPrompt>,
    inputs: BTreeSet<String>,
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
            revision: None,
            execution_generation: None,
            pending: Some(snapshot.pending.clone()),
        });
        for prompt in &snapshot.prompts {
            session.open_prompt(prompt);
        }
        session
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    pub fn replay_epoch(&self) -> Option<&str> {
        self.replay_epoch.as_deref()
    }

    pub fn generation(&self) -> u64 {
        self.generation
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

    pub fn activity(&self) -> Activity {
        if !self.running {
            return Activity::Idle;
        }
        match self.rows.last().map(|row| &row.body) {
            Some(RowBody::Ask { settled: false, .. }) => Activity::Blocked,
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

    pub fn apply(&mut self, envelope: &Envelope) -> Applied {
        if let Some(order) = self.order(envelope) {
            return order;
        }
        match &envelope.event {
            Event::SessionInfo(info) => self.info(info),
            Event::ThinkingDelta(delta) => self.status.clone_from(&delta.text),
            Event::MessageStart(_) => self.turn_started(envelope.admission_id.as_deref()),
            Event::ToolStart(start) => self.tool_started(start),
            Event::ToolComplete(complete) => self.tool_completed(complete),
            Event::MessageDelta(delta) => self.delta(delta),
            Event::MessageComplete(complete) => self.completed(complete),
            Event::ApprovalRequest(request) => self.approval(request),
            Event::ClarifyRequest(request) => self.clarify(request),
            Event::ApprovalSettled(settled) | Event::ClarifySettled(settled) => {
                self.settled(&settled.prompt_id);
            }
            Event::GatewayReady(_)
            | Event::AgentStep(_)
            | Event::ToolGenerating(_)
            | Event::SessionReplayGap(_)
            | Event::SessionsChanged(_)
            | Event::AgentPrint(_)
            | Event::StatusUpdate(_)
            | Event::Error(_)
            | Event::Unknown(_) => {}
        }
        Applied::Changed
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
        let text = row.text.clone().unwrap_or_default();
        match row.role.as_str() {
            "user" => {
                let submission_id = row
                    .display_metadata
                    .as_ref()
                    .and_then(|meta| meta["submission_id"].as_str())
                    .unwrap_or_default()
                    .to_owned();
                self.said(submission_id, text, row.display_kind.as_deref());
            }
            "tool" => self.history_tool(row),
            "assistant" if row.display_kind.as_deref() == Some(FAILED_DISPLAY_KIND) => {
                self.push(RowBody::Failed { text });
            }
            "assistant" if !text.is_empty() => self.push(RowBody::Assistant {
                turn_id: String::new(),
                segment: 0,
                text,
                streaming: false,
            }),
            _ => {}
        }
    }

    fn history_tool(&mut self, row: &TranscriptRow) {
        let call = ToolCall {
            call_id: String::new(),
            name: row.name.clone().unwrap_or_default(),
            context: row.context.clone().unwrap_or_default(),
            outcome: ToolOutcome::Succeeded { seconds: 0.0 },
        };
        if let Some(RowBody::Tools { calls }) = self.rows.last_mut().map(|row| &mut row.body) {
            calls.push(call);
            return;
        }
        self.push(RowBody::Tools { calls: vec![call] });
    }

    fn open_prompt(&mut self, prompt: &SnapshotPrompt) {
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
        self.push(RowBody::Ask {
            prompt_id: prompt.prompt_id.clone(),
            generation: prompt.execution_generation,
            question,
            settled: false,
        });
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

    fn said(&mut self, submission_id: String, text: String, display_kind: Option<&str>) {
        let body = match classify(&text, display_kind) {
            Spoken::Words => Some(RowBody::User {
                submission_id: submission_id.clone(),
                text,
            }),
            Spoken::Routine { name, text } => Some(RowBody::Routine { name, text }),
            Spoken::Relay { from, text } => Some(RowBody::Relay { from, text }),
            Spoken::Plumbing => None,
        };
        if !submission_id.is_empty() {
            self.inputs.insert(submission_id);
        }
        if let Some(body) = body {
            self.push(body);
        }
    }

    fn turn_started(&mut self, admission_id: Option<&str>) {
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
        self.said(prompt.input_id, prompt.text, None);
    }

    fn approval(&mut self, request: &ApprovalRequest) {
        self.push(RowBody::Ask {
            prompt_id: request.prompt_id.clone(),
            generation: request.execution_generation,
            question: Question::Approval {
                command: request.command.clone(),
                description: request.description.clone(),
                choices: request.choices.clone(),
            },
            settled: false,
        });
    }

    fn clarify(&mut self, request: &ClarifyRequest) {
        self.push(RowBody::Ask {
            prompt_id: request.prompt_id.clone(),
            generation: request.execution_generation,
            question: Question::Clarify {
                question: request.question.clone(),
                choices: request.choices.clone(),
                multi_select: request.multi_select,
            },
            settled: false,
        });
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

    fn tool_started(&mut self, start: &ToolStart) {
        let call = ToolCall {
            call_id: start.tool_call_id.clone(),
            name: start.name.clone(),
            context: start.context.clone(),
            outcome: ToolOutcome::Running,
        };
        if let Some(RowBody::Tools { calls }) = self.rows.last_mut().map(|row| &mut row.body) {
            calls.push(call);
            return;
        }
        self.push(RowBody::Tools { calls: vec![call] });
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
    }

    fn delta(&mut self, delta: &MessageDelta) {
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
        self.push(RowBody::Assistant {
            turn_id: delta.turn_id.clone(),
            segment: delta.segment,
            text: delta.text.clone(),
            streaming: true,
        });
    }

    fn completed(&mut self, complete: &MessageComplete) {
        if complete.status == FAILED_STATUS {
            self.rows.retain(|row| !is_streaming(row));
            self.push(RowBody::Failed {
                text: complete.text.clone(),
            });
            return;
        }
        let Some(index) = self.rows.iter().rposition(is_streaming) else {
            return;
        };
        if let RowBody::Assistant {
            text, streaming, ..
        } = &mut self.rows[index].body
        {
            text.clone_from(&complete.text);
            *streaming = false;
        }
        if let Some(reasoning) = complete.reasoning.clone().filter(|text| !text.is_empty()) {
            let id = self.next_id();
            self.rows.insert(
                index,
                Row {
                    id,
                    body: RowBody::Reasoning { text: reasoning },
                },
            );
        }
    }

    fn push(&mut self, body: RowBody) {
        let id = self.next_id();
        self.rows.push(Row { id, body });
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
