use std::rc::Rc;

use async_channel::Sender;
use hermes_core::{Client, Creation, Input, Link};
use hermes_net::HttpClient;
use hermes_ui::{BotLook, BotProfileHandler, BotWindow, SelectChatHandler, SidebarActions};

use crate::app::dispatch;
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
            self.listed_profile = asks
                .try_send(Input::ListChats(profile.to_owned()))
                .ok()
                .map(|()| profile.to_owned());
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

fn profile_action(ask: &Sender<Input>, action: fn(String) -> Input) -> Option<BotProfileHandler> {
    let ask = ask.clone();
    Some(Rc::new(move |profile, window, cx| {
        dispatch(&ask, action(profile.to_owned()), window, cx);
    }))
}

fn chat_action(
    ask: &Sender<Input>,
    action: fn(String, String) -> Input,
) -> Option<SelectChatHandler> {
    let ask = ask.clone();
    Some(Rc::new(move |profile, session, window, cx| {
        dispatch(
            &ask,
            action(profile.to_owned(), session.to_owned()),
            window,
            cx,
        );
    }))
}

pub(crate) fn wire(
    view: &mut BotWindow,
    ask: &Sender<Input>,
    looks: &Sender<BotLook>,
    requests: &Sender<HttpRequest>,
) {
    let create_ask = ask.clone();
    let create_looks = looks.clone();
    view.set_on_create(Rc::new(move |name, look, window, cx| {
        if dispatch(
            &create_ask,
            Input::Create {
                name: name.to_owned(),
                description: String::new(),
            },
            window,
            cx,
        ) {
            dispatch(&create_looks, look, window, cx);
        }
    }));

    view.set_sidebar_actions(SidebarActions {
        on_preview_chats: Some(Rc::new({
            let ask = ask.clone();
            move |profile| {
                let _ = ask.try_send(Input::ListChats(profile.to_owned()));
            }
        })),
        on_select_chat: chat_action(ask, |profile, session_id| Input::SelectChat {
            profile,
            session_id,
        }),
        on_create_chat: profile_action(ask, |profile| Input::CreateChat { profile }),
        on_rename_chat: Some(Rc::new({
            let ask = ask.clone();
            move |profile, session_id, title, window, cx| {
                dispatch(
                    &ask,
                    Input::RenameChat {
                        profile: profile.to_owned(),
                        session_id: session_id.to_owned(),
                        title: title.to_owned(),
                    },
                    window,
                    cx,
                );
            }
        })),
        on_pin_chat: Some(Rc::new({
            let ask = ask.clone();
            move |profile, session_id, pinned, window, cx| {
                dispatch(
                    &ask,
                    Input::PinChat {
                        profile: profile.to_owned(),
                        session_id: session_id.to_owned(),
                        pinned,
                    },
                    window,
                    cx,
                );
            }
        })),
        on_mark_chat_unread: Some(Rc::new({
            let ask = ask.clone();
            move |profile, session_id, unread, window, cx| {
                dispatch(
                    &ask,
                    Input::MarkChatUnread {
                        profile: profile.to_owned(),
                        session_id: session_id.to_owned(),
                        unread,
                    },
                    window,
                    cx,
                );
            }
        })),
        on_delete_chat: chat_action(ask, |profile, session_id| Input::DeleteChat {
            profile,
            session_id,
        }),
        on_pin_bot: Some(Rc::new({
            let ask = ask.clone();
            move |profile, pin_order, window, cx| {
                dispatch(
                    &ask,
                    Input::PinBot {
                        profile: profile.to_owned(),
                        pin_order,
                    },
                    window,
                    cx,
                );
            }
        })),
        on_unpin_bot: profile_action(ask, |profile| Input::UnpinBot { profile }),
        on_move_bot_section: Some(Rc::new({
            let ask = ask.clone();
            move |profile, section_id, section_name, window, cx| {
                dispatch(
                    &ask,
                    Input::MoveBotToSection {
                        profile: profile.to_owned(),
                        section_id: section_id.map(str::to_owned),
                        section_name: section_name.map(str::to_owned),
                    },
                    window,
                    cx,
                );
            }
        })),
        on_hide_bot: profile_action(ask, |profile| Input::HideBot { profile }),
        on_show_bot: profile_action(ask, |profile| Input::ShowBot { profile }),
        on_rename_bot: Some(Rc::new({
            let ask = ask.clone();
            move |profile, display_name, window, cx| {
                dispatch(
                    &ask,
                    Input::RenameBot {
                        profile: profile.to_owned(),
                        display_name: display_name.to_owned(),
                    },
                    window,
                    cx,
                );
            }
        })),
        on_mark_bot_unread: Some(Rc::new({
            let ask = ask.clone();
            move |profile, unread, window, cx| {
                dispatch(
                    &ask,
                    Input::MarkBotUnread {
                        profile: profile.to_owned(),
                        unread,
                    },
                    window,
                    cx,
                );
            }
        })),
        on_delete_bot: Some(Rc::new({
            let requests = requests.clone();
            move |profile, window, cx| {
                dispatch(
                    &requests,
                    HttpRequest::DeleteProfile(profile.to_owned()),
                    window,
                    cx,
                );
            }
        })),
        on_save_look: Some(Rc::new({
            let ask = ask.clone();
            move |profile, look, window, cx| {
                dispatch(
                    &ask,
                    Input::SetLook {
                        profile: profile.to_owned(),
                        shape: look.shape,
                        desktop_shape: look.desktop_shape,
                        color: look.color,
                        extras: look.extras,
                    },
                    window,
                    cx,
                );
            }
        })),
    });
}

pub(crate) async fn delete_profile(http: &HttpClient, profile: &str, ask: &Sender<Input>) {
    if http.delete_profile(profile).await.is_ok() {
        let _ = ask.send(Input::RefreshProfiles).await;
    }
}
