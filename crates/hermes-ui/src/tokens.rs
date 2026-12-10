use gpui_kit::*;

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
    pub panel: u32,
    pub sidebar: u32,
    pub board: u32,
    pub card: u32,
    pub ink: u32,
    pub ink_60: u32,
    pub ink_40: u32,
    pub ink_30: u32,
    pub ink_15: u32,
    pub ink_10: u32,
    pub ink_solid: u32,
    pub on_ink: u32,
    pub primary: u32,
    pub on_primary: u32,
    pub working_pill_bg: u32,
    pub bubble_user: u32,
    pub bubble_bot: u32,
    pub on_bubble: u32,
    pub selected: u32,
    pub hover: u32,
    pub control_fill: u32,
    pub composer_bg: u32,
    pub scrollbar_thumb: u32,
    pub brand: u32,
    pub success: u32,
    pub danger: u32,
    pub warning: u32,
    pub selection_bg: u32,
    pub banner_connecting_bg: u32,
    pub banner_connecting_ink: u32,
    pub banner_offline_bg: u32,
    pub banner_offline_ink: u32,
}

pub const LIGHT: Palette = Palette {
    panel: 0xfefefc,
    sidebar: 0xf9f8f7,
    board: 0xf2f0ee,
    card: 0xe7e5e3,
    ink: 0x2c2c2b,
    ink_60: 0x2c2c2b99,
    ink_40: 0x2c2c2b66,
    ink_30: 0x2c2c2b4c,
    ink_15: 0x2c2c2b26,
    ink_10: 0x2c2c2b1a,
    ink_solid: 0x0a0a0a,
    on_ink: 0xfefefc,
    primary: 0x0a0a0a,
    on_primary: 0xfefefc,
    working_pill_bg: 0x0a0a0a12,
    bubble_user: 0x0a0a0a,
    bubble_bot: 0xe7e5e3,
    on_bubble: 0xfefefc,
    selected: 0x2b1c0012,
    hover: 0x3b14000d,
    control_fill: 0x3b14000d,
    composer_bg: 0xfefefc,
    scrollbar_thumb: 0x7777772b,
    brand: 0x1084fe,
    success: 0x05a95f,
    danger: 0xff263c,
    warning: 0xff6700,
    selection_bg: 0x1084fe33,
    banner_connecting_bg: 0xfff6e8,
    banner_connecting_ink: 0xc27400,
    banner_offline_bg: 0xffebed,
    banner_offline_ink: 0xc21d2e,
};

pub const DARK: Palette = Palette {
    panel: 0x181716,
    sidebar: 0x181716,
    board: 0x181716,
    card: 0x2b2a29,
    ink: 0xfcfcfc,
    ink_60: 0xfcfcfc99,
    ink_40: 0xfcfcfc66,
    ink_30: 0xfcfcfc4c,
    ink_15: 0xfcfcfc26,
    ink_10: 0xfcfcfc1a,
    ink_solid: 0x2b2927,
    on_ink: 0xfcfcfc,
    primary: 0xffffff,
    on_primary: 0x201f1d,
    working_pill_bg: 0xffffff12,
    bubble_user: 0x5a5958,
    bubble_bot: 0x2b2a29,
    on_bubble: 0xfcfcfc,
    selected: 0xffffff1a,
    hover: 0xffffff0e,
    control_fill: 0xffffff0e,
    composer_bg: 0x201f1d,
    scrollbar_thumb: 0x7777772b,
    brand: 0x1084fe,
    success: 0x00c972,
    danger: 0xff263c,
    warning: 0xff6700,
    selection_bg: 0x1084fe4d,
    banner_connecting_bg: 0x433321,
    banner_connecting_ink: 0xe0b388,
    banner_offline_bg: 0x452623,
    banner_offline_ink: 0xe78f8a,
};

pub const SHADOW_RING: u32 = 0xe4e4e40a;
pub const SHADOW_COMPOSER_NEAR: u32 = 0x0000000f;
pub const SHADOW_COMPOSER_FAR: u32 = 0x0000000d;

pub const WINDOW_WIDTH: f32 = 1024.0;
pub const WINDOW_HEIGHT: f32 = 768.0;
pub const WINDOW_MIN_WIDTH: f32 = 704.0;
pub const WINDOW_MIN_HEIGHT: f32 = 480.0;
pub const WINDOW_RADIUS: f32 = 16.0;

pub const SIDEBAR_WIDTH: f32 = 280.0;
pub const TITLE_BAR_HEIGHT: f32 = 44.0;
pub const TITLE_BAR_PAD_X: f32 = 12.0;
pub const TRAFFIC_LIGHT_X: f32 = 14.0;
pub const TRAFFIC_LIGHT_Y: f32 = 15.0;
pub const ICON_BUTTON_SIZE: f32 = 28.0;
pub const ICON_BUTTON_RADIUS: f32 = 8.0;
pub const PLUS_ICON_SIZE: f32 = 12.0;
pub const MONITOR_ICON_WIDTH: f32 = 13.0;
pub const MONITOR_ICON_HEIGHT: f32 = 12.0;
pub const CLOSE_ICON_SIZE: f32 = 10.0;

pub const SEARCH_OUTER_PAD_X: f32 = 12.0;
pub const SEARCH_OUTER_PAD_TOP: f32 = 4.0;
pub const SEARCH_HEIGHT: f32 = 32.0;
pub const SEARCH_RADIUS: f32 = 8.0;
pub const SEARCH_PAD_LEFT: f32 = 8.0;
pub const SEARCH_PAD_RIGHT: f32 = 4.0;
pub const SEARCH_GAP: f32 = 4.0;
pub const SEARCH_ICON_SIZE: f32 = 13.0;

pub const ROSTER_TOP_MARGIN: f32 = 8.0;
pub const ROSTER_PAD_X: f32 = 12.0;
pub const ROSTER_ROW_GAP: f32 = 4.0;
pub const ROSTER_ROW_HEIGHT: f32 = 54.0;
pub const ROSTER_ROW_PAD: f32 = 8.0;
pub const ROSTER_ROW_RADIUS: f32 = 10.0;
pub const ROSTER_AVATAR_SIZE: f32 = 36.0;
pub const ROSTER_SECTION_PAD_X: f32 = 8.0;
pub const ROSTER_SECTION_PAD_TOP: f32 = 8.0;
pub const ROSTER_SECTION_PAD_BOTTOM: f32 = 6.0;
pub const UNREAD_MARK_SIZE: f32 = 8.0;

pub const FOOTER_PAD: f32 = 12.0;
pub const FOOTER_GAP: f32 = 2.0;
pub const FOOTER_ROW_PAD: f32 = 6.0;
pub const FOOTER_ROW_GAP: f32 = 8.0;
pub const FOOTER_ICON_SIZE: f32 = 28.0;
pub const PLUG_ICON_WIDTH: f32 = 9.0;
pub const PLUG_ICON_HEIGHT: f32 = 14.0;
pub const PERSON_ICON_SIZE: f32 = 14.0;

pub const INSPECTOR_WIDTH: f32 = 320.0;
pub const INSPECTOR_PAD_X: f32 = 12.0;
pub const INSPECTOR_AVATAR_SIZE: f32 = 64.0;
pub const INSPECTOR_IDENTITY_GAP: f32 = 8.0;
pub const INSPECTOR_IDENTITY_PAD_Y: f32 = 16.0;
pub const ROUTINE_ROW_PAD_X: f32 = 8.0;
pub const ROUTINE_ROW_PAD_Y: f32 = 6.0;
pub const ROUTINE_ROW_GAP: f32 = 8.0;
pub const ROUTINE_ROW_RADIUS: f32 = 8.0;
pub const ROUTINE_ICON_SIZE: f32 = 14.0;
pub const ROUTINE_HEADING_PAD_TOP: f32 = 8.0;
pub const ROUTINE_HEADING_PAD_BOTTOM: f32 = 6.0;
pub const ROUTINE_LIST_GAP: f32 = 2.0;

pub const PAGE_PAD_X: f32 = 20.0;
pub const PAGE_PAD_Y: f32 = 16.0;
pub const PAGE_MAX_WIDTH: f32 = 560.0;
pub const PAGE_ROW_HEIGHT: f32 = 44.0;
pub const PAGE_ROW_PAD_X: f32 = 12.0;
pub const PAGE_ROW_GAP: f32 = 12.0;
pub const PAGE_GROUP_RADIUS: f32 = 10.0;
pub const PILL_PAD_X: f32 = 8.0;
pub const PILL_PAD_Y: f32 = 2.0;

pub const DIALOG_SCRIM: u32 = 0x00000033;
pub const DIALOG_BUTTON_GAP: f32 = 8.0;

pub const CHAT_HEADER_HEIGHT: f32 = 44.0;
pub const CHAT_HEADER_PAD_X: f32 = 8.0;
pub const CHAT_HEADER_PILL_PAD_X: f32 = 6.0;
pub const CHAT_HEADER_PILL_PAD_Y: f32 = 4.0;
pub const CHAT_HEADER_PILL_GAP: f32 = 4.0;
pub const CHAT_HEADER_AVATAR_SIZE: f32 = 20.0;

pub const BANNER_HEIGHT: f32 = 32.0;
pub const BANNER_PAD_X: f32 = 12.0;
pub const BANNER_GAP: f32 = 6.0;
pub const BANNER_DOT_SIZE: f32 = 6.0;

pub const TRANSCRIPT_PAD_X: f32 = 20.0;
pub const TRANSCRIPT_PAD_TOP: f32 = 20.0;
pub const TRANSCRIPT_PAD_BOTTOM: f32 = 24.0;
pub const TRANSCRIPT_ROW_GAP: f32 = 16.0;
pub const TRANSCRIPT_STACK_GAP: f32 = 4.0;
pub const MARKDOWN_HEADINGS: [(f32, f32); 3] = [(18.0, 24.0), (16.0, 22.0), (14.0, 20.0)];
pub const MARKDOWN_PARAGRAPH_GAP_REMS: f32 = 0.5;
pub const TRANSCRIPT_OVERDRAW: f32 = 200.0;

pub const BUBBLE_PAD_X: f32 = 12.0;
pub const BUBBLE_PAD_Y: f32 = 8.0;
pub const BUBBLE_RADIUS: f32 = 16.0;
pub const BUBBLE_RADIUS_SINGLE: f32 = 18.0;
pub const BUBBLE_RADIUS_STACKED: f32 = 6.0;
pub const BUBBLE_MAX_FRACTION: f32 = 0.78;
pub const BUBBLE_MAX_WIDTH: f32 = 680.0;
pub const DELIVERED_CAPTION_PAD_X: f32 = 4.0;
pub const DELIVERED_CAPTION_GAP: f32 = 4.0;

pub const FOLD_ROW_RADIUS: f32 = 8.0;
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

pub const COMPOSER_INSET_X: f32 = 20.0;
pub const COMPOSER_TOP_OFFSET: f32 = 4.0;
pub const COMPOSER_BOTTOM_OFFSET: f32 = 12.0;
pub const COMPOSER_MIN_HEIGHT: f32 = 44.0;
pub const COMPOSER_RADIUS: f32 = 22.0;
pub const COMPOSER_PAD_X: f32 = 8.0;
pub const COMPOSER_PAD_Y: f32 = 8.0;
pub const COMPOSER_GAP: f32 = 8.0;
pub const COMPOSER_BUTTON_SIZE: f32 = 28.0;
pub const COMPOSER_PLUS_SIZE: f32 = 14.0;
pub const COMPOSER_SEND_ICON_SIZE: f32 = 14.0;
pub const COMPOSER_STOP_ICON_SIZE: f32 = 10.0;
pub const COMPOSER_STOP_ICON_RADIUS: f32 = 2.0;
pub const COMPOSER_MIN_ROWS: usize = 1;
pub const COMPOSER_MAX_ROWS: usize = 6;

pub const WORKING_PILL_PAD_X: f32 = 12.0;
pub const WORKING_PILL_PAD_Y: f32 = 8.0;
pub const WORKING_DOTS_ROW_HEIGHT: f32 = 20.0;
pub const WORKING_DOT_SIZE: f32 = 6.0;
pub const WORKING_DOT_GAP: f32 = 4.0;
pub const WORKING_DOT_COUNT: usize = 3;
pub const WORKING_DOT_PERIOD_S: f32 = 1.3;
pub const WORKING_DOT_STAGGER_S: f32 = 0.18;
pub const WORKING_DOT_PEAK_FRAC: f32 = 0.25;
pub const WORKING_DOT_REST_FRAC: f32 = 0.55;
pub const WORKING_DOT_MIN_OPACITY: f32 = 0.35;
pub const WORKING_DOT_LIFT: f32 = 1.5;

pub const EMPTY_AVATAR_SIZE: f32 = 128.0;
pub const EMPTY_CHAT_GAP: f32 = 12.0;
pub const EMPTY_TEXT_GAP: f32 = 4.0;
pub const FONT_SIZE_TITLE: f32 = 20.0;
pub const LINE_HEIGHT_TITLE: f32 = 26.0;

pub const CONNECT_CARD_WIDTH: f32 = 360.0;
pub const CONNECT_CARD_PAD: f32 = 24.0;
pub const CONNECT_CARD_GAP: f32 = 16.0;
pub const CONNECT_AVATAR_SIZE: f32 = 64.0;
pub const CONNECT_HEADER_GAP: f32 = 6.0;
pub const CONNECT_FIELD_GAP: f32 = 6.0;
pub const CONNECT_FIELD_HEIGHT: f32 = 36.0;
pub const CONNECT_FIELD_PAD_X: f32 = 10.0;
pub const CONNECT_BUTTON_HEIGHT: f32 = 36.0;
pub const DISABLED_OPACITY: f32 = 0.4;

pub const SCROLLBAR_TRACK_WIDTH: f32 = 16.0;
pub const SCROLLBAR_THUMB_WIDTH: f32 = 6.0;
pub const SCROLLBAR_THUMB_RADIUS: f32 = 3.0;
pub const SCROLLBAR_THUMB_INSET: f32 = 5.0;

pub const FONT_SIZE_BODY: f32 = 14.0;
pub const LINE_HEIGHT_BODY: f32 = 20.0;
pub const FONT_SIZE_SUB: f32 = 13.0;
pub const LINE_HEIGHT_SUB: f32 = 18.0;
pub const FONT_SIZE_META: f32 = 12.0;
pub const LINE_HEIGHT_META: f32 = 16.0;

pub const HAIRLINE: f32 = 1.0;
pub const SUBTLE_BORDER: f32 = 0.5;
pub const ICON_STROKE: f32 = 1.5;

pub const fn palette(appearance: Appearance) -> Palette {
    match appearance {
        Appearance::Light => LIGHT,
        Appearance::Dark => DARK,
    }
}

pub fn composer_shadows() -> Vec<BoxShadow> {
    vec![
        BoxShadow {
            color: rgba(SHADOW_RING).into(),
            offset: point(px(0.0), px(0.0)),
            blur_radius: px(0.0),
            spread_radius: px(1.0),
            inset: false,
        },
        BoxShadow {
            color: rgba(SHADOW_COMPOSER_NEAR).into(),
            offset: point(px(0.0), px(2.0)),
            blur_radius: px(4.0),
            spread_radius: px(-2.0),
            inset: false,
        },
        BoxShadow {
            color: rgba(SHADOW_COMPOSER_FAR).into(),
            offset: point(px(0.0), px(4.0)),
            blur_radius: px(12.0),
            spread_radius: px(-1.0),
            inset: false,
        },
    ]
}
