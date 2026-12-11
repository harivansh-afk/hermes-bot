use std::cell::Cell;
use std::time::Duration;

use gpui_kit::{
    base::motion::{Easing, LinearStop},
    *,
};
use hermes_avatar::Color;

pub const ZOOM_DEFAULT: f32 = 1.0;
pub const ZOOM_MIN: f32 = 0.5;
pub const ZOOM_MAX: f32 = 2.0;
pub const ZOOM_STEP: f32 = 0.1;
pub const REM_SIZE: f32 = 16.0;

thread_local! {
    static ZOOM: Cell<f32> = const { Cell::new(ZOOM_DEFAULT) };
}

pub fn zoom() -> f32 {
    ZOOM.with(Cell::get)
}

pub fn set_zoom(zoom: f32) {
    ZOOM.with(|cell| cell.set(zoom));
}

pub fn zoom_step(zoom: f32, steps: f32) -> f32 {
    let stepped = ((zoom / ZOOM_STEP).round() + steps) * ZOOM_STEP;
    (stepped * 100.0)
        .round()
        .clamp(ZOOM_MIN * 100.0, ZOOM_MAX * 100.0)
        / 100.0
}

pub fn px(value: f32) -> Pixels {
    gpui_kit::px(value * zoom())
}

pub fn unzoom(value: Pixels) -> f32 {
    f32::from(value) / zoom()
}

pub fn unzoom_size(size: Size<Pixels>) -> Size<Pixels> {
    size.map(|value| gpui_kit::px(unzoom(value)))
}

pub fn unzoom_point(point: Point<Pixels>) -> Point<Pixels> {
    point.map(|value| gpui_kit::px(unzoom(value)))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Appearance {
    #[default]
    Light,
    Dark,
}

impl From<WindowAppearance> for Appearance {
    fn from(appearance: WindowAppearance) -> Self {
        match appearance {
            WindowAppearance::Light | WindowAppearance::VibrantLight => Self::Light,
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Self::Dark,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub bg_pane: u32,
    pub bg_sidebar: u32,
    pub bg_elevated: u32,
    pub bg_elevated_hover: u32,
    pub bg_row_hover: u32,
    pub bg_code: u32,
    pub bg_scrim: u32,
    pub bg_hover: u32,
    pub bg_active: u32,
    pub bg_primary: u32,
    pub bg_primary_hover: u32,
    pub bg_secondary: u32,
    pub bg_secondary_hover: u32,
    pub fill_bubble_agent: u32,
    pub fill_bubble_user: u32,
    pub text_primary: u32,
    pub text_secondary: u32,
    pub text_tertiary: u32,
    pub text_quaternary: u32,
    pub text_on_primary: u32,
    pub text_inverted: u32,
    pub icon_primary: u32,
    pub icon_secondary: u32,
    pub icon_tertiary: u32,
    pub icon_quaternary: u32,
    pub border_primary: u32,
    pub border_secondary: u32,
    pub border_tertiary: u32,
    pub border_quaternary: u32,
    pub shadow_control: u32,
    pub shadow_card: u32,
    pub shadow_inline_ambient: u32,
    pub shadow_inline_key: u32,
    pub shadow_popover_ambient: u32,
    pub shadow_popover_key: u32,
    pub shadow_modal_ambient: u32,
    pub shadow_modal_key: u32,
    pub shadow_ring: u32,
    pub accent_primary: u32,
    pub accent_selection: u32,
    pub danger_primary: u32,
    pub danger_primary_hover: u32,
    pub danger_secondary: u32,
    pub danger_text: u32,
    pub success_primary: u32,
    pub warn_primary: u32,
    pub warn_secondary: u32,
    pub warn_text: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BotAccent {
    pub bubble_user: u32,
    pub cta_bg: u32,
    pub cta_bg_hover: u32,
    pub link_text: u32,
}

pub const LIGHT: Palette = Palette {
    bg_pane: 0xffffff,
    bg_sidebar: 0xf5f5f5,
    bg_elevated: 0xffffff,
    bg_elevated_hover: 0xf1f1f1,
    bg_row_hover: 0xfbfbfb,
    bg_code: 0xfafafa,
    bg_scrim: 0x00000080,
    bg_hover: 0x1c1c1c0f,
    bg_active: 0x1c1c1c14,
    bg_primary: 0x1c1c1c,
    bg_primary_hover: 0x363636,
    bg_secondary: 0x1c1c1c0f,
    bg_secondary_hover: 0x1c1c1c1a,
    fill_bubble_agent: 0x1c1c1c0f,
    fill_bubble_user: 0x1c1c1cff,
    text_primary: 0x1c1c1c,
    text_secondary: 0x1c1c1cad,
    text_tertiary: 0x1c1c1c8f,
    text_quaternary: 0x1c1c1c66,
    text_on_primary: 0xffffff,
    text_inverted: 0xfcfcfc,
    icon_primary: 0x1c1c1ceb,
    icon_secondary: 0x1c1c1ca8,
    icon_tertiary: 0x1c1c1c85,
    icon_quaternary: 0x1c1c1c52,
    border_primary: 0x1c1c1c3d,
    border_secondary: 0x1c1c1c1f,
    border_tertiary: 0x1c1c1c14,
    border_quaternary: 0x1c1c1c0f,
    shadow_control: 0x1c1c1c1f,
    shadow_card: 0x1c1c1c09,
    shadow_inline_ambient: 0x1c1c1c14,
    shadow_inline_key: 0x1c1c1c0f,
    shadow_popover_ambient: 0x1c1c1c1a,
    shadow_popover_key: 0x1c1c1c1a,
    shadow_modal_ambient: 0x1c1c1c1a,
    shadow_modal_key: 0x1c1c1c1a,
    shadow_ring: 0x1c1c1c01,
    accent_primary: 0x1680f3,
    accent_selection: 0x1680f347,
    danger_primary: 0xe72e3b,
    danger_primary_hover: 0xc82532,
    danger_secondary: 0xfb2b3e17,
    danger_text: 0xcd2834,
    success_primary: 0x10ab61,
    warn_primary: 0xda830e,
    warn_secondary: 0xf5931217,
    warn_text: 0xaa6300,
};

pub const DARK: Palette = Palette {
    bg_pane: 0x121212,
    bg_sidebar: 0x0e0e0e,
    bg_elevated: 0x1f1f1f,
    bg_elevated_hover: 0x2c2c2c,
    bg_row_hover: 0x1b1b1b,
    bg_code: 0x161616,
    bg_scrim: 0x000000a6,
    bg_hover: 0xf5f5f50f,
    bg_active: 0xf5f5f514,
    bg_primary: 0xf5f5f5,
    bg_primary_hover: 0xdbdbdb,
    bg_secondary: 0xf5f5f50a,
    bg_secondary_hover: 0xf5f5f514,
    fill_bubble_agent: 0x1f1f1fff,
    fill_bubble_user: 0xf5f5f52e,
    text_primary: 0xf5f5f5,
    text_secondary: 0xf5f5f5a8,
    text_tertiary: 0xf5f5f58a,
    text_quaternary: 0xf5f5f561,
    text_on_primary: 0xf5f5f5,
    text_inverted: 0x121212,
    icon_primary: 0xf5f5f5e6,
    icon_secondary: 0xf5f5f5a3,
    icon_tertiary: 0xf5f5f580,
    icon_quaternary: 0xf5f5f54d,
    border_primary: 0xf5f5f538,
    border_secondary: 0xf5f5f51a,
    border_tertiary: 0xf5f5f50f,
    border_quaternary: 0xf5f5f50a,
    shadow_control: 0x00000052,
    shadow_card: 0x0000003d,
    shadow_inline_ambient: 0x0000005c,
    shadow_inline_key: 0x0000003d,
    shadow_popover_ambient: 0x0000007a,
    shadow_popover_key: 0x00000052,
    shadow_modal_ambient: 0x0000008f,
    shadow_modal_key: 0x0000005c,
    shadow_ring: 0xf5f5f51f,
    accent_primary: 0x116dd2,
    accent_selection: 0x116dd247,
    danger_primary: 0xcf2b35,
    danger_primary_hover: 0xf73643,
    danger_secondary: 0xfc2c3e12,
    danger_text: 0xff6463,
    success_primary: 0x0e9f5a,
    warn_primary: 0xc8770c,
    warn_secondary: 0xf6941212,
    warn_text: 0xe28600,
};

pub const fn palette(appearance: Appearance) -> Palette {
    match appearance {
        Appearance::Light => LIGHT,
        Appearance::Dark => DARK,
    }
}

pub const fn bot_accent(color: Color, appearance: Appearance) -> BotAccent {
    match (color, appearance) {
        (Color::Black | Color::Gray, Appearance::Light) => BotAccent {
            bubble_user: 0x1c1c1cff,
            cta_bg: 0x1680f3,
            cta_bg_hover: 0x126fd4,
            link_text: 0x0b6dd3,
        },
        (Color::Black | Color::Gray, Appearance::Dark) => BotAccent {
            bubble_user: 0xf5f5f52e,
            cta_bg: 0x116dd2,
            cta_bg_hover: 0x1784fb,
            link_text: 0x4d9bff,
        },
        (Color::Brown, Appearance::Light) => BotAccent {
            bubble_user: 0x86592eff,
            cta_bg: 0x9d6937,
            cta_bg_hover: 0x86592e,
            link_text: 0x996b42,
        },
        (Color::Brown, Appearance::Dark) => BotAccent {
            bubble_user: 0x8c5d31ff,
            cta_bg: 0x8c5d31,
            cta_bg_hover: 0xaa723d,
            link_text: 0xc59e7d,
        },
        (Color::Red, Appearance::Light) => BotAccent {
            bubble_user: 0xc82532ff,
            cta_bg: 0xe72e3b,
            cta_bg_hover: 0xc82532,
            link_text: 0xcd2834,
        },
        (Color::Red, Appearance::Dark) => BotAccent {
            bubble_user: 0xcf2b35ff,
            cta_bg: 0xcf2b35,
            cta_bg_hover: 0xf73643,
            link_text: 0xff6463,
        },
        (Color::Orange, Appearance::Light) => BotAccent {
            bubble_user: 0xd2550aff,
            cta_bg: 0xee620d,
            cta_bg_hover: 0xd2550a,
            link_text: 0xc14c00,
        },
        (Color::Orange, Appearance::Dark) => BotAccent {
            bubble_user: 0xcd5309ff,
            cta_bg: 0xcd5309,
            cta_bg_hover: 0xf4650e,
            link_text: 0xfe6600,
        },
        (Color::Yellow | Color::Lemon, Appearance::Light) => BotAccent {
            bubble_user: 0xc2730bff,
            cta_bg: 0xda830e,
            cta_bg_hover: 0xc2730b,
            link_text: 0xaa6300,
        },
        (Color::Yellow | Color::Lemon, Appearance::Dark) => BotAccent {
            bubble_user: 0xc8770cff,
            cta_bg: 0xc8770c,
            cta_bg_hover: 0xea8c10,
            link_text: 0xe28600,
        },
        (Color::Green, Appearance::Light) => BotAccent {
            bubble_user: 0x0d9655ff,
            cta_bg: 0x10ab61,
            cta_bg_hover: 0x0d9655,
            link_text: 0x00854a,
        },
        (Color::Green, Appearance::Dark) => BotAccent {
            bubble_user: 0x0e9f5aff,
            cta_bg: 0x0e9f5a,
            cta_bg_hover: 0x13bb6b,
            link_text: 0x00ba69,
        },
        (Color::Cyan, Appearance::Light) => BotAccent {
            bubble_user: 0x0d9381ff,
            cta_bg: 0x10a693,
            cta_bg_hover: 0x0d9381,
            link_text: 0x008273,
        },
        (Color::Cyan, Appearance::Dark) => BotAccent {
            bubble_user: 0x0e9886ff,
            cta_bg: 0x0e9886,
            cta_bg_hover: 0x12b39f,
            link_text: 0x00b7a2,
        },
        (Color::Blue, Appearance::Light) => BotAccent {
            bubble_user: 0x126fd4ff,
            cta_bg: 0x1680f3,
            cta_bg_hover: 0x126fd4,
            link_text: 0x0b6dd3,
        },
        (Color::Blue, Appearance::Dark) => BotAccent {
            bubble_user: 0x116dd2ff,
            cta_bg: 0x116dd2,
            cta_bg_hover: 0x1784fb,
            link_text: 0x4d9bff,
        },
        (Color::Violet, Appearance::Light) => BotAccent {
            bubble_user: 0x7442d1ff,
            cta_bg: 0x8351e4,
            cta_bg_hover: 0x7442d1,
            link_text: 0x7547d0,
        },
        (Color::Violet, Appearance::Dark) => BotAccent {
            bubble_user: 0x7845d7ff,
            cta_bg: 0x7845d7,
            cta_bg_hover: 0x8e59f8,
            link_text: 0xa582ff,
        },
        (Color::Magenta, Appearance::Light) => BotAccent {
            bubble_user: 0xc82779ff,
            cta_bg: 0xe52f8b,
            cta_bg_hover: 0xc82779,
            link_text: 0xc62378,
        },
        (Color::Magenta, Appearance::Dark) => BotAccent {
            bubble_user: 0xcf297eff,
            cta_bg: 0xcf297e,
            cta_bg_hover: 0xf63397,
            link_text: 0xff55a4,
        },
    }
}

pub const ICON_STROKE: f32 = 1.25;
pub const ICON_STROKE_BOLD: f32 = 2.0;

pub const WINDOW_WIDTH: f32 = 1040.0;
pub const WINDOW_HEIGHT: f32 = 760.0;
pub const WINDOW_MIN_WIDTH: f32 = 512.0;
pub const WINDOW_MIN_HEIGHT: f32 = 520.0;
pub const TRAFFIC_LIGHT_X: f32 = 16.0;
pub const TRAFFIC_LIGHT_Y: f32 = 15.0;
pub const TITLEBAR_HEIGHT: f32 = 52.0;

pub const CHAT_MIN_WIDTH: f32 = 424.0;
pub const SIDEBAR_DEFAULT_WIDTH: f32 = 240.0;
pub const SIDEBAR_MIN_WIDTH: f32 = 240.0;
pub const SIDEBAR_MAX_WIDTH: f32 = 400.0;
pub const SIDEBAR_RAIL_WIDTH: f32 = 88.0;
pub const SIDEBAR_SNAP_COLLAPSE: f32 = 210.0;
pub const SIDEBAR_SNAP_EXPAND: f32 = 220.0;
pub const SIDEBAR_RESIZER_WIDTH: f32 = 6.0;
pub const SIDEBAR_SPLITTER_WIDTH: f32 = 12.0;
pub const SIDEBAR_SPLITTER_OVERHANG: f32 = 5.0;
pub const SIDEBAR_EDGE_WIDTH: f32 = 1.0;
pub const SIDEBAR_HEADER_PAD_TOP: f32 = 12.0;
pub const SIDEBAR_HEADER_PAD_RIGHT: f32 = 16.0;
pub const SIDEBAR_HEADER_BUTTON_SIZE: f32 = 36.0;
pub const SIDEBAR_HEADER_BUTTON_GAP: f32 = 10.0;
pub const SIDEBAR_HEADER_ICON_SIZE: f32 = 16.0;
pub const SIDEBAR_TOOLTIP_GAP: f32 = 7.0;
pub const SIDEBAR_TOOLTIP_SLOT: f32 = 160.0;

pub const SEARCH_HEIGHT: f32 = 32.0;
pub const SEARCH_PAD_LEFT: f32 = 8.0;

pub const ROSTER_TOP: f32 = 70.0;
pub const ROSTER_PAD_X: f32 = 12.0;
pub const ROSTER_ROW_HEIGHT: f32 = 54.0;
pub const ROSTER_ROW_PITCH: f32 = 58.0;
pub const ROSTER_ROW_PAD_X: f32 = 6.0;
pub const ROSTER_ROW_GAP: f32 = 8.0;
pub const ROSTER_NAME_LINE_HEIGHT: f32 = 19.0;
pub const ROSTER_NAME_TOP: f32 = 10.0;
pub const ROSTER_AVATAR_SIZE: f32 = 40.0;
pub const ROSTER_AVATAR_PAINT: f32 = 36.0;
pub const RADIUS_SIDEBAR_ROW: f32 = 12.0;
pub const RADIUS_PINNED_TILE: f32 = 14.0;
pub const ROSTER_SECTION_PAD_X: f32 = 8.0;
pub const ROSTER_SECTION_PAD_TOP: f32 = 8.0;
pub const ROSTER_SECTION_PAD_BOTTOM: f32 = 6.0;
pub const ROSTER_HIDDEN_ROW_HEIGHT: f32 = 36.0;
pub const UNREAD_DOT_ROW: f32 = 8.0;
pub const UNREAD_DOT_PINNED: f32 = 10.0;
pub const STAR_BADGE_DISC: f32 = 16.0;
pub const STAR_BADGE_RING: f32 = 2.0;
pub const STAR_BADGE_GLYPH: f32 = 9.0;
pub const STAR_BADGE_OVERHANG: f32 = 2.0;
pub const STAR_BADGE_DISC_ROW: f32 = 12.0;
pub const STAR_BADGE_GLYPH_ROW: f32 = 7.0;

pub const PINNED_TILE_WIDTH: f32 = 95.0;
pub const PINNED_TILE_HEIGHT: f32 = 92.0;
pub const PINNED_AVATAR_SIZE: f32 = 56.0;
pub const PINNED_AVATAR_PAINT: f32 = 60.0;
pub const PINNED_TILE_PAD_TOP: f32 = 8.0;
pub const PINNED_TILE_PAD_X: f32 = 6.0;
pub const PINNED_NAME_GAP: f32 = 8.0;
pub const PINNED_GAP: f32 = 4.0;
pub const PINNED_BOTTOM_GAP: f32 = 16.0;
pub const PREVIEW_CARD_WIDTH: f32 = 240.0;
pub const PREVIEW_CARD_GAP: f32 = 8.0;
pub const PREVIEW_CARD_OFFSET_Y: f32 = 6.0;
pub const PREVIEW_CARD_PAD_X: f32 = 10.0;
pub const PREVIEW_CARD_PAD_TOP: f32 = 10.0;
pub const PREVIEW_CARD_PAD_BOTTOM: f32 = 8.0;
pub const PREVIEW_CARD_AVATAR_SIZE: f32 = 16.0;
pub const PREVIEW_CARD_LINE_HEIGHT: f32 = 20.0;
pub const PREVIEW_CARD_LINES: usize = 2;

pub const SIDEBAR_FOOTER_HEIGHT: f32 = 36.0;
pub const SIDEBAR_FOOTER_PAD_BOTTOM: f32 = 16.0;
pub const SIDEBAR_FOOTER_PAD_LEFT: f32 = 20.0;
pub const SIDEBAR_FOOTER_GAP: f32 = 8.0;
pub const SERVER_PILL_GAP: f32 = 8.0;
pub const SERVER_PILL_PAD_RIGHT: f32 = 12.0;

pub const RAIL_TOP: f32 = 48.0;
pub const RAIL_ITEM_WIDTH: f32 = 55.0;
pub const RAIL_PINNED_HEIGHT: f32 = 54.0;
pub const RAIL_ROW_HEIGHT: f32 = 55.0;
pub const RAIL_DIVIDER_GAP_ABOVE: f32 = 10.0;
pub const RAIL_DIVIDER_GAP_BELOW: f32 = 15.0;
pub const RAIL_STACK_BUTTON_SIZE: f32 = 28.0;
pub const RAIL_STACK_PITCH: f32 = 34.0;
pub const RAIL_PAD_BOTTOM: f32 = 8.0;
pub const SETTINGS_PLUG_ICON_SIZE: f32 = 16.0;
pub const SETTINGS_CLOSE_ICON_SIZE: f32 = 20.0;

pub const HEADER_BLOCK_PAD: f32 = 10.0;
pub const HEADER_RIGHT_GUTTER: f32 = 4.0;
pub const HEADER_PILL_HEIGHT: f32 = 40.0;
pub const HEADER_PILL_PAD_LEFT: f32 = 8.0;
pub const HEADER_PILL_PAD_RIGHT: f32 = 14.0;
pub const HEADER_PILL_GAP: f32 = 8.0;
pub const HEADER_AVATAR_SIZE: f32 = 24.0;
pub const HEADER_NAME_FONT_SIZE: f32 = 14.0;
pub const HEADER_NAME_LINE_HEIGHT: f32 = 20.0;
pub const HEADER_CHEVRON_SIZE: f32 = 14.0;

pub const DETAILS_DEFAULT_WIDTH: f32 = 320.0;
pub const DETAILS_MIN_WIDTH: f32 = 300.0;
pub const DETAILS_DRAG_CLOSE_WIDTH: f32 = 244.0;
pub const DETAILS_OVERLAY_INSET: f32 = 16.0;
pub const DETAILS_SPLITTER_WIDTH: f32 = 6.0;
pub const DETAILS_HEADER_INSET: f32 = 12.0;
pub const DETAILS_MANAGE_ICON_SIZE: f32 = 17.0;
pub const DETAILS_CLOSE_ICON_SIZE: f32 = 20.0;
pub const DETAILS_PAD_X: f32 = 16.0;
pub const DETAILS_AVATAR_SIZE: f32 = 64.0;
pub const DETAILS_AVATAR_TOP_GAP: f32 = 20.0;
pub const DETAILS_IDENTITY_GAP: f32 = 17.0;
pub const DETAILS_NAME_FONT_SIZE: f32 = 20.0;
pub const DETAILS_NAME_LINE_HEIGHT: f32 = 28.0;
pub const DETAILS_NAME_EDITOR_WIDTH: f32 = 200.0;
pub const DETAILS_NAME_EDITOR_PAD_X: f32 = 8.0;
pub const DETAILS_TAB_HEIGHT: f32 = 26.0;
pub const DETAILS_TAB_PAD_X: f32 = 8.0;
pub const DETAILS_TAB_GAP: f32 = 2.0;
pub const DETAILS_TABS_BOTTOM_GAP: f32 = 18.0;
pub const DETAILS_LABEL_HEIGHT: f32 = 20.0;
pub const DETAILS_LABEL_PAD_X: f32 = 12.0;
pub const DETAILS_LABEL_GAP: f32 = 10.0;
pub const DETAILS_SECTION_GAP: f32 = 20.0;
pub const DETAILS_CARD_PAD: f32 = 5.0;
pub const DETAILS_ROW_HEIGHT: f32 = 36.0;
pub const DETAILS_ROW_HEIGHT_TWO_LINE: f32 = 52.0;
pub const DETAILS_ROW_PAD_X: f32 = 12.0;
pub const DETAILS_ROW_GAP: f32 = 10.0;
pub const DETAILS_ROW_ICON_SIZE: f32 = 17.0;
pub const DETAILS_CHEVRON_SIZE: f32 = 12.0;
pub const DETAILS_THUMB_SIZE: f32 = 20.0;
pub const DETAILS_SKILL_CONTENT_MAX_HEIGHT: f32 = 180.0;
pub const DETAILS_SWITCH_WIDTH: f32 = 32.0;
pub const DETAILS_SWITCH_HEIGHT: f32 = 18.0;
pub const DETAILS_SWITCH_THUMB: f32 = 14.0;
pub const DETAILS_SWITCH_INSET: f32 = 2.0;
pub const CLOSE_ICON_SIZE: f32 = 12.0;
pub const ROUTINE_ROW_PAD_X: f32 = 8.0;
pub const ROUTINE_ROW_PAD_Y: f32 = 6.0;
pub const ROUTINE_ROW_GAP: f32 = 8.0;
pub const ROUTINE_ICON_SIZE: f32 = 14.0;
pub const ROUTINE_LIST_GAP: f32 = 2.0;

pub const PAGE_ROW_PAD_X: f32 = 12.0;
pub const PAGE_ROW_GAP: f32 = 12.0;

pub const BANNER_HEIGHT: f32 = 32.0;
pub const BANNER_PAD_X: f32 = 12.0;
pub const BANNER_GAP: f32 = 6.0;
pub const BANNER_DOT_SIZE: f32 = 6.0;

pub const CHAT_COLUMN_MAX_WIDTH: f32 = 768.0;
pub const CHAT_COLUMN_MARGIN: f32 = 16.0;
pub const TRANSCRIPT_PAD_TOP: f32 = 64.0;
pub const TRANSCRIPT_END_GAP: f32 = 16.0;
pub const TRANSCRIPT_TOP_FADE: f32 = 60.0;
pub const TRANSCRIPT_SAME_SENDER_GAP: f32 = 4.0;
pub const TRANSCRIPT_OVERDRAW: f32 = 200.0;
pub const TRANSCRIPT_PAGE_OVERLAP: f32 = 40.0;
pub const MARKDOWN_HEADINGS: [(f32, f32); 3] = [(17.0, 24.0), (15.0, 22.0), (14.0, 20.0)];
pub const MARKDOWN_PARAGRAPH_GAP_REMS: f32 = 0.625;

pub const BUBBLE_MAX_FRACTION: f32 = 0.80;
pub const BUBBLE_MAX_WIDTH: f32 = 560.0;
pub const BUBBLE_TRAY_RESERVE: f32 = 82.0;
pub const BUBBLE_PAD_X: f32 = 12.0;
pub const BUBBLE_PAD_Y: f32 = 7.0;
pub const DELIVERED_CAPTION_PAD_X: f32 = 4.0;
pub const DELIVERED_CAPTION_GAP: f32 = 4.0;

pub const SCROLL_BTN_SIZE: f32 = 32.0;
pub const SCROLL_BTN_ICON_SIZE: f32 = 16.0;
pub const SCROLL_BTN_THRESHOLD: f32 = 80.0;
pub const SCROLL_BTN_GAP: f32 = 8.0;
pub const SCROLL_BTN_RISE: f32 = 6.0;

pub const FOLD_ROW_PAD_X: f32 = 10.0;
pub const FOLD_ROW_PAD_Y: f32 = 6.0;
pub const FOLD_ROW_GAP: f32 = 6.0;
pub const FOLD_DETAIL_INDENT: f32 = 12.0;
pub const FOLD_CALL_GAP: f32 = 4.0;
pub const STATUS_DOT_SIZE: f32 = 6.0;

pub const ASK_PAD: f32 = 12.0;
pub const ASK_GAP: f32 = 10.0;
pub const ASK_CHOICE_GAP: f32 = 6.0;
pub const ASK_CHOICE_PAD_X: f32 = 12.0;
pub const ASK_CHOICE_PAD_Y: f32 = 5.0;

pub const COMPOSER_BOTTOM_INSET: f32 = 16.0;
pub const COMPOSER_COLLAPSED_HEIGHT: f32 = 44.0;
pub const COMPOSER_PAD_X: f32 = 8.0;
pub const COMPOSER_GAP: f32 = 8.0;
pub const COMPOSER_TEXT_TOP_PAD: f32 = 10.0;
pub const COMPOSER_TEXT_PAD_X: f32 = 12.0;
pub const COMPOSER_TEXT_ROW_GAP: f32 = 2.0;
pub const COMPOSER_BUTTON_SIZE: f32 = 28.0;
pub const COMPOSER_PLUS_SIZE: f32 = 12.0;
pub const COMPOSER_MENU_WIDTH: f32 = 200.0;
pub const COMPOSER_MENU_OFFSET: f32 = 4.0;
pub const COMPOSER_SEND_ICON_SIZE: f32 = 16.0;
pub const COMPOSER_STOP_ICON_SIZE: f32 = 10.0;
pub const COMPOSER_STOP_ICON_RADIUS: f32 = 2.0;
pub const COMPOSER_SEND_IDLE_FILL: u32 = 0xffffff;
pub const COMPOSER_SEND_IDLE_ICON: u32 = 0x00000066;
pub const COMPOSER_MAX_ROWS: usize = 6;

pub const EMPTY_AVATAR_SIZE: f32 = 64.0;
pub const EMPTY_CHAT_GAP: f32 = 12.0;
pub const EMPTY_TEXT_GAP: f32 = 4.0;

pub const CONNECT_CARD_WIDTH: f32 = 360.0;
pub const CONNECT_CARD_PAD: f32 = 24.0;
pub const CONNECT_CARD_GAP: f32 = 16.0;
pub const CONNECT_AVATAR_SIZE: f32 = 64.0;
pub const CONNECT_HEADER_GAP: f32 = 6.0;
pub const CONNECT_FIELD_GAP: f32 = 6.0;
pub const CONNECT_FIELD_HEIGHT: f32 = 36.0;
pub const CONNECT_FIELD_PAD_X: f32 = 10.0;
pub const CONNECT_BUTTON_HEIGHT: f32 = 32.0;
pub const DIALOG_BUTTON_GAP: f32 = 8.0;
pub const DISABLED_OPACITY: f32 = 0.4;

pub const SCROLLBAR_TRACK_WIDTH: f32 = 14.0;
pub const SCROLLBAR_THUMB_WIDTH: f32 = 6.0;
pub const SCROLLBAR_THUMB_RADIUS: f32 = 3.0;
pub const SCROLLBAR_THUMB_INSET: f32 = 4.0;

pub const TOOLTIP_PAD_X: f32 = 8.0;
pub const TOOLTIP_PAD_Y: f32 = 4.0;
pub const TOOLTIP_OFFSET_X: f32 = 8.0;
pub const TOOLTIP_DELAY: Duration = Duration::from_millis(500);
pub const TOOLTIP_FADE: Duration = Duration::from_millis(100);

pub const FONT_SIZE_XS: f32 = 12.0;
pub const LINE_HEIGHT_XS: f32 = 16.0;
pub const FONT_SIZE_SM: f32 = 13.0;
pub const LINE_HEIGHT_SM: f32 = 18.0;
pub const FONT_SIZE_BASE: f32 = 14.0;
pub const LINE_HEIGHT_BASE: f32 = 20.0;
pub const FONT_SIZE_LG: f32 = 15.0;
pub const LINE_HEIGHT_LG: f32 = 22.0;
pub const FONT_SIZE_XXL: f32 = 22.0;
pub const LINE_HEIGHT_XXL: f32 = 28.0;
pub const FONT_SIZE_EMOJI: f32 = 32.0;
pub const LINE_HEIGHT_EMOJI: f32 = 38.0;

pub const RADIUS_SM: f32 = 6.0;
pub const RADIUS_MD: f32 = 8.0;
pub const RADIUS_ROW: f32 = 10.0;
pub const RADIUS_OVERLAY: f32 = 16.0;
pub const RADIUS_BUBBLE: f32 = 18.0;
pub const RADIUS_COMPOSER_COLLAPSED: f32 = 22.0;
pub const RADIUS_COMPOSER_WRAPPED: f32 = 20.0;
pub const RADIUS_SETTINGS: f32 = 24.0;
pub const RADIUS_SETTINGS_CARD: f32 = 24.0;
pub const RADIUS_NAV_ROW: f32 = 8.0;
pub const RADIUS_CONTROL: f32 = 8.0;
pub const RADIUS_KEYCAP: f32 = 4.0;
pub const RADIUS_PALETTE: f32 = 24.0;
pub const RADIUS_PALETTE_ROW: f32 = 14.0;
pub const RADIUS_CARD: f32 = 12.0;

pub const BORDER_HAIRLINE: f32 = 0.5;
pub const BORDER_CONTROL: f32 = 1.0;

pub const DURATION_BUTTON_COLOR: Duration = Duration::from_millis(120);
pub const DURATION_SCROLL_BTN: Duration = Duration::from_millis(150);
pub const DURATION_DIALOG_OUT: Duration = Duration::from_millis(160);
pub const DURATION_DIALOG_IN: Duration = Duration::from_millis(200);
pub const DURATION_SIDEBAR: Duration = Duration::from_millis(200);
pub const DURATION_ROW_ENTER: Duration = Duration::from_millis(240);
pub const DURATION_DETAILS: Duration = Duration::from_millis(300);
pub const DURATION_COMPOSER: Duration = Duration::from_millis(300);
pub const DURATION_STOP_MORPH: Duration = Duration::from_millis(150);
pub const DURATION_SEND_FILL: Duration = Duration::from_millis(120);
pub const DURATION_CHAT_REVEAL: Duration = Duration::from_millis(180);

pub const ROUTINE_DIALOG_WIDTH: f32 = 420.0;
pub const ROUTINE_DIALOG_PAD: f32 = 20.0;
pub const ROUTINE_DIALOG_GAP: f32 = 12.0;
pub const MODEL_MENU_WIDTH: f32 = 260.0;
pub const MODEL_MENU_MAX_HEIGHT: f32 = 320.0;
pub const MENU_ROW_HEIGHT: f32 = 32.0;
pub const MENU_PAD: f32 = 6.0;
pub const MENU_GAP: f32 = 6.0;
pub const COMPOSER_ATTACH_CHIP_HEIGHT: f32 = 36.0;
pub const COMPOSER_ATTACH_THUMB_SIZE: f32 = 24.0;
pub const COMPOSER_REPLY_BAR_HEIGHT: f32 = 28.0;
pub const COMPOSER_SLASH_MAX_HEIGHT: f32 = 260.0;
pub const COMPOSER_MAX_ATTACHMENTS: usize = 6;

pub const BUTTON_PRESS_SCALE: f32 = 0.98;
pub const DIALOG_CLOSED_SCALE: f32 = 0.97;
pub const ROW_ENTER_RISE: f32 = 12.0;

pub const EASE_DECEL: Easing = Easing::CubicBezier {
    x1: 0.22,
    y1: 1.0,
    x2: 0.36,
    y2: 1.0,
};

pub const EASE_SLIDE: Easing = Easing::CubicBezier {
    x1: 0.2,
    y1: 0.0,
    x2: 0.0,
    y2: 1.0,
};

pub const EASE_ROW_ENTER: Easing = Easing::CubicBezier {
    x1: 0.23,
    y1: 1.0,
    x2: 0.32,
    y2: 1.0,
};

pub const EASE_EXIT: Easing = Easing::CubicBezier {
    x1: 0.4,
    y1: 0.0,
    x2: 1.0,
    y2: 1.0,
};

pub const COMPOSER_SPRING_STOPS: [(f32, f32); 31] = [
    (0.0, 0.0),
    (0.02, 0.01588),
    (0.04, 0.05618),
    (0.06, 0.11201),
    (0.08, 0.1768),
    (0.10, 0.2458),
    (0.12, 0.31562),
    (0.14, 0.38392),
    (0.16, 0.44914),
    (0.18, 0.51029),
    (0.20, 0.56683),
    (0.22, 0.61852),
    (0.24, 0.66534),
    (0.26, 0.70743),
    (0.28, 0.74501),
    (0.30, 0.77838),
    (0.32, 0.80788),
    (0.34, 0.83383),
    (0.36, 0.85658),
    (0.38, 0.87645),
    (0.40, 0.89376),
    (0.44, 0.92183),
    (0.48, 0.94282),
    (0.52, 0.95838),
    (0.56, 0.96984),
    (0.60, 0.97823),
    (0.64, 0.98435),
    (0.68, 0.98878),
    (0.72, 0.99198),
    (0.80, 0.99594),
    (1.0, 1.0),
];

pub fn chat_column_width(pane_width: f32) -> f32 {
    (pane_width - 2.0 * CHAT_COLUMN_MARGIN).clamp(0.0, CHAT_COLUMN_MAX_WIDTH)
}

pub fn composer_spring_easing() -> Easing {
    let stops = COMPOSER_SPRING_STOPS
        .into_iter()
        .map(|(input, output)| LinearStop::at(output, input));
    Easing::linear_stops(stops).unwrap_or(Easing::EaseOut)
}

pub fn control_shadows(palette: Palette) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: rgba(palette.shadow_control).into(),
        offset: point(px(0.0), px(1.0)),
        blur_radius: px(3.0),
        spread_radius: px(0.0),
        inset: false,
    }]
}

pub fn inline_shadows(palette: Palette) -> Vec<BoxShadow> {
    vec![
        BoxShadow {
            color: rgba(palette.shadow_ring).into(),
            offset: point(px(0.0), px(0.0)),
            blur_radius: px(0.0),
            spread_radius: px(1.0),
            inset: false,
        },
        BoxShadow {
            color: rgba(palette.shadow_inline_key).into(),
            offset: point(px(0.0), px(2.0)),
            blur_radius: px(4.0),
            spread_radius: px(-2.0),
            inset: false,
        },
        BoxShadow {
            color: rgba(palette.shadow_inline_ambient).into(),
            offset: point(px(0.0), px(4.0)),
            blur_radius: px(12.0),
            spread_radius: px(-1.0),
            inset: false,
        },
    ]
}

pub fn header_pill_shadows(palette: Palette) -> Vec<BoxShadow> {
    let mut shadows = vec![BoxShadow {
        color: rgba(palette.border_secondary).into(),
        offset: point(px(0.0), px(0.0)),
        blur_radius: px(0.0),
        spread_radius: px(BORDER_HAIRLINE),
        inset: true,
    }];
    shadows.extend(inline_shadows(palette));
    shadows
}

pub fn composer_shadows(palette: Palette) -> Vec<BoxShadow> {
    vec![
        BoxShadow {
            color: rgba(palette.shadow_card).into(),
            offset: point(px(0.0), px(1.0)),
            blur_radius: px(2.0),
            spread_radius: px(0.0),
            inset: false,
        },
        BoxShadow {
            color: rgba(palette.shadow_inline_key).into(),
            offset: point(px(0.0), px(2.0)),
            blur_radius: px(8.0),
            spread_radius: px(-1.0),
            inset: false,
        },
    ]
}

pub fn popover_shadows(palette: Palette) -> Vec<BoxShadow> {
    vec![
        BoxShadow {
            color: rgba(palette.shadow_ring).into(),
            offset: point(px(0.0), px(0.0)),
            blur_radius: px(0.0),
            spread_radius: px(1.0),
            inset: false,
        },
        BoxShadow {
            color: rgba(palette.shadow_popover_key).into(),
            offset: point(px(0.0), px(4.0)),
            blur_radius: px(6.0),
            spread_radius: px(-4.0),
            inset: false,
        },
        BoxShadow {
            color: rgba(palette.shadow_popover_ambient).into(),
            offset: point(px(0.0), px(10.0)),
            blur_radius: px(20.0),
            spread_radius: px(-3.0),
            inset: false,
        },
    ]
}

pub fn modal_shadows(palette: Palette) -> Vec<BoxShadow> {
    vec![
        BoxShadow {
            color: rgba(palette.shadow_ring).into(),
            offset: point(px(0.0), px(0.0)),
            blur_radius: px(0.0),
            spread_radius: px(1.0),
            inset: false,
        },
        BoxShadow {
            color: rgba(palette.shadow_modal_key).into(),
            offset: point(px(0.0), px(8.0)),
            blur_radius: px(12.0),
            spread_radius: px(-6.0),
            inset: false,
        },
        BoxShadow {
            color: rgba(palette.shadow_modal_ambient).into(),
            offset: point(px(0.0), px(20.0)),
            blur_radius: px(32.0),
            spread_radius: px(-5.0),
            inset: false,
        },
    ]
}

pub fn bubble_shadows(palette: Palette) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: rgba(palette.border_quaternary).into(),
        offset: point(px(0.0), px(0.0)),
        blur_radius: px(0.0),
        spread_radius: px(BORDER_HAIRLINE),
        inset: true,
    }]
}

pub const ACTIVITY_AVATAR_SIZE: f32 = 28.0;
pub const ACTIVITY_ROW_HEIGHT: f32 = 36.0;
pub const ACTIVITY_ROW_GAP: f32 = 10.0;
pub const ACTIVITY_ROW_PAD_X: f32 = 6.0;
pub const WORKING_BAND_PERIOD_S: f32 = 0.97;
pub const WORKING_BAND_TRAVEL_S: f32 = 0.85;
pub const WORKING_BAND_HALF_WIDTH: f32 = 0.2;

pub const STEP_LIST_GAP: f32 = 4.0;
pub const STEP_LIST_PAD: f32 = 8.0;
pub const STEP_ROW_MIN_HEIGHT: f32 = 30.0;
pub const STEP_ROW_PAD_X: f32 = 8.0;
pub const STEP_ROW_PAD_Y: f32 = 5.0;
pub const STEP_ROW_GAP: f32 = 8.0;
pub const STEP_ICON_SIZE: f32 = 14.0;

pub const BLOCK_GAP: f32 = 10.0;
pub const MESSAGE_SEGMENT_GAP: f32 = 12.0;
pub const CALLOUT_TITLE_GAP: f32 = 6.0;
pub const CALLOUT_ICON_GAP: f32 = 8.0;
pub const CALLOUT_ICON_SIZE: f32 = 16.0;
pub const BLOCK_RADIUS: f32 = 12.0;
pub const CODE_BLOCK_RADIUS: f32 = 10.0;
pub const CODE_BLOCK_PAD_X: f32 = 10.0;
pub const CODE_BLOCK_PAD_Y: f32 = 5.0;
pub const CODE_COPY_SIZE: f32 = 20.0;
pub const CODE_COPY_INSET: f32 = 6.0;
pub const CODE_COPY_ICON_SIZE: f32 = 12.0;
pub const CODE_PAD_X: f32 = 12.0;
pub const CODE_PAD_Y: f32 = 10.0;
pub const CODE_MAX_HEIGHT: f32 = 320.0;
pub const CODE_COLLAPSE_LINES: usize = 16;
pub const TABLE_CELL_PAD_X: f32 = 16.0;
pub const TABLE_CELL_PAD_Y: f32 = 12.0;
pub const TABLE_CARD_MAX_WIDTH: f32 = 686.0;
pub const TABLE_CARD_RADIUS: f32 = 20.0;
pub const TABLE_COL_MIN_WIDTH: f32 = 96.0;
pub const TABLE_DIVIDER: f32 = 1.0;
pub const TABLE_COPY_SIZE: f32 = 24.0;
pub const TABLE_COPY_INSET: f32 = 10.0;
pub const MERMAID_MAX_HEIGHT: f32 = 360.0;
pub const MERMAID_MODAL_MAX_W: f32 = 860.0;
pub const MERMAID_MODAL_MAX_H: f32 = 620.0;
pub const IMAGE_MAX_WIDTH: f32 = 320.0;
pub const IMAGE_UNKNOWN_ASPECT: f32 = 16.0 / 10.0;
pub const IMAGE_FAILED_ICON_SIZE: f32 = 20.0;
pub const DURATION_IMAGE_PULSE: Duration = Duration::from_millis(1400);
pub const IMAGE_ROW_HEIGHT: f32 = 192.0;
pub const IMAGE_ROW_GAP: f32 = 6.0;
pub const IMAGE_ROW_MAX_VISIBLE: usize = 3;
pub const LINK_CARD_MAX_WIDTH: f32 = 420.0;
pub const TASK_CHECKBOX_SIZE: f32 = 16.0;
pub const TASK_CHECKBOX_RADIUS: f32 = 4.0;
pub const CHIP_PAD_X: f32 = 6.0;
pub const CHIP_PAD_Y: f32 = 2.0;

pub const DATE_SEP_MARGIN_TOP: f32 = 14.0;
pub const DATE_SEP_MARGIN_BOTTOM: f32 = 8.0;
pub const UNREAD_DIVIDER_HEIGHT: f32 = 24.0;
pub const UNREAD_DIVIDER_MARGIN_TOP: f32 = 14.0;
pub const UNREAD_DIVIDER_MARGIN_BOTTOM: f32 = 8.0;
pub const SYSTEM_PILL_HEIGHT: f32 = 32.0;
pub const SYSTEM_PILL_PAD_X: f32 = 10.0;
pub const MESSAGE_AVATAR_SIZE: f32 = 24.0;

pub const HOVER_TRAY_GAP: f32 = 6.0;
pub const HOVER_TRAY_BTN_SIZE: f32 = 24.0;
pub const HOVER_TRAY_ICON_SIZE: f32 = 14.0;
pub const HOVER_TRAY_BTN_GAP: f32 = 2.0;
pub const HOVER_TRAY_DOT_SIZE: f32 = 2.5;
pub const HOVER_TRAY_DOT_GAP: f32 = 2.5;
pub const REACTION_CHIP_HEIGHT: f32 = 24.0;
pub const REACTION_CHIP_PAD_X: f32 = 7.0;
pub const REACTION_GAP: f32 = 4.0;
pub const CTX_MENU_WIDTH: f32 = 216.0;
pub const ATTACHMENT_THUMB_W: f32 = 128.0;
pub const ATTACHMENT_THUMB_H: f32 = 96.0;
pub const PALETTE_WIDTH: f32 = 560.0;
pub const PALETTE_INSET_Y: f32 = 60.0;
pub const PALETTE_MARGIN_X: f32 = 16.0;
pub const PALETTE_HEADER_PAD_TOP: f32 = 16.0;
pub const PALETTE_HEADER_PAD_BOTTOM: f32 = 16.0;
pub const PALETTE_HEADER_PAD_LEFT: f32 = 17.0;
pub const PALETTE_HEADER_PAD_RIGHT: f32 = 10.0;
pub const PALETTE_SEARCH_ICON_SIZE: f32 = 22.5;
pub const PALETTE_SEARCH_GAP: f32 = 10.5;
pub const PALETTE_INPUT_HEIGHT: f32 = 20.0;
pub const PALETTE_INPUT_FONT_SIZE: f32 = 15.0;
pub const PALETTE_LIST_INSET: f32 = 8.0;
pub const PALETTE_GROUP_GAP: f32 = 6.0;
pub const PALETTE_LABEL_HEIGHT: f32 = 28.0;
pub const PALETTE_LABEL_PAD_X: f32 = 8.0;
pub const PALETTE_ROW_HEIGHT: f32 = 48.0;
pub const PALETTE_ROW_SPACING: f32 = 2.0;
pub const PALETTE_ROW_PAD_X: f32 = 8.0;
pub const PALETTE_ROW_GAP: f32 = 8.0;
pub const PALETTE_LEADING_SLOT: f32 = 32.0;
pub const PALETTE_ICON_SIZE: f32 = 20.5;
pub const PALETTE_TITLE_LINE_HEIGHT: f32 = 18.0;
pub const PALETTE_SUBTITLE_FONT_SIZE: f32 = 13.0;
pub const PALETTE_SUBTITLE_LINE_HEIGHT: f32 = 16.0;

pub const SHORTCUTS_WIDTH: f32 = 580.0;
pub const SHORTCUTS_MAX_HEIGHT: f32 = 520.0;
pub const SHORTCUTS_PAD: f32 = 20.0;
pub const SHORTCUTS_COL_GAP: f32 = 24.0;
pub const SHORTCUTS_GROUP_GAP: f32 = 16.0;
pub const SHORTCUTS_ROW_HEIGHT: f32 = 30.0;
pub const SHORTCUTS_KEYCAP_PAD_X: f32 = 6.0;
pub const SHORTCUTS_KEYCAP_PAD_Y: f32 = 2.0;
pub const SHORTCUTS_SINGLE_COL_BREAKPOINT: f32 = 560.0;

pub const SETTINGS_WIDTH: f32 = 900.0;
pub const SETTINGS_HEIGHT: f32 = 668.0;
pub const SETTINGS_MODAL_MARGIN_X: f32 = 16.0;
pub const SETTINGS_MODAL_MARGIN_Y: f32 = 46.0;
pub const SETTINGS_NAV_WIDTH: f32 = 217.0;
pub const SETTINGS_NAV_COMPACT_WIDTH: f32 = 53.0;
pub const SETTINGS_NAV_BREAKPOINT: f32 = 640.0;
pub const SETTINGS_NAV_PAD_X: f32 = 12.0;
pub const SETTINGS_NAV_PAD_TOP: f32 = 14.0;
pub const SETTINGS_NAV_ROW_HEIGHT: f32 = 36.0;
pub const SETTINGS_NAV_ROW_GAP: f32 = 2.0;
pub const SETTINGS_NAV_ITEM_PAD_X: f32 = 12.0;
pub const SETTINGS_NAV_ICON_SIZE: f32 = 17.5;
pub const SETTINGS_NAV_ICON_SLOT: f32 = 16.0;
pub const SETTINGS_CLOSE_SIZE: f32 = 32.0;
pub const SETTINGS_CLOSE_TOP: f32 = 12.0;
pub const SETTINGS_CLOSE_RIGHT: f32 = 10.0;
pub const SETTINGS_CONTENT_PAD_X: f32 = 32.0;
pub const SETTINGS_CONTENT_PAD_TOP: f32 = 34.0;
pub const SETTINGS_TEXT_INSET: f32 = 16.0;
pub const SETTINGS_TITLE_FONT_SIZE: f32 = 20.0;
pub const SETTINGS_TITLE_LINE_HEIGHT: f32 = 26.0;
pub const SETTINGS_TITLE_GAP: f32 = 29.0;
pub const SETTINGS_SECTION_GAP: f32 = 23.0;
pub const SETTINGS_LABEL_GAP: f32 = 13.0;
pub const SETTINGS_ROW_HEIGHT: f32 = 60.0;
pub const SETTINGS_ROW_PAD_X: f32 = 15.0;
pub const SETTINGS_CONTROL_HEIGHT: f32 = 32.0;
pub const SETTINGS_TOGGLE_WIDTH: f32 = 40.0;
pub const SETTINGS_TOGGLE_HEIGHT: f32 = 24.0;
pub const SETTINGS_TOGGLE_KNOB: f32 = 20.0;
pub const SETTINGS_TOGGLE_PAD: f32 = 2.0;
pub const SETTINGS_DROPDOWN_PAD_LEFT: f32 = 8.0;
pub const SETTINGS_DROPDOWN_PAD_RIGHT: f32 = 5.0;
pub const SETTINGS_DROPDOWN_GAP: f32 = 4.0;
pub const SETTINGS_DROPDOWN_CHEVRON: f32 = 12.0;
pub const SETTINGS_DOCK_PREVIEW_GAP: f32 = 14.0;
pub const SETTINGS_DOCK_PREVIEW_SIZES: [u32; 3] = [64, 32, 16];
pub const KEYCAP_SIZE: f32 = 20.0;
pub const KEYCAP_GAP: f32 = 4.0;

pub const BANNER_RETRY_HEIGHT: f32 = 22.0;
pub const BANNER_RETRY_PAD_X: f32 = 8.0;

pub const CARD_MAX_WIDTH: f32 = 520.0;
pub const CARD_PAD_X: f32 = 16.0;
pub const CARD_PAD_Y: f32 = 14.0;
pub const CARD_SETTLED_PAD_X: f32 = 12.0;
pub const CARD_SETTLED_PAD_Y: f32 = 8.0;
pub const CARD_GAP: f32 = 10.0;
pub const CARD_SECTION_GAP: f32 = 8.0;
pub const CARD_BUTTON_HEIGHT: f32 = 32.0;
pub const CARD_BUTTON_PAD_X: f32 = 12.0;
pub const CARD_BUTTON_GAP: f32 = 8.0;
pub const CARD_CHOICE_ICON_GAP: f32 = 6.0;
pub const CARD_INPUT_HEIGHT: f32 = 34.0;
pub const CARD_ICON_SIZE: f32 = 16.0;
pub const CARD_BADGE_ICON_SIZE: f32 = 14.0;
pub const CHECKLIST_ROW_HEIGHT: f32 = 28.0;
pub const CHECKLIST_CHECK_SIZE: f32 = 16.0;
pub const CHECKLIST_GLYPH_SIZE: f32 = 10.0;
pub const CHECKLIST_CANCEL_GLYPH_SIZE: f32 = 8.0;
pub const FOCUS_RING_WIDTH: f32 = 2.0;
pub const FOCUS_RING_LIGHT: u32 = 0x1e86fc;
pub const FOCUS_RING_DARK: u32 = 0x1884fc;
pub const SHIMMER_PERIOD_S: f32 = 1.6;
pub const SHIMMER_MIN_OPACITY: f32 = 0.55;
pub const CARD_TOGGLE_PAD_X: f32 = 6.0;
pub const CARD_TOGGLE_PAD_Y: f32 = 4.0;

pub const CHAT_SUBROW_INDENT: f32 = 24.0;
pub const CHAT_SUBROW_HEIGHT: f32 = 32.0;
pub const CHAT_SUBROW_PAD_X: f32 = 8.0;
pub const CHAT_SUBROW_GAP: f32 = 6.0;
pub const CHAT_SUBROW_SPACING: f32 = 2.0;
pub const CHAT_DOT_SIZE: f32 = 7.0;
pub const CHAT_PIN_ICON_SIZE: f32 = 12.0;

pub const MENU_WIDTH: f32 = 202.0;
pub const MENU_PINNED_WIDTH: f32 = 212.0;
pub const MENU_SERVER_WIDTH: f32 = 244.0;
pub const MENU_SUBMENU_WIDTH: f32 = 180.0;
pub const MENU_ITEM_GAP: f32 = 2.0;
pub const MENU_SEPARATOR_HEIGHT: f32 = 11.0;
pub const MENU_SEPARATOR_LINE_TOP: f32 = 5.0;
pub const MENU_ROW_PAD_X: f32 = 12.0;
pub const MENU_ROW_GAP: f32 = 4.0;
pub const MENU_ICON_SIZE: f32 = 16.0;
pub const MENU_POINTER_OFFSET_X: f32 = 1.0;
pub const MENU_POINTER_OFFSET_Y: f32 = -6.0;
pub const MENU_ANCHOR_GAP: f32 = 4.0;
pub const MENU_VIEWPORT_MARGIN: f32 = 8.0;
pub const RADIUS_MENU: f32 = 16.0;
pub const RADIUS_MENU_ITEM: f32 = 10.0;

pub const RAIL_POPOVER_WIDTH: f32 = 224.0;
pub const RAIL_POPOVER_OFFSET_X: f32 = 8.0;
pub const RAIL_POPOVER_PAD: f32 = 8.0;

pub const DROP_INDICATOR_HEIGHT: f32 = 2.0;
pub const PIN_DROP_ZONE_HEIGHT: f32 = 52.0;
pub const DRAG_GHOST_WIDTH: f32 = 82.0;
pub const DRAG_GHOST_HEIGHT: f32 = 80.0;
pub const DRAG_GHOST_AVATAR: f32 = 48.0;
pub const DRAG_GHOST_PAD_TOP: f32 = 6.0;
pub const DRAG_SOURCE_OPACITY: f32 = 0.35;
pub const HIDDEN_DROP_HEIGHT: f32 = 30.0;
pub const HIDDEN_DROP_GAP: f32 = 10.0;
pub const DURATION_DRAG_SLIDE: Duration = Duration::from_millis(220);
pub const SECTION_CHEVRON_SIZE: f32 = 12.0;
pub const SECTION_HEADER_GAP: f32 = 4.0;

pub const DIALOG_WIDTH: f32 = 440.0;
pub const RADIUS_DIALOG: f32 = 20.0;
pub const DIALOG_PAD_X: f32 = 16.0;
pub const DIALOG_PAD_TOP: f32 = 20.0;
pub const DIALOG_PAD_BOTTOM: f32 = 15.0;
pub const DIALOG_TITLE_HEIGHT: f32 = 25.0;
pub const DIALOG_TITLE_SIZE: f32 = 17.0;
pub const DIALOG_CLOSE_SIZE: f32 = 32.0;
pub const DIALOG_CLOSE_TOP: f32 = -4.0;
pub const DIALOG_PREVIEW_SIZE: f32 = 112.0;
pub const DIALOG_PREVIEW_GAP: f32 = 19.0;
pub const DIALOG_LABEL_INSET: f32 = 16.0;
pub const DIALOG_LABEL_GAP: f32 = 5.0;
pub const DIALOG_FIELD_HEIGHT: f32 = 36.0;
pub const DIALOG_FIELD_PAD_X: f32 = 16.0;
pub const DIALOG_FIELD_GAP: f32 = 13.0;
pub const DIALOG_AVATAR_LABEL_GAP: f32 = 6.0;
pub const DIALOG_AVATAR_CARD_HEIGHT: f32 = 186.0;
pub const DIALOG_AVATAR_CARD_PAD_X: f32 = 16.0;
pub const DIALOG_AVATAR_CARD_PAD_TOP: f32 = 12.0;
pub const DIALOG_SHAPE_ROW_GAP: f32 = 8.0;
pub const DIALOG_HAIRLINE_GAP_ABOVE: f32 = 15.0;
pub const DIALOG_HAIRLINE_GAP_BELOW: f32 = 13.0;
pub const DIALOG_FOOTER_GAP: f32 = 21.0;
pub const DIALOG_BUTTON_WIDTH: f32 = 200.0;
pub const DIALOG_BUTTON_HEIGHT: f32 = 33.0;
pub const RADIUS_DIALOG_FIELD: f32 = 12.0;
pub const DIALOG_EXTRAS_GAP: f32 = 12.0;
pub const EXTRA_CHIP_HEIGHT: f32 = 28.0;
pub const EXTRA_CHIP_PAD_X: f32 = 12.0;
pub const EXTRA_CHIP_GAP: f32 = 6.0;
pub const PICKER_SHAPE_CELL: f32 = 48.0;
pub const PICKER_SHAPE_GAP: f32 = 20.0 / 3.0;
pub const PICKER_SHAPE_AVATAR: f32 = 36.0;
pub const PICKER_COLOR_CELL: f32 = 28.0;
pub const PICKER_COLOR_GAP: f32 = 40.0 / 11.0;
pub const PICKER_COLOR_SWATCH: f32 = 22.0;
pub const PICKER_RING_WIDTH: f32 = 1.5;
pub const PICKER_HALO_SCALE: f32 = 1.22;
