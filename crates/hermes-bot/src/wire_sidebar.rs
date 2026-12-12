use std::rc::Rc;

use async_channel::Sender;
use hermes_core::{Client, Creation, Input, Link};
use hermes_net::HttpClient;
use hermes_ui::{BotLook, BotWindow, SidebarActions};

use crate::wire_details::HttpRequest;

#[derive(Default)]
pub(crate) struct SidebarWiring {
    listed_profile: Option<String>,
    was_online: bool,
    was_pending_create: bool,
    pending_look: Option<BotLook>,
}

impl SidebarWiring {
    pub(crate) fn on_present(&mut self, client: &Client, asks: &Sender<Input>) {
        let selected = client.selected();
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
                        extras: look.extras,
                    });
                }
            }
            Creation::Idle => {}
        }
    }

    pub(crate) fn set_pending_look(&mut self, look: BotLook) {
        self.pending_look = Some(look);
    }
}

pub(crate) fn wire(
    view: &mut BotWindow,
    ask: &Sender<Input>,
    looks: &Sender<BotLook>,
    requests: &Sender<HttpRequest>,
) {
    let create_ask = ask.clone();
    let create_looks = looks.clone();
    view.set_on_create(Rc::new(move |name, look, _, _| {
        let _ = create_looks.try_send(look);
        let _ = create_ask.try_send(Input::Create {
            name: name.to_owned(),
            description: String::new(),
        });
    }));

    view.set_sidebar_actions(SidebarActions {
        on_preview_chats: Some(Rc::new({
            let ask = ask.clone();
            move |profile| {
                let _ = ask.try_send(Input::ListChats(profile.to_owned()));
            }
        })),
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
            let requests = requests.clone();
            move |profile, _, _| {
                let _ = requests.try_send(HttpRequest::DeleteProfile(profile.to_owned()));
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
                    extras: look.extras,
                });
            }
        })),
    });
}

pub(crate) async fn delete_profile(http: &HttpClient, profile: &str, ask: &Sender<Input>) {
    if http.delete_profile(profile).await.is_ok() {
        let _ = ask.send(Input::RefreshProfiles).await;
    }
}
