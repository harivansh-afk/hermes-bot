use std::borrow::Cow;

use gpui_kit::*;

use crate::tokens::{self, px};

const VIEWBOX: f32 = 24.0;
const NATIVE_STROKE: &str = "stroke-width=\"2\"";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Icon {
    Plus,
    Search,
    PanelRight,
    Plug,
    Close,
    ArrowUp,
    ArrowDown,
    Clock,
    Pause,
    Sidebar,
    ChevronRight,
    Star,
    Copy,
    Check,
    Reply,
    Smile,
    ExternalLink,
    File,
    Wrench,
    Sparkle,
    Expand,
    ChevronDown,
    Gear,
    Bell,
    Info,
    Keyboard,
    Chat,
    SunMoon,
    SignOut,
    Paperclip,
    Image,
    Trash,
    Play,
    Pencil,
    Eye,
    EyeOff,
    Lock,
    Pin,
    PinOff,
    Folder,
    Refresh,
}

const ICONS: [(Icon, &str, &[u8]); 41] = [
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
        Icon::Copy,
        "icons/copy.svg",
        include_bytes!("../assets/icons/copy.svg"),
    ),
    (
        Icon::Check,
        "icons/check.svg",
        include_bytes!("../assets/icons/check.svg"),
    ),
    (
        Icon::Reply,
        "icons/reply.svg",
        include_bytes!("../assets/icons/reply.svg"),
    ),
    (
        Icon::Smile,
        "icons/smile.svg",
        include_bytes!("../assets/icons/smile.svg"),
    ),
    (
        Icon::ExternalLink,
        "icons/external-link.svg",
        include_bytes!("../assets/icons/external-link.svg"),
    ),
    (
        Icon::File,
        "icons/file.svg",
        include_bytes!("../assets/icons/file.svg"),
    ),
    (
        Icon::Wrench,
        "icons/wrench.svg",
        include_bytes!("../assets/icons/wrench.svg"),
    ),
    (
        Icon::Sparkle,
        "icons/sparkle.svg",
        include_bytes!("../assets/icons/sparkle.svg"),
    ),
    (
        Icon::Expand,
        "icons/expand.svg",
        include_bytes!("../assets/icons/expand.svg"),
    ),
    (
        Icon::ChevronDown,
        "icons/chevron-down.svg",
        include_bytes!("../assets/icons/chevron-down.svg"),
    ),
    (
        Icon::Gear,
        "icons/gear.svg",
        include_bytes!("../assets/icons/gear.svg"),
    ),
    (
        Icon::Bell,
        "icons/bell.svg",
        include_bytes!("../assets/icons/bell.svg"),
    ),
    (
        Icon::Info,
        "icons/info.svg",
        include_bytes!("../assets/icons/info.svg"),
    ),
    (
        Icon::Keyboard,
        "icons/keyboard.svg",
        include_bytes!("../assets/icons/keyboard.svg"),
    ),
    (
        Icon::Chat,
        "icons/chat.svg",
        include_bytes!("../assets/icons/chat.svg"),
    ),
    (
        Icon::SunMoon,
        "icons/sun-moon.svg",
        include_bytes!("../assets/icons/sun-moon.svg"),
    ),
    (
        Icon::SignOut,
        "icons/sign-out.svg",
        include_bytes!("../assets/icons/sign-out.svg"),
    ),
    (
        Icon::Paperclip,
        "icons/paperclip.svg",
        include_bytes!("../assets/icons/paperclip.svg"),
    ),
    (
        Icon::Image,
        "icons/image.svg",
        include_bytes!("../assets/icons/image.svg"),
    ),
    (
        Icon::Trash,
        "icons/trash.svg",
        include_bytes!("../assets/icons/trash.svg"),
    ),
    (
        Icon::Play,
        "icons/play.svg",
        include_bytes!("../assets/icons/play.svg"),
    ),
    (
        Icon::Pencil,
        "icons/pencil.svg",
        include_bytes!("../assets/icons/pencil.svg"),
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
        Icon::Lock,
        "icons/lock.svg",
        include_bytes!("../assets/icons/lock.svg"),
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
        Icon::Refresh,
        "icons/refresh.svg",
        include_bytes!("../assets/icons/refresh.svg"),
    ),
];

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        let (file, stroke) = path.split_once('#').unwrap_or((path, ""));
        let Some((_, _, bytes)) = ICONS.iter().find(|(_, known, _)| *known == file) else {
            return Ok(None);
        };
        if stroke.is_empty() {
            return Ok(Some(Cow::Borrowed(*bytes)));
        }
        let svg = std::str::from_utf8(bytes)?.replacen(
            NATIVE_STROKE,
            &format!("stroke-width=\"{stroke}\""),
            1,
        );
        Ok(Some(Cow::Owned(svg.into_bytes())))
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
    stroked_icon(icon, width, height, tokens::ICON_STROKE, color)
}

pub(crate) fn stroked_icon(icon: Icon, width: f32, height: f32, stroke: f32, color: Rgba) -> Svg {
    let path = ICONS
        .iter()
        .find(|(known, _, _)| *known == icon)
        .map_or("", |(_, path, _)| *path);
    let units = stroke * VIEWBOX / width;
    svg()
        .path(format!("{path}#{units}"))
        .w(px(width))
        .h(px(height))
        .flex_shrink_0()
        .text_color(color)
}
