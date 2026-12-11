use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use async_channel::Sender;
use gpui_kit::*;
use hermes_core::{Client, Effect, Input, Row, RowId};
use hermes_ui::BotWindow;

#[derive(Default)]
pub(crate) struct UnreadTracker {
    visible_profile: Option<String>,
    last_seen: HashMap<String, Option<RowId>>,
    unread_first: HashMap<String, Option<RowId>>,
}

impl UnreadTracker {
    pub(crate) fn update(&mut self, profile: Option<&str>, rows: &[Row]) -> Option<RowId> {
        let profile = profile?;
        let switched = self.visible_profile.as_deref() != Some(profile);
        if switched {
            let marker = self
                .last_seen
                .get(profile)
                .copied()
                .flatten()
                .and_then(|seen_id| first_row_after(rows, seen_id));
            self.unread_first.insert(profile.to_owned(), marker);
            self.visible_profile = Some(profile.to_owned());
        }
        if let Some(last) = rows.last() {
            if matches!(last.body, hermes_core::RowBody::User { .. }) {
                self.unread_first.insert(profile.to_owned(), None);
            }
            self.last_seen.insert(profile.to_owned(), Some(last.id));
        }
        self.unread_first.get(profile).copied().flatten()
    }
}

fn first_row_after(rows: &[Row], seen_id: RowId) -> Option<RowId> {
    let pos = rows.iter().position(|row| row.id == seen_id)?;
    rows.get(pos + 1).map(|row| row.id)
}

pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64)
}

pub(crate) fn step_client(client: &mut Client, input: Input) -> Vec<Effect> {
    client.step_ms(input, now_ms())
}

pub(crate) fn wire_handlers(
    view: &mut BotWindow,
    ask: &Sender<Input>,
    cx: &mut Context<BotWindow>,
) {
    let react = ask.clone();
    view.set_on_react(
        Rc::new(move |target, emoji, _, _| {
            let _ = react.try_send(Input::React { target, emoji });
        }),
        cx,
    );
    view.set_on_reply(Rc::new(|_, _, _, _| {}), cx);
    view.set_on_open_url(Arc::new(|url, _, cx| cx.open_url(url)), cx);
    view.set_on_open_file(
        Arc::new(|path, _, cx| cx.open_with_system(Path::new(path))),
        cx,
    );
}

pub(crate) fn present_chrome(
    client: &Client,
    tracker: &mut UnreadTracker,
    rows: &[Row],
    view: &mut BotWindow,
    cx: &mut Context<BotWindow>,
) {
    let activity = client.activity();
    let steps = client
        .current_turn()
        .map(|turn| client.steps(turn))
        .unwrap_or_default();
    let unread = tracker.update(client.selected(), rows);
    view.set_activity_line(activity, cx);
    view.set_steps(&steps, cx);
    view.set_unread_first(unread, cx);
}

pub(crate) fn tick_if_running(
    client: &mut Client,
    busy: bool,
    view: &mut BotWindow,
    cx: &mut Context<BotWindow>,
) {
    if !busy {
        return;
    }
    let _ = client.step_ms(Input::Tick, now_ms());
    let activity = client.activity();
    let steps = client
        .current_turn()
        .map(|turn| client.steps(turn))
        .unwrap_or_default();
    view.set_activity_line(activity, cx);
    view.set_steps(&steps, cx);
}
