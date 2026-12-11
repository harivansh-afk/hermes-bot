#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommDirection {
    Inbound,
    Outbound,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentComm {
    pub peer: String,
    pub direction: CommDirection,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoutineAction {
    Created,
    Updated,
    Enabled,
    Disabled,
    Deleted,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoutineChange {
    pub routine_id: String,
    pub name: String,
    pub action: RoutineAction,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SystemEntry<T = usize> {
    Other(T),
    AgentComm(AgentComm),
    RoutineChange(RoutineChange),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentCommGroup {
    pub peers: Vec<String>,
    pub inbound_only: bool,
    pub count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CollapsedRow<T = usize> {
    Other(T),
    AgentCommGroup(AgentCommGroup),
    RoutineChangeGroup(Vec<RoutineChange>),
}

pub fn collapse_system_rows<T>(entries: Vec<SystemEntry<T>>) -> Vec<CollapsedRow<T>> {
    let mut out = Vec::new();
    for entry in entries {
        match entry {
            SystemEntry::Other(value) => out.push(CollapsedRow::Other(value)),
            SystemEntry::AgentComm(comm) => push_comm(&mut out, comm),
            SystemEntry::RoutineChange(change) => push_routine_change(&mut out, change),
        }
    }
    out
}

fn push_comm<T>(out: &mut Vec<CollapsedRow<T>>, comm: AgentComm) {
    let is_inbound = comm.direction == CommDirection::Inbound;
    if let Some(CollapsedRow::AgentCommGroup(group)) = out.last_mut() {
        if !group.peers.iter().any(|peer| peer == &comm.peer) {
            group.peers.push(comm.peer);
        }
        group.inbound_only &= is_inbound;
        group.count += 1;
        return;
    }
    out.push(CollapsedRow::AgentCommGroup(AgentCommGroup {
        peers: vec![comm.peer],
        inbound_only: is_inbound,
        count: 1,
    }));
}

fn push_routine_change<T>(out: &mut Vec<CollapsedRow<T>>, change: RoutineChange) {
    if let Some(CollapsedRow::RoutineChangeGroup(changes)) = out.last_mut() {
        merge_routine_change(changes, change);
        return;
    }
    out.push(CollapsedRow::RoutineChangeGroup(vec![change]));
}

fn merge_routine_change(changes: &mut Vec<RoutineChange>, incoming: RoutineChange) {
    if let Some(existing) = changes
        .iter_mut()
        .find(|item| item.routine_id == incoming.routine_id)
    {
        if !incoming.name.is_empty() {
            existing.name = incoming.name;
        }
        existing.action = resolve_action(existing.action, incoming.action);
        return;
    }
    changes.push(incoming);
}

fn resolve_action(current: RoutineAction, incoming: RoutineAction) -> RoutineAction {
    match (current, incoming) {
        (RoutineAction::Deleted, _) | (_, RoutineAction::Deleted) => RoutineAction::Deleted,
        (RoutineAction::Created, _) | (_, RoutineAction::Created) => RoutineAction::Created,
        (_, next) => next,
    }
}
