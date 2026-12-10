const PLUMBING_PREFIXES: [&str; 8] = [
    "[System:",
    "[CONTEXT",
    "[PRIOR CONTEXT",
    "[IMPORTANT: Background",
    "[Your active task list",
    "[Planning state preserved",
    "[ASYNC DELEGATION",
    "[OUT-OF-BAND",
];
const SPOKEN_KIND: &str = "skill_invocation";
const ROUTINE_PREFIX: &str = "Cronjob Response: ";
const ROUTINE_JOB_LINE: &str = "(job_id:";
const ROUTINE_FOOTER: &str = "To stop or manage this job, send me a new message";
const RELAY_PREFIX: &str = "Message from ";
const RELAY_BOT_MARK: &str = "🤖";
const RELAY_AGENT_OPEN: &str = "agent '";
const RELAY_HANDLE_OPEN: &str = " (@";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Spoken {
    Words,
    Routine { name: String, text: String },
    Relay { from: String, text: String },
    Plumbing,
}

pub(crate) fn classify(text: &str, display_kind: Option<&str>) -> Spoken {
    if display_kind.is_some_and(|kind| kind != SPOKEN_KIND) {
        return Spoken::Plumbing;
    }
    if PLUMBING_PREFIXES
        .iter()
        .any(|prefix| text.starts_with(prefix))
    {
        return Spoken::Plumbing;
    }
    if let Some(delivery) = text.strip_prefix(ROUTINE_PREFIX) {
        return routine(delivery);
    }
    text.strip_prefix(RELAY_PREFIX)
        .and_then(relay)
        .unwrap_or(Spoken::Words)
}

fn routine(delivery: &str) -> Spoken {
    let (name, rest) = delivery.split_once('\n').unwrap_or((delivery, ""));
    let mut body = rest;
    while let Some((line, after)) = body.split_once('\n') {
        let line = line.trim();
        let header = line.is_empty()
            || line.starts_with(ROUTINE_JOB_LINE)
            || line.bytes().all(|byte| byte == b'-');
        if !header {
            break;
        }
        body = after;
    }
    let body = body
        .rfind(ROUTINE_FOOTER)
        .map_or(body, |footer| &body[..footer]);
    Spoken::Routine {
        name: name.trim().to_owned(),
        text: body.trim().to_owned(),
    }
}

fn relay(signed: &str) -> Option<Spoken> {
    let (signature, text) = signed.split_once(':')?;
    let from = match signature.strip_prefix(RELAY_AGENT_OPEN) {
        Some(quoted) => quoted.strip_suffix('\'')?,
        None => {
            let named = signature.strip_prefix(RELAY_BOT_MARK)?;
            named
                .split_once(RELAY_HANDLE_OPEN)
                .map_or(named, |(name, _)| name)
        }
    };
    Some(Spoken::Relay {
        from: from.trim().to_owned(),
        text: text.trim().to_owned(),
    })
}
