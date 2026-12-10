use std::borrow::Cow;

use gpui_kit::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Icon {
    Plus,
    Search,
    Monitor,
    Plug,
    Close,
    ArrowUp,
    Person,
    Clock,
    Pause,
}

const ICONS: [(Icon, &str, &[u8]); 9] = [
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
        Icon::Monitor,
        "icons/monitor.svg",
        include_bytes!("../assets/icons/monitor.svg"),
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
