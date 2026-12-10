use hermes_proto::{
    Envelope, Event, MessageComplete, MessageDelta, PendingPrompt, SessionInfo, ToolComplete,
    ToolStart,
};

use crate::row::{Row, RowBody, RowId, ToolCall, ToolOutcome};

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
}

#[derive(Debug, Default)]
pub struct Session {
    rows: Vec<Row>,
    next_row: u64,
    replay_epoch: Option<String>,
    last_seq: u64,
    running: bool,
    status: String,
    pending: Vec<PendingPrompt>,
}

impl Session {
    pub fn rows(&self) -> &[Row] {
        &self.rows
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

    pub fn submitted(&mut self, submission_id: &str, text: &str) {
        self.push(RowBody::User {
            submission_id: submission_id.to_owned(),
            text: text.to_owned(),
        });
    }

    pub fn apply(&mut self, envelope: &Envelope) -> Applied {
        if let Some(order) = self.order(envelope) {
            return order;
        }
        match &envelope.event {
            Event::SessionInfo(info) => self.info(info),
            Event::ThinkingDelta(delta) => self.status.clone_from(&delta.text),
            Event::ToolStart(start) => self.tool_started(start),
            Event::ToolComplete(complete) => self.tool_completed(complete),
            Event::MessageDelta(delta) => self.delta(delta),
            Event::MessageComplete(complete) => self.completed(complete),
            Event::GatewayReady(_)
            | Event::AgentStep(_)
            | Event::MessageStart(_)
            | Event::ToolGenerating(_)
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
        None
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
        if let Some(pending) = &info.pending {
            self.pending.clone_from(pending);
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
        let streamed = self.rows.iter().rposition(|row| {
            matches!(
                row.body,
                RowBody::Assistant {
                    streaming: true,
                    ..
                }
            )
        });
        let Some(index) = streamed else {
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
