use std::rc::Rc;

use async_channel::Sender;
use gpui_kit::*;
use hermes_core::{Client, Creation, Input, Link};
use hermes_net::{Endpoint, HttpClient};
use hermes_ui::{BotLook, BotWindow, MessageSearchHit, SidebarActions};

const SEARCH_LIMIT: u32 = 10;

pub(crate) enum SidebarEvent {
    Search(String),
    DeleteBot(String),
    PendingLook(BotLook),
}

#[derive(Default)]
pub(crate) struct SidebarWiring {
    http: Option<HttpClient>,
    listed_profile: Option<String>,
    was_online: bool,
    was_pending_create: bool,
    pending_look: Option<BotLook>,
    search_task: Option<Task<()>>,
}

impl SidebarWiring {
    pub(crate) fn set_endpoint(&mut self, endpoint: Endpoint) {
        self.http = Some(HttpClient::new(endpoint));
    }

    pub(crate) fn on_present(
        &mut self,
        client: &Client,
        asks: &Sender<Input>,
        view: &mut BotWindow,
        cx: &mut Context<BotWindow>,
    ) {
        let selected = client.selected();
        let chats = selected.map(|p| client.chats(p)).unwrap_or_default();
        let selected_chat = client.selected_chat().map(str::to_owned);
        view.set_chats(&chats, cx);
        view.set_selected_chat(selected_chat, cx);

        let online = client.link() == Link::Online;
        if online
            && let Some(profile) = selected
            && (!self.was_online || self.listed_profile.as_deref() != Some(profile))
        {
            self.listed_profile = Some(profile.to_owned());
            let _ = asks.try_send(Input::ListChats(profile.to_owned()));
        }
        self.was_online = online;

        match client.creation() {
            Creation::Pending { .. } => {
                self.was_pending_create = true;
            }
            Creation::Failed { .. } => {
                self.was_pending_create = false;
                self.pending_look = None;
            }
            Creation::Idle if self.was_pending_create => {
                self.was_pending_create = false;
                if let (Some(look), Some(profile)) = (self.pending_look.take(), selected) {
                    let _ = asks.try_send(Input::SetLook {
                        profile: profile.to_owned(),
                        shape: look.shape,
                        desktop_shape: look.desktop_shape,
                        color: look.color,
                    });
                }
            }
            Creation::Idle => {}
        }
    }

    pub(crate) fn handle_event<T: 'static>(
        &mut self,
        event: SidebarEvent,
        client: &Client,
        asks: &Sender<Input>,
        view: &Entity<BotWindow>,
        window: AnyWindowHandle,
        cx: &mut Context<T>,
    ) {
        match event {
            SidebarEvent::PendingLook(look) => {
                self.pending_look = Some(look);
            }
            SidebarEvent::DeleteBot(profile) => {
                let Some(http) = self.http.clone() else {
                    return;
                };
                let asks = asks.clone();
                cx.spawn(async move |_, cx| {
                    let deleted = cx
                        .background_executor()
                        .spawn(async move { http.delete_profile(&profile).await })
                        .await;
                    if deleted.is_ok() {
                        let _ = asks.try_send(Input::RefreshProfiles);
                    }
                })
                .detach();
            }
            SidebarEvent::Search(query) => {
                let Some(http) = self.http.clone() else {
                    return;
                };
                let profiles = search_profiles(client);
                let view = view.clone();
                self.search_task = Some(cx.spawn(async move |_, cx| {
                    let hits = cx
                        .background_executor()
                        .spawn(async move { run_search(http, profiles, query).await })
                        .await;
                    let _ = cx.update_window(window, |_, _, cx| {
                        view.update(cx, |view, cx| view.set_message_search_results(hits, cx));
                    });
                }));
            }
        }
    }
}

pub(crate) fn wire(view: &mut BotWindow, ask: &Sender<Input>, events: &Sender<SidebarEvent>) {
    let create_ask = ask.clone();
    let create_events = events.clone();
    view.set_on_create_with_look(Rc::new(move |name, description, look, _, _| {
        let _ = create_events.try_send(SidebarEvent::PendingLook(look));
        let _ = create_ask.try_send(Input::Create {
            name: name.to_owned(),
            description: description.to_owned(),
        });
    }));

    view.set_sidebar_actions(SidebarActions {
        on_select_chat: Some(Rc::new({
            let ask = ask.clone();
            move |profile, session_id, _, _| {
                let _ = ask.try_send(Input::SelectChat {
                    profile: profile.to_owned(),
                    session_id: session_id.to_owned(),
                });
            }
        })),
        on_create_chat: Some(Rc::new({
            let ask = ask.clone();
            move |profile, _, _| {
                let _ = ask.try_send(Input::CreateChat {
                    profile: profile.to_owned(),
                });
            }
        })),
        on_rename_chat: Some(Rc::new({
            let ask = ask.clone();
            move |profile, session_id, title, _, _| {
                let _ = ask.try_send(Input::RenameChat {
                    profile: profile.to_owned(),
                    session_id: session_id.to_owned(),
                    title: title.to_owned(),
                });
            }
        })),
        on_pin_chat: Some(Rc::new({
            let ask = ask.clone();
            move |profile, session_id, pinned, _, _| {
                let _ = ask.try_send(Input::PinChat {
                    profile: profile.to_owned(),
                    session_id: session_id.to_owned(),
                    pinned,
                });
            }
        })),
        on_mark_chat_unread: Some(Rc::new({
            let ask = ask.clone();
            move |profile, session_id, unread, _, _| {
                let _ = ask.try_send(Input::MarkChatUnread {
                    profile: profile.to_owned(),
                    session_id: session_id.to_owned(),
                    unread,
                });
            }
        })),
        on_delete_chat: Some(Rc::new({
            let ask = ask.clone();
            move |profile, session_id, _, _| {
                let _ = ask.try_send(Input::DeleteChat {
                    profile: profile.to_owned(),
                    session_id: session_id.to_owned(),
                });
            }
        })),
        on_pin_bot: Some(Rc::new({
            let ask = ask.clone();
            move |profile, pin_order, _, _| {
                let _ = ask.try_send(Input::PinBot {
                    profile: profile.to_owned(),
                    pin_order,
                });
            }
        })),
        on_unpin_bot: Some(Rc::new({
            let ask = ask.clone();
            move |profile, _, _| {
                let _ = ask.try_send(Input::UnpinBot {
                    profile: profile.to_owned(),
                });
            }
        })),
        on_move_bot_section: Some(Rc::new({
            let ask = ask.clone();
            move |profile, section_id, section_name, _, _| {
                let _ = ask.try_send(Input::MoveBotToSection {
                    profile: profile.to_owned(),
                    section_id: section_id.map(str::to_owned),
                    section_name: section_name.map(str::to_owned),
                });
            }
        })),
        on_hide_bot: Some(Rc::new({
            let ask = ask.clone();
            move |profile, _, _| {
                let _ = ask.try_send(Input::HideBot {
                    profile: profile.to_owned(),
                });
            }
        })),
        on_show_bot: Some(Rc::new({
            let ask = ask.clone();
            move |profile, _, _| {
                let _ = ask.try_send(Input::ShowBot {
                    profile: profile.to_owned(),
                });
            }
        })),
        on_rename_bot: Some(Rc::new({
            let ask = ask.clone();
            move |profile, display_name, _, _| {
                let _ = ask.try_send(Input::RenameBot {
                    profile: profile.to_owned(),
                    display_name: display_name.to_owned(),
                });
            }
        })),
        on_mark_bot_unread: Some(Rc::new({
            let ask = ask.clone();
            move |profile, unread, _, _| {
                let _ = ask.try_send(Input::MarkBotUnread {
                    profile: profile.to_owned(),
                    unread,
                });
            }
        })),
        on_delete_bot: Some(Rc::new({
            let events = events.clone();
            move |profile, _, _| {
                let _ = events.try_send(SidebarEvent::DeleteBot(profile.to_owned()));
            }
        })),
        on_save_look: Some(Rc::new({
            let ask = ask.clone();
            move |profile, look, _, _| {
                let _ = ask.try_send(Input::SetLook {
                    profile: profile.to_owned(),
                    shape: look.shape,
                    desktop_shape: look.desktop_shape,
                    color: look.color,
                });
            }
        })),
        on_message_search: Some(Rc::new({
            let events = events.clone();
            move |query, _, _| {
                let _ = events.try_send(SidebarEvent::Search(query.to_owned()));
            }
        })),
    });
}

fn search_profiles(client: &Client) -> Vec<String> {
    let mut profiles = Vec::new();
    if let Some(selected) = client.selected() {
        profiles.push(selected.to_owned());
    }
    for bot in client.bots() {
        if !bot.hidden && !profiles.contains(&bot.profile) {
            profiles.push(bot.profile);
        }
    }
    profiles
}

async fn run_search(
    http: HttpClient,
    profiles: Vec<String>,
    query: String,
) -> Vec<MessageSearchHit> {
    let mut hits = Vec::new();
    for profile in profiles {
        let Ok(reply) = http.session_search(&profile, &query, SEARCH_LIMIT).await else {
            continue;
        };
        for item in reply.results {
            if matches!(
                item.source.as_deref(),
                Some("cron" | "kanban" | "worker" | "subagent")
            ) {
                continue;
            }
            if hits
                .iter()
                .any(|existing: &MessageSearchHit| existing.session_id == item.session_id)
            {
                continue;
            }
            hits.push(MessageSearchHit {
                profile: item.profile.unwrap_or_else(|| profile.clone()),
                session_id: item.session_id,
                title: item.title.unwrap_or_default(),
                snippet: item.snippet,
            });
        }
    }
    hits
}
