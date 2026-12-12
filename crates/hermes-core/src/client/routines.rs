use hermes_proto::{CronStatusReply, CronSubmitReply, RoutineDetail, RoutineDraft, RoutineTrigger};

use super::{
    Bot, Call, Client, CronAction, CronManageParams, CronSubmitParams, Link, Purpose, Reply,
    Routine, RpcError, routine,
};
use crate::{RoutineExecution as Run, RoutineReceipt};

#[derive(Debug, Clone, PartialEq)]
pub struct RoutineEditRequest {
    pub ticket: u64,
    pub profile: String,
    pub edit: RoutineEdit,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RoutineEdit {
    Load(String),
    Save {
        original: Option<Box<RoutineDetail>>,
        draft: RoutineDraft,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct RoutineEditResult {
    pub ticket: u64,
    pub result: Result<Option<RoutineDetail>, &'static str>,
}

impl RoutineEditRequest {
    fn job(&self) -> Option<&str> {
        match &self.edit {
            RoutineEdit::Load(id) => Some(id),
            RoutineEdit::Save { original, .. } => original.as_ref().map(|old| old.id.as_str()),
        }
    }

    fn valid(&self) -> bool {
        let RoutineEdit::Save { original, draft } = &self.edit else {
            return true;
        };
        original
            .as_ref()
            .is_none_or(|old| old.profile == self.profile)
            && !draft.name.trim().is_empty()
            && !draft.schedule.trim().is_empty()
            && !draft.prompt.trim().is_empty()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct RoutineHttp {
    pub profile: String,
    pub job: String,
    pub operation: RoutineOperation,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RoutineOperation {
    Trigger,
    Status(String),
    Cancel(String),
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Request {
    profile: String,
    job: String,
    action: Action,
}

#[derive(Debug, Clone, PartialEq)]
enum Action {
    Manage,
    CheckOwner,
    Submit,
    Status(CronSubmitReply),
    Cancel(CronSubmitReply),
}

impl Bot {
    fn job(&mut self, id: &str) -> Option<&mut Routine> {
        self.routines.as_mut()?.iter_mut().find(|r| r.id == id)
    }
}

impl Client {
    pub(super) fn edit_routine(&mut self, request: RoutineEditRequest) {
        let ticket = request.ticket;
        let error = if self.link != Link::Online {
            "Hermes is offline. Reconnect and try again."
        } else if self.selected() != Some(&request.profile)
            || self.routine_error().is_some()
            || self.routines().is_none_or(|rows| {
                request
                    .job()
                    .is_some_and(|id| !rows.iter().any(|row| row.id == id))
            })
        {
            "Could not verify this routine. Reopen details."
        } else if !request.valid() {
            "Check the bot, name, schedule and instructions."
        } else if self
            .edit_pending
            .iter()
            .chain(&self.edit_queue)
            .any(|pending| {
                pending.profile == request.profile
                    && matches!(pending.edit, RoutineEdit::Save { .. })
            })
        {
            "A routine is already being saved."
        } else {
            self.edit_queue.push(request);
            return;
        };
        self.edit_result = Some(RoutineEditResult {
            ticket,
            result: Err(error),
        });
    }

    pub fn take_routine_edits(&mut self) -> Vec<RoutineEditRequest> {
        self.edit_pending.extend(self.edit_queue.iter().cloned());
        std::mem::take(&mut self.edit_queue)
    }

    pub(super) fn routine_edited(
        &mut self,
        ticket: u64,
        result: Result<RoutineDetail, &'static str>,
    ) {
        let Some(index) = self
            .edit_pending
            .iter()
            .position(|req| req.ticket == ticket)
        else {
            return;
        };
        let request = self.edit_pending.swap_remove(index);
        let result = result.and_then(|detail| {
            if detail.profile != request.profile || request.job().is_some_and(|id| id != detail.id)
            {
                return Err("Routine owner changed. Reopen details.");
            }
            if matches!(request.edit, RoutineEdit::Save { .. }) {
                self.refresh_routines(&request.profile);
                Ok(None)
            } else {
                Ok(Some(detail))
            }
        });
        if self.selected() == Some(&request.profile) {
            self.edit_result = Some(RoutineEditResult { ticket, result });
        }
    }

    pub fn take_routine_edit_result(&mut self) -> Option<RoutineEditResult> {
        self.edit_result.take()
    }

    pub fn routine_error(&self) -> Option<&str> {
        self.selected_bot()?.routine_error.as_deref()
    }

    pub(super) fn routines_listed(&mut self, profile: &str, reply: Result<Reply, RpcError>) {
        let Some(bot) = self.bot_mut(profile) else {
            return;
        };
        let old = bot.routines.get_or_insert_default();
        let list = match reply {
            Ok(Reply::CronList(list))
                if list.scoped.as_deref() == Some(profile)
                    && list.jobs.is_some()
                    && list.error.is_none() =>
            {
                list
            }
            _ => {
                bot.routine_error =
                    Some("Could not verify this bot’s routines. Reopen details to retry.".into());
                return;
            }
        };
        bot.routine_error = None;
        let mut runs: std::collections::BTreeMap<_, _> =
            old.drain(..).map(|r| (r.id, r.execution)).collect();
        *old = list
            .jobs
            .unwrap_or_default()
            .into_iter()
            .map(|job| {
                let mut row = routine(job);
                row.execution = runs.remove(&row.id).unwrap_or_default();
                if list.gateway_running == Some(false) && row.notice.is_none() {
                    row.notice = Some("Gateway offline. Scheduled runs are on hold.".into());
                }
                row
            })
            .collect();
    }

    fn actionable_job(&mut self, profile: &str, job: &str) -> Option<&mut Routine> {
        if self.selected() != Some(profile) {
            return None;
        }
        let online = self.link == Link::Online;
        let row = self.bot_mut(profile)?.job(job)?;
        if !online {
            row.notice = Some("Hermes is offline. Try again after reconnecting.".into());
            return None;
        }
        Some(row)
    }

    pub(super) fn manage_routine(&mut self, action: CronAction, profile: String, job: String) {
        let Some(row) = self.actionable_job(&profile, &job) else {
            return;
        };
        if action == CronAction::Remove
            && matches!(row.execution, Run::Starting | Run::Active { .. })
        {
            row.notice = Some("Stop the current run before deleting.".into());
            return;
        }
        self.call(
            Purpose::Routine(Request {
                profile: profile.clone(),
                job: job.clone(),
                action: Action::Manage,
            }),
            Call::CronManage(CronManageParams {
                action,
                name: job,
                profile,
            }),
        );
    }

    pub(super) fn run_routine(&mut self, profile: String, job: String) {
        let Some(row) = self.actionable_job(&profile, &job) else {
            return;
        };
        if matches!(row.execution, Run::Starting | Run::Active { .. }) {
            return;
        }
        row.execution = Run::Starting;
        self.call(
            Purpose::Routine(Request {
                profile,
                job,
                action: Action::CheckOwner,
            }),
            Call::RuntimeDescribe,
        );
    }

    pub(super) fn cancel_routine(&mut self, profile: String, job: String) {
        let Some(row) = self.actionable_job(&profile, &job) else {
            return;
        };
        let Run::Active {
            receipt, stopping, ..
        } = &mut row.execution
        else {
            return;
        };
        if *stopping {
            return;
        }
        *stopping = true;
        let receipt = match receipt.clone() {
            RoutineReceipt::Admission(receipt) => receipt,
            RoutineReceipt::Scheduler(claim) => {
                self.routine_http.push(RoutineHttp {
                    profile,
                    job,
                    operation: RoutineOperation::Cancel(claim),
                });
                return;
            }
        };
        self.call(
            Purpose::Routine(Request {
                profile,
                job,
                action: Action::Cancel(receipt.clone()),
            }),
            Call::CronCancel(receipt),
        );
    }

    pub fn routines_to_poll(&self) -> bool {
        self.link == Link::Online
            && self.bots.iter().any(|bot| {
                bot.routines
                    .iter()
                    .flatten()
                    .any(|row| matches!(row.execution, Run::Active { .. }))
            })
    }

    pub(super) fn poll_routines(&mut self) {
        if self.link != Link::Online {
            return;
        }
        let requests: Vec<_> = self
            .bots
            .iter()
            .flat_map(|bot| {
                bot.routines.iter().flatten().filter_map(|row| {
                    let Run::Active { receipt, .. } = &row.execution else {
                        return None;
                    };
                    Some((bot.profile.clone(), row.id.clone(), receipt.clone()))
                })
            })
            .collect();
        for (profile, job, receipt) in requests {
            let receipt = match receipt {
                RoutineReceipt::Admission(receipt) => receipt,
                RoutineReceipt::Scheduler(claim) => {
                    let request = RoutineHttp {
                        profile,
                        job,
                        operation: RoutineOperation::Status(claim),
                    };
                    if !self.routine_pending.contains(&request)
                        && !self.routine_http.contains(&request)
                    {
                        self.routine_http.push(request);
                    }
                    continue;
                }
            };
            let purpose = Purpose::Routine(Request {
                profile,
                job,
                action: Action::Status(receipt.clone()),
            });
            if !self.calls.values().any(|p| p == &purpose) {
                self.call(purpose, Call::CronStatus(receipt));
            }
        }
    }

    pub(super) fn routines_disconnected(&mut self) {
        for (profile, row) in self.bots.iter_mut().flat_map(|bot| {
            bot.routines
                .iter_mut()
                .flatten()
                .map(|row| (&bot.profile, row))
        }) {
            if self
                .routine_pending
                .iter()
                .any(|r| r.profile == *profile && r.job == row.id)
            {
                continue;
            }
            match &mut row.execution {
                Run::Starting => {
                    row.execution =
                        Run::Failed("Disconnected. Check history before running again.".into())
                }
                Run::Active {
                    stopping, status, ..
                } => {
                    *stopping = false;
                    *status = "Waiting for reconnect".into();
                }
                _ => {}
            }
        }
    }

    pub(super) fn routine_reply(&mut self, request: Request, reply: Result<Reply, RpcError>) {
        let Request {
            profile,
            job,
            action,
        } = request;
        let Some(bot) = self.bot_mut(&profile) else {
            return;
        };
        match action {
            Action::Manage if matches!(reply, Ok(Reply::CronManage(ref r)) if r.success == Some(true) && r.error.is_none()) =>
            {
                self.refresh_routines(&profile);
            }
            Action::Manage => {
                if let Some(row) = bot.job(&job) {
                    row.notice =
                        Some("Hermes could not change this routine. Refresh and try again.".into());
                }
            }
            Action::CheckOwner => self.submit_owned(profile, job, reply),
            _ => {
                if bot
                    .job(&job)
                    .is_some_and(|row| update_execution(row, action, reply))
                {
                    self.refresh_routines(&profile);
                }
            }
        }
    }

    fn submit_owned(&mut self, profile: String, job: String, reply: Result<Reply, RpcError>) {
        let Some(bot) = self.bot_mut(&profile) else {
            return;
        };
        let owns = match reply {
            Ok(Reply::RuntimeDescribe(runtime)) if !runtime.profile_id.is_empty() => {
                bot.routine_owner.as_ref() == Some(&runtime.profile_id)
            }
            _ => {
                if let Some(row) = bot.job(&job) {
                    row.execution = Run::Failed("Could not confirm the connected profile.".into());
                }
                return;
            }
        };
        let Some(row) = bot.job(&job) else { return };
        if !owns {
            if !row.enabled {
                row.execution = Run::Failed(
                    "Resume this routine first. Running it would also resume its schedule.".into(),
                );
                return;
            }
            self.routine_http.push(RoutineHttp {
                profile,
                job,
                operation: RoutineOperation::Trigger,
            });
            return;
        }
        let request_id = self.next_request_id("cron");
        self.call(
            Purpose::Routine(Request {
                profile,
                job: job.clone(),
                action: Action::Submit,
            }),
            Call::CronSubmit(CronSubmitParams {
                job_id: job,
                request_id,
                extra_prompt: String::new(),
            }),
        );
    }

    pub fn take_routine_http(&mut self) -> Vec<RoutineHttp> {
        self.routine_pending
            .extend(self.routine_http.iter().cloned());
        std::mem::take(&mut self.routine_http)
    }

    fn responding_job(&mut self, request: &RoutineHttp) -> Option<&mut Routine> {
        let index = self
            .routine_pending
            .iter()
            .position(|pending| pending == request)?;
        self.routine_pending.swap_remove(index);
        self.bot_mut(&request.profile)?.job(&request.job)
    }

    pub(super) fn routine_response(
        &mut self,
        request: RoutineHttp,
        result: Option<RoutineTrigger>,
    ) {
        let Some(row) = self.responding_job(&request) else {
            return;
        };
        let current = match (&row.execution, request.operation) {
            (Run::Starting, RoutineOperation::Trigger) => None,
            (
                Run::Active {
                    receipt: RoutineReceipt::Scheduler(claim),
                    ..
                },
                RoutineOperation::Status(target),
            ) if *claim == target => Some(target),
            _ => return,
        };
        if scheduler_progress(row, current, result) {
            self.refresh_routines(&request.profile);
        }
    }

    pub(super) fn routine_stopped(&mut self, request: RoutineHttp, stopped: bool) {
        let Some(row) = self.responding_job(&request) else {
            return;
        };
        if let Run::Active {
            receipt: RoutineReceipt::Scheduler(claim),
            stopping,
            ..
        } = &mut row.execution
            && request.operation == RoutineOperation::Cancel(claim.clone())
            && !stopped
        {
            *stopping = false;
            row.notice =
                Some("Hermes found no matching run to stop. Check history or retry.".into());
        }
    }
}

fn scheduler_progress(
    row: &mut Routine,
    current: Option<String>,
    result: Option<RoutineTrigger>,
) -> bool {
    let Some(job) = result else {
        if let Run::Active { status, .. } = &mut row.execution {
            *status = "Status unavailable. Retrying…".into();
        } else {
            row.execution = Run::Failed("Run not confirmed. Check history before retrying.".into());
        }
        return false;
    };
    if let Some(claim) = job.fire_claim
        && current.as_ref().is_none_or(|key| *key == claim.by)
    {
        row.execution = Run::Active {
            receipt: RoutineReceipt::Scheduler(claim.by),
            status: "Running".into(),
            stopping: matches!(row.execution, Run::Active { stopping: true, .. }),
        };
        return false;
    }
    row.execution = match job.last_error {
        Some(error) => Run::Failed(error),
        None if job.last_run_at != row.last_run => {
            Run::Finished(job.last_status.unwrap_or_else(|| "Completed".into()))
        }
        None => Run::Finished("Run ended. Refresh history for details.".into()),
    };
    true
}

fn admission(reply: Result<Reply, RpcError>) -> Run {
    match reply {
        Ok(Reply::CronSubmit(receipt))
            if !receipt.session_id.is_empty() && !receipt.admission_id.is_empty() =>
        {
            Run::Active {
                receipt: RoutineReceipt::Admission(receipt),
                status: "Queued".into(),
                stopping: false,
            }
        }
        _ => Run::Failed("Hermes did not confirm the run. Check history before retrying.".into()),
    }
}

fn update_execution(row: &mut Routine, action: Action, reply: Result<Reply, RpcError>) -> bool {
    match (action, &mut row.execution) {
        (Action::Submit, Run::Starting) => {
            row.execution = admission(reply);
        }
        (
            Action::Cancel(target),
            Run::Active {
                receipt: RoutineReceipt::Admission(receipt),
                stopping,
                ..
            },
        ) if target == *receipt => {
            if !matches!(reply, Ok(Reply::CronCancel { ok: true })) {
                *stopping = false;
                row.notice = Some("Could not stop the run. Try again.".into());
            }
        }
        (
            Action::Status(target),
            Run::Active {
                receipt: RoutineReceipt::Admission(receipt),
                status,
                ..
            },
        ) if target == *receipt => {
            let Ok(Reply::CronStatus(result)) = reply else {
                *status = "Status unavailable. Retrying…".into();
                return false;
            };
            if result.status == "terminal" {
                row.execution = terminal(result);
                return true;
            }
            *status = progress_label(&result.status).into();
        }
        _ => {}
    }
    false
}

fn progress_label(status: &str) -> &'static str {
    match status {
        "started" => "Running",
        "queued" => "Queued",
        _ => "Waiting for status",
    }
}

fn terminal(reply: CronStatusReply) -> Run {
    match reply.result {
        Some((true, _, text, _)) if !text.is_empty() => Run::Finished(text),
        Some((true, _, _, _)) => Run::Finished("Completed".into()),
        Some((false, _, _, Some(error))) if !error.is_empty() => Run::Failed(error),
        _ => Run::Failed("Run ended without a result.".into()),
    }
}
