mod avatar;
mod avatar_editor;
mod blocks;
mod cards;
mod composer;
mod connect;
mod context_menu;
mod form;
mod header;
mod icon;
mod inspector;
mod model_menu;
mod motion;
mod new_bot;
mod pages;
mod palette;
mod routine_dialog;
mod settings;
pub mod shortcuts;
mod sidebar;
pub mod steps;
pub mod tokens;
mod transcript;
mod window;

use gpui_kit::*;

pub use avatar::Avatar;
pub use blocks::{OpenFileHandler, OpenUrlHandler};
pub use cards::AnswerBatchHandler;
pub use composer::{
    Composer, DetachHandler, DraftChangeHandler, InterruptHandler, PasteImageHandler, PathsHandler,
    SendAttachmentsHandler, SendHandler,
};
pub use connect::{ConnectHandler, ConnectView};
pub use icon::Assets;
pub use inspector::{DetailsTab, SkillItem, SkillSource, StringHandler};
pub use model_menu::PickModelHandler;
pub use motion::WindowPrefs;
pub use new_bot::{CreateBotHandler, CreateBotWithLookHandler};
pub use palette::{FuzzyMatch, PaletteAction, fuzzy_match};
pub use routine_dialog::{RoutineActionHandler, RoutineRunItem};
pub use settings::{
    AccentMode, BusySend, SendKey, SettingsTab, ThemeMode, UserPrefs, UserPrefsHandler,
};
pub use sidebar::{
    BotLook, BotProfileHandler, ClickHandler, CreateChatHandler, DeleteChatHandler,
    MarkBotUnreadHandler, MarkChatUnreadHandler, MessageSearchHandler, MessageSearchHit,
    MoveBotSectionHandler, PinBotHandler, PinChatHandler, RenameBotHandler, RenameChatHandler,
    SaveLookHandler, SelectBotHandler, SelectChatHandler, SidebarActions, UnpinBotHandler,
};
pub use tokens::{Appearance, Palette};
pub use transcript::{AnswerHandler, ReactHandler, ReplyHandler, Transcript};
pub use window::{BotWindow, DraftsHandler, PrefsHandler, ToggleSidebar, WindowState};

pub struct Shell;

impl Render for Shell {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let palette = tokens::palette(Appearance::Light);
        div()
            .flex()
            .size_full()
            .items_center()
            .justify_center()
            .bg(rgb(palette.bg_pane))
            .text_color(rgb(palette.text_primary))
            .child("hermes-bot")
    }
}
