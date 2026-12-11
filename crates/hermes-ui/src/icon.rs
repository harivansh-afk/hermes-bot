use std::borrow::Cow;

use gpui_kit::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Icon {
    Plus,
    Search,
    PanelRight,
    Plug,
    Close,
    ArrowUp,
    ArrowDown,
    Person,
    Clock,
    Pause,
    Sidebar,
    ChevronRight,
    Star,
    Pin,
    PinOff,
    Folder,
    Bell,
    Pencil,
    Smile,
    Eye,
    EyeOff,
    Trash,
    ChevronDown,
    Check,
    Message,
}

const ICONS: [(Icon, &str, &[u8]); 25] = [
    (
        Icon::Plus,
        "icons/plus.svg",
        include_bytes!("../assets/icons/plus.svg"),
    ),
    (
        Icon::Search,
        "icons/search.svg",
        include_bytes!("../assets/icons/search.svg"),
    ),
    (
        Icon::PanelRight,
        "icons/panel-right.svg",
        include_bytes!("../assets/icons/panel-right.svg"),
    ),
    (
        Icon::Plug,
        "icons/plug.svg",
        include_bytes!("../assets/icons/plug.svg"),
    ),
    (
        Icon::Close,
        "icons/close.svg",
        include_bytes!("../assets/icons/close.svg"),
    ),
    (
        Icon::ArrowUp,
        "icons/arrow-up.svg",
        include_bytes!("../assets/icons/arrow-up.svg"),
    ),
    (
        Icon::ArrowDown,
        "icons/arrow-down.svg",
        include_bytes!("../assets/icons/arrow-down.svg"),
    ),
    (
        Icon::Person,
        "icons/person.svg",
        include_bytes!("../assets/icons/person.svg"),
    ),
    (
        Icon::Clock,
        "icons/clock.svg",
        include_bytes!("../assets/icons/clock.svg"),
    ),
    (
        Icon::Pause,
        "icons/pause.svg",
        include_bytes!("../assets/icons/pause.svg"),
    ),
    (
        Icon::Sidebar,
        "icons/sidebar.svg",
        include_bytes!("../assets/icons/sidebar.svg"),
    ),
    (
        Icon::ChevronRight,
        "icons/chevron-right.svg",
        include_bytes!("../assets/icons/chevron-right.svg"),
    ),
    (
        Icon::Star,
        "icons/star.svg",
        include_bytes!("../assets/icons/star.svg"),
    ),
    (
        Icon::Pin,
        "icons/pin.svg",
        include_bytes!("../assets/icons/pin.svg"),
    ),
    (
        Icon::PinOff,
        "icons/pin-off.svg",
        include_bytes!("../assets/icons/pin-off.svg"),
    ),
    (
        Icon::Folder,
        "icons/folder.svg",
        include_bytes!("../assets/icons/folder.svg"),
    ),
    (
        Icon::Bell,
        "icons/bell.svg",
        include_bytes!("../assets/icons/bell.svg"),
    ),
    (
        Icon::Pencil,
        "icons/pencil.svg",
        include_bytes!("../assets/icons/pencil.svg"),
    ),
    (
        Icon::Smile,
        "icons/smile.svg",
        include_bytes!("../assets/icons/smile.svg"),
    ),
    (
        Icon::Eye,
        "icons/eye.svg",
        include_bytes!("../assets/icons/eye.svg"),
    ),
    (
        Icon::EyeOff,
        "icons/eye-off.svg",
        include_bytes!("../assets/icons/eye-off.svg"),
    ),
    (
        Icon::Trash,
        "icons/trash.svg",
        include_bytes!("../assets/icons/trash.svg"),
    ),
    (
        Icon::ChevronDown,
        "icons/chevron-down.svg",
        include_bytes!("../assets/icons/chevron-down.svg"),
    ),
    (
        Icon::Check,
        "icons/check.svg",
        include_bytes!("../assets/icons/check.svg"),
    ),
    (
        Icon::Message,
        "icons/message.svg",
        include_bytes!("../assets/icons/message.svg"),
    ),
];

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(ICONS
            .iter()
            .find(|(_, known, _)| *known == path)
            .map(|(_, _, bytes)| Cow::Borrowed(*bytes)))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(ICONS
            .iter()
            .filter(|(_, known, _)| known.starts_with(path))
            .map(|(_, known, _)| SharedString::from(*known))
            .collect())
    }
}

pub(crate) fn icon(icon: Icon, width: f32, height: f32, color: Rgba) -> Svg {
    let path = ICONS
        .iter()
        .find(|(known, _, _)| *known == icon)
        .map_or("", |(_, path, _)| *path);
    svg()
        .path(path)
        .w(px(width))
        .h(px(height))
        .flex_shrink_0()
        .text_color(color)
}
