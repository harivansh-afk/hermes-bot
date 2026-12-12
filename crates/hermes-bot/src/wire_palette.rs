use std::cell::Cell;
use std::collections::BTreeMap;
use std::rc::Rc;

use async_channel::Sender;
use gpui_kit::*;
use hermes_cache::{SavedPrefs, SavedTheme};
use hermes_core::{Activity, Attention, BotSummary, Client};
use hermes_net::Command;
use hermes_ui::{AccentMode, BotWindow, BusySend, SendKey, ThemeMode, UserPrefs, WindowPrefs};

const APP_IDENTIFIER: &str = "sh.harivan.hermes-bot";
const APP_NAME: &str = "Hermes";
const PREVIEW_MAX_CHARS: usize = 140;

#[derive(Clone)]
struct NotificationTarget {
    window: AnyWindowHandle,
    view: WeakEntity<BotWindow>,
    profile: String,
    session_id: Option<String>,
}

#[derive(Default)]
struct NotificationTargets {
    next_id: u64,
    entries: BTreeMap<SharedString, NotificationTarget>,
}

impl Global for NotificationTargets {}

pub(crate) fn init_app(cx: &mut App) {
    cx.set_app_identity(APP_IDENTIFIER, APP_NAME);
    cx.on_system_notification_response(|response, cx| {
        activate_notification(&response, cx);
    });
}

fn activate_notification(response: &SystemNotificationResponse, cx: &mut App) {
    let target = cx
        .default_global::<NotificationTargets>()
        .entries
        .remove(&response.tag);
    let Some(target) = target else {
        return;
    };
    let Some(view) = target.view.upgrade() else {
        return;
    };
    cx.activate(true);
    let _ = cx.update_window(target.window, |_, window, cx| {
        window.activate_window();
        view.update(cx, |view, cx| {
            view.select_bot_and_chat(&target.profile, target.session_id.as_deref(), window, cx);
        });
    });
}

pub(crate) fn saved_to_window_prefs(saved: SavedPrefs) -> WindowPrefs {
    WindowPrefs {
        sidebar_width: saved.sidebar_width,
        sidebar_compact: saved.sidebar_compact,
        details_width: saved.details_width,
    }
}

pub(crate) fn saved_to_user_prefs(saved: SavedPrefs) -> UserPrefs {
    UserPrefs {
        theme: match saved.theme {
            SavedTheme::System => ThemeMode::System,
            SavedTheme::Light => ThemeMode::Light,
            SavedTheme::Dark => ThemeMode::Dark,
        },
        accent: if saved.accent_follows_bot {
            AccentMode::Bot
        } else {
            AccentMode::Fixed
        },
        send_key: if saved.send_with_cmd_enter {
            SendKey::CmdEnter
        } else {
            SendKey::Enter
        },
        busy_send: if saved.queue_while_busy {
            BusySend::Queue
        } else {
            BusySend::Interrupt
        },
        notifications: saved.notifications,
        notification_sound: saved.notification_sound,
        zoom: saved.zoom,
        dock_icon: saved.dock_icon,
    }
}

pub(crate) fn merge_saved_prefs(window: WindowPrefs, user: UserPrefs) -> SavedPrefs {
    SavedPrefs {
        sidebar_width: window.sidebar_width,
        sidebar_compact: window.sidebar_compact,
        details_width: window.details_width,
        theme: match user.theme {
            ThemeMode::System => SavedTheme::System,
            ThemeMode::Light => SavedTheme::Light,
            ThemeMode::Dark => SavedTheme::Dark,
        },
        accent_follows_bot: user.accent == AccentMode::Bot,
        send_with_cmd_enter: user.send_key == SendKey::CmdEnter,
        queue_while_busy: user.busy_send == BusySend::Queue,
        notifications: user.notifications,
        notification_sound: user.notification_sound,
        zoom: user.zoom,
        dock_icon: user.dock_icon,
    }
}

pub(crate) struct WirePaletteSpec<'a> {
    pub initial: SavedPrefs,
    pub commands: &'a Sender<Command>,
    pub on_save_prefs: Rc<dyn Fn(SavedPrefs)>,
}

pub(crate) fn wire_view(
    view: &mut BotWindow,
    spec: WirePaletteSpec<'_>,
    window: &mut Window,
    cx: &mut Context<BotWindow>,
) {
    let saved = Rc::new(Cell::new(spec.initial));
    view.set_user_prefs(saved_to_user_prefs(spec.initial), window, cx);
    #[cfg(target_os = "macos")]
    crate::dock::show(|px| spec.initial.dock_icon.svg(px));

    let win_saved = saved.clone();
    let win_emit = spec.on_save_prefs.clone();
    view.set_on_prefs_change(Rc::new(move |window_prefs, _, _| {
        let merged = merge_saved_prefs(window_prefs, saved_to_user_prefs(win_saved.get()));
        win_saved.set(merged);
        win_emit(merged);
    }));

    let user_emit = spec.on_save_prefs;
    view.set_on_user_prefs_change(Rc::new(move |user_prefs, _, _| {
        #[cfg(target_os = "macos")]
        if user_prefs.dock_icon != saved.get().dock_icon {
            crate::dock::show(|px| user_prefs.dock_icon.svg(px));
        }
        let merged = merge_saved_prefs(saved_to_window_prefs(saved.get()), user_prefs);
        saved.set(merged);
        user_emit(merged);
    }));

    let reconnect_commands = spec.commands.clone();
    view.set_on_reconnect(Rc::new(move |_, _| {
        let _ = reconnect_commands.try_send(Command::Reconnect);
    }));
}

pub fn badge_count(bots: &[BotSummary]) -> usize {
    bots.iter()
        .filter(|bot| !bot.hidden && bot.attention != Attention::None)
        .count()
}

pub fn one_line_preview(preview: &str, needs_answer: bool) -> String {
    let collapsed: String = preview.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return if needs_answer {
            "Needs your answer".to_owned()
        } else {
            "Finished responding".to_owned()
        };
    }
    let count = collapsed.chars().count();
    if count <= PREVIEW_MAX_CHARS {
        return collapsed;
    }
    let mut out: String = collapsed.chars().take(PREVIEW_MAX_CHARS - 1).collect();
    out.push('…');
    out
}

#[derive(Default)]
pub(crate) struct PaletteWire {
    prev: BTreeMap<(String, Option<String>), Activity>,
    last_badge: usize,
}

impl PaletteWire {
    pub(crate) fn sync(
        &mut self,
        client: &Client,
        bots: &[BotSummary],
        view: &Entity<BotWindow>,
        window_handle: AnyWindowHandle,
        cx: &mut App,
    ) {
        let version = client.server_version().map(str::to_owned);
        let badge = badge_count(bots);

        let notifications = self.collect_notifications(client, bots);
        let badge_grew = badge > self.last_badge;
        self.last_badge = badge;

        let _ = cx.update_window(window_handle, |_, window, cx| {
            view.update(cx, |view, cx| {
                view.set_server_version(version.as_deref(), cx);
            });
            let prefs = view.read(cx).user_prefs();
            let active = window.is_window_active() || cx.active_window() == Some(window_handle);
            if badge_grew && !active {
                window.request_attention();
            }
            if prefs.notifications && !active {
                for item in notifications {
                    post_notification(
                        window_handle,
                        view,
                        item,
                        prefs.notification_sound,
                        window,
                        cx,
                    );
                }
            }
        });
    }

    fn collect_notifications(
        &mut self,
        client: &Client,
        bots: &[BotSummary],
    ) -> Vec<PendingNotice> {
        let mut next = BTreeMap::new();
        let mut notices = Vec::new();
        for bot in bots.iter().filter(|bot| !bot.hidden) {
            let mut track = |session_id: Option<String>, activity: Activity, preview: &str| {
                let key = (bot.profile.clone(), session_id);
                if let Some(previous) = self.prev.get(&key) {
                    let asked = *previous != Activity::Blocked && activity == Activity::Blocked;
                    let finished = *previous != Activity::Idle && activity == Activity::Idle;
                    if asked || finished {
                        notices.push(PendingNotice {
                            profile: bot.profile.clone(),
                            title: bot.name.clone(),
                            body: one_line_preview(preview, asked),
                            session_id: key.1.clone(),
                        });
                    }
                }
                next.insert(key, activity);
            };
            let mut chats = client.chat_activity(&bot.profile).peekable();
            if chats.peek().is_none() {
                track(None, bot.activity.clone(), &bot.preview);
            }
            for (id, activity, preview) in chats {
                track(Some(id.to_owned()), activity, preview);
            }
        }
        self.prev = next;
        notices
    }
}

struct PendingNotice {
    profile: String,
    title: String,
    body: String,
    session_id: Option<String>,
}

fn post_notification(
    window_handle: AnyWindowHandle,
    view: &Entity<BotWindow>,
    notice: PendingNotice,
    play_sound: bool,
    window: &Window,
    cx: &mut App,
) {
    let tag = {
        let targets = cx.default_global::<NotificationTargets>();
        targets.next_id += 1;
        let tag = SharedString::from(format!("hermes-notice-{}", targets.next_id));
        targets.entries.insert(
            tag.clone(),
            NotificationTarget {
                window: window_handle,
                view: view.downgrade(),
                profile: notice.profile,
                session_id: notice.session_id,
            },
        );
        tag
    };
    cx.show_system_notification(SystemNotification {
        tag,
        title: notice.title.into(),
        body: notice.body.into(),
        actions: Vec::new(),
    });
    if play_sound {
        window.play_system_bell();
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui_kit::{
        AnyWindowHandle, SystemNotificationResponse, TestAppContext, VisualContext as _,
    };
    use hermes_core::{Activity, Attention, BotSummary, Client, Link};
    use hermes_ui::{BotWindow, UserPrefs, WindowPrefs, WindowState};

    use super::{PREVIEW_MAX_CHARS, PaletteWire, badge_count, init_app, one_line_preview};

    fn bot(profile: &str, name: &str, activity: Activity, attention: Attention) -> BotSummary {
        BotSummary {
            profile: profile.to_owned(),
            name: name.to_owned(),
            preview: "Line 1\nLine 2".to_owned(),
            last_active_unix: Some(100),
            activity,
            attention,
            pinned: false,
            pin_order: None,
            section: None,
            description: String::new(),
            model: String::new(),
            provider: String::new(),
            is_default: false,
            look_shape: String::new(),
            look_color: String::new(),
            look_extras: Vec::new(),
            hidden: false,
            bot_chat_id: None,
        }
    }

    #[test]
    fn badge_count_sums_needs_answer_and_unread_and_clears_at_zero() {
        let mut hidden_unread = bot("h", "Hidden", Activity::Idle, Attention::Unread);
        hidden_unread.hidden = true;
        let bots = vec![
            bot("a", "A", Activity::Idle, Attention::NeedsAnswer),
            bot("b", "B", Activity::Idle, Attention::Unread),
            bot("c", "C", Activity::Idle, Attention::None),
            hidden_unread,
        ];
        assert_eq!(badge_count(&bots), 2);
        assert_eq!(
            badge_count(&[bot("c", "C", Activity::Idle, Attention::None)]),
            0
        );
    }

    #[test]
    fn one_line_preview_collapses_newlines_and_caps_length() {
        assert_eq!(
            one_line_preview("Hello\n  world\t!", false),
            "Hello world !"
        );
        assert_eq!(one_line_preview("   ", true), "Needs your answer");
        assert_eq!(one_line_preview("", false), "Finished responding");
        let long = "a".repeat(200);
        let short = one_line_preview(&long, false);
        assert_eq!(short.chars().count(), PREVIEW_MAX_CHARS);
        assert!(short.ends_with('…'));
    }

    #[test]
    fn notification_posts_when_inactive_and_clicking_focuses_and_selects_bot() {
        let mut cx = TestAppContext::single();
        cx.update(|cx| {
            gpui_kit::init(cx);
            init_app(cx);
        });
        let selected_bot = Rc::new(RefCell::new(None::<String>));
        let selected_ref = selected_bot.clone();
        let bots_running = vec![
            bot("alpha", "Alpha", Activity::Idle, Attention::None),
            bot("beta", "Beta", Activity::Streaming, Attention::None),
        ];
        let initial_bots = bots_running.clone();
        let (view, vcx) = cx.add_window_view(move |window, cx| {
            let mut view = BotWindow::new(
                WindowState {
                    bots: initial_bots,
                    selected: Some("alpha".to_owned()),
                    rows: Vec::new(),
                    link: Link::Online,
                    server: "127.0.0.1".to_owned(),
                    now_unix: 100,
                    utc_offset: 0,
                    avatar_t: 0.0,
                    prefs: WindowPrefs::default(),
                },
                |_, _, _| false,
                window,
                cx,
            );
            view.set_user_prefs(
                UserPrefs {
                    notifications: true,
                    ..UserPrefs::default()
                },
                window,
                cx,
            );
            view.set_on_select(Rc::new(move |profile, _, _| {
                *selected_ref.borrow_mut() = Some(profile.to_owned());
            }));
            view
        });
        let handle: AnyWindowHandle = vcx.window_handle();
        let client = Client::new(1);
        let mut wire = PaletteWire::default();

        vcx.update(|window, _| window.activate_window());
        cx.update(|cx| wire.sync(&client, &bots_running, &view, handle, cx));
        assert!(cx.shown_system_notifications().is_empty());

        let bots_finished = vec![
            bot("alpha", "Alpha", Activity::Idle, Attention::None),
            bot("beta", "Beta", Activity::Idle, Attention::Unread),
        ];
        cx.update(|cx| wire.sync(&client, &bots_finished, &view, handle, cx));
        assert!(
            cx.shown_system_notifications().is_empty(),
            "active window must not post a system notification"
        );

        let bots_asking = vec![
            bot("alpha", "Alpha", Activity::Idle, Attention::None),
            bot("beta", "Beta", Activity::Blocked, Attention::NeedsAnswer),
        ];
        let mut vcx = gpui_kit::VisualTestContext::from_window(handle, &cx);
        vcx.deactivate_window();
        cx.update(|cx| wire.sync(&client, &bots_asking, &view, handle, cx));
        let shown = cx.shown_system_notifications();
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].title.as_ref(), "Beta");
        assert_eq!(shown[0].body.as_ref(), "Line 1 Line 2");

        cx.simulate_system_notification_response(SystemNotificationResponse {
            tag: shown[0].tag.clone(),
            action_id: None,
        });
        cx.run_until_parked();
        assert_eq!(selected_bot.borrow().as_deref(), Some("beta"));
    }
}
