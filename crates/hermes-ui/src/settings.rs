use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::{
    base::motion::{MotionStatus, Transition, TransitionState},
    prelude::FluentBuilder as _,
    *,
};
use hermes_avatar::{DockBody, DockColor, DockEdge, DockIcon};
use hermes_core::Link;

use crate::context_menu::{
    ContextMenuState, MenuAnchor, MenuEntry, MenuSection, SubmenuEntry, context_menu_overlay,
};
use crate::icon::{Icon, icon};
use crate::motion::{RoundButton, round_button};
use crate::sidebar::{BoundsHandler, ClickHandler};
use crate::tokens::px;
use crate::tokens::{self, Appearance, Palette};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemeMode {
    pub const fn label(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }

    pub const fn resolve(self, system: Appearance) -> Appearance {
        match self {
            Self::System => system,
            Self::Light => Appearance::Light,
            Self::Dark => Appearance::Dark,
        }
    }

    pub const fn toggle_from(self, resolved: Appearance) -> Self {
        match (self, resolved) {
            (Self::Dark, _) | (Self::System, Appearance::Dark) => Self::Light,
            (Self::Light, _) | (Self::System, Appearance::Light) => Self::Dark,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AccentMode {
    #[default]
    Bot,
    Fixed,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SendKey {
    #[default]
    Enter,
    CmdEnter,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum BusySend {
    #[default]
    Interrupt,
    Queue,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UserPrefs {
    pub theme: ThemeMode,
    pub accent: AccentMode,
    pub send_key: SendKey,
    pub busy_send: BusySend,
    pub notifications: bool,
    pub notification_sound: bool,
    pub zoom: f32,
    pub dock_icon: DockIcon,
}

impl Default for UserPrefs {
    fn default() -> Self {
        Self {
            theme: ThemeMode::System,
            accent: AccentMode::Bot,
            send_key: SendKey::Enter,
            busy_send: BusySend::Interrupt,
            notifications: true,
            notification_sound: true,
            zoom: tokens::ZOOM_DEFAULT,
            dock_icon: DockIcon::default(),
        }
    }
}

pub type UserPrefsHandler = Rc<dyn Fn(UserPrefs, &mut Window, &mut App)>;
pub(crate) type SettingsTabHandler = Rc<dyn Fn(SettingsTab, &mut Window, &mut App)>;
pub(crate) type MenuOpenHandler = Rc<dyn Fn(ContextMenuState, &mut Window, &mut App)>;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SettingsTab {
    #[default]
    General,
    Notifications,
    Connection,
    About,
}

impl SettingsTab {
    pub const ALL: [Self; 4] = [
        Self::General,
        Self::Notifications,
        Self::Connection,
        Self::About,
    ];

    pub const fn title(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Notifications => "Notifications",
            Self::Connection => "Connection",
            Self::About => "About",
        }
    }

    pub const fn slug(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Notifications => "notifications",
            Self::Connection => "connection",
            Self::About => "about",
        }
    }

    const fn icon(self) -> Icon {
        match self {
            Self::General => Icon::Gear,
            Self::Notifications => Icon::Bell,
            Self::Connection => Icon::Plug,
            Self::About => Icon::Info,
        }
    }
}

pub(crate) struct SettingsViewProps<'a> {
    pub tab: SettingsTab,
    pub prefs: UserPrefs,
    pub server: &'a str,
    pub link: Link,
    pub server_version: Option<&'a str>,
    pub appearance: Appearance,
    pub compact_nav: bool,
    pub on_tab: SettingsTabHandler,
    pub on_prefs: UserPrefsHandler,
    pub on_menu: MenuOpenHandler,
    pub on_reconnect: Option<ClickHandler>,
    pub on_sign_out: Option<ClickHandler>,
    pub on_close: Option<ClickHandler>,
}

pub(crate) struct SettingsModalSpec {
    pub tab: SettingsTab,
    pub prefs: UserPrefs,
    pub server: String,
    pub link: Link,
    pub server_version: Option<String>,
    pub appearance: Appearance,
    pub on_prefs: UserPrefsHandler,
    pub on_reconnect: Option<ClickHandler>,
    pub on_sign_out: Option<ClickHandler>,
    pub on_close: ClickHandler,
    pub on_exited: ClickHandler,
}

pub(crate) struct SettingsModal {
    tab: SettingsTab,
    prefs: UserPrefs,
    server: String,
    link: Link,
    server_version: Option<String>,
    appearance: Appearance,
    menu: Option<ContextMenuState>,
    open: bool,
    motion: TransitionState<f32>,
    focus_handle: FocusHandle,
    on_prefs: UserPrefsHandler,
    on_reconnect: Option<ClickHandler>,
    on_sign_out: Option<ClickHandler>,
    on_close: ClickHandler,
    on_exited: ClickHandler,
}

impl SettingsModal {
    pub(crate) fn new(
        spec: SettingsModalSpec,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        let motion = TransitionState::default();
        let _ = motion.sample(0.0, Transition::new(Duration::ZERO), window, cx);
        Self {
            tab: spec.tab,
            prefs: spec.prefs,
            server: spec.server,
            link: spec.link,
            server_version: spec.server_version,
            appearance: spec.appearance,
            menu: None,
            open: true,
            motion,
            focus_handle,
            on_prefs: spec.on_prefs,
            on_reconnect: spec.on_reconnect,
            on_sign_out: spec.on_sign_out,
            on_close: spec.on_close,
            on_exited: spec.on_exited,
        }
    }

    pub(crate) fn begin_close(&mut self, cx: &mut Context<Self>) {
        if !self.open {
            return;
        }
        self.open = false;
        cx.notify();
    }

    pub(crate) fn dismiss_menu(&mut self, cx: &mut Context<Self>) -> bool {
        let had_menu = self.menu.take().is_some();
        cx.notify();
        had_menu
    }

    pub(crate) fn set_tab(&mut self, tab: SettingsTab, cx: &mut Context<Self>) {
        self.tab = tab;
        cx.notify();
    }

    pub(crate) fn set_appearance(&mut self, appearance: Appearance, cx: &mut Context<Self>) {
        self.appearance = appearance;
        cx.notify();
    }

    pub(crate) fn sync(
        &mut self,
        prefs: UserPrefs,
        link: Link,
        server_version: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        self.prefs = prefs;
        self.link = link;
        self.server_version = server_version.map(str::to_owned);
        cx.notify();
    }
}

impl Render for SettingsModal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let policy = if self.open {
            Transition::new(tokens::DURATION_DIALOG_IN).easing(tokens::EASE_DECEL)
        } else {
            Transition::new(tokens::DURATION_DIALOG_OUT).easing(tokens::EASE_EXIT)
        };
        let target = if self.open { 1.0 } else { 0.0 };
        let sample = self.motion.sample(target, policy, window, cx);
        let progress = sample.value.clamp(0.0, 1.0);
        if !self.open && sample.status == MotionStatus::Finished {
            let on_exited = self.on_exited.clone();
            window.defer(cx, move |window, cx| on_exited(window, cx));
            return div().into_any_element();
        }

        let scale = if cx.reduce_motion() {
            1.0
        } else {
            tokens::DIALOG_CLOSED_SCALE + (1.0 - tokens::DIALOG_CLOSED_SCALE) * progress
        };
        let palette = tokens::palette(self.appearance);
        let viewport = tokens::unzoom_size(window.viewport_size());
        let win_w: f32 = viewport.width.into();
        let win_h: f32 = viewport.height.into();
        let base_w =
            tokens::SETTINGS_WIDTH.min((win_w - tokens::SETTINGS_MODAL_MARGIN_X * 2.0).max(320.0));
        let card_w = base_w * scale;
        let card_h =
            tokens::SETTINGS_HEIGHT.min((win_h - tokens::SETTINGS_MODAL_MARGIN_Y * 2.0).max(320.0));
        let compact_nav = base_w < tokens::SETTINGS_NAV_BREAKPOINT;

        let entity = cx.entity();
        let on_tab: SettingsTabHandler = Rc::new(move |tab, _, cx| {
            entity.update(cx, |this, cx| this.set_tab(tab, cx));
        });
        let prefs_entity = cx.entity();
        let emit_prefs = self.on_prefs.clone();
        let on_prefs: UserPrefsHandler = Rc::new(move |prefs, window, cx| {
            prefs_entity.update(cx, |this, cx| {
                this.prefs = prefs;
                cx.notify();
            });
            emit_prefs(prefs, window, cx);
        });
        let menu_entity = cx.entity();
        let on_menu: MenuOpenHandler = Rc::new(move |menu, _, cx| {
            menu_entity.update(cx, |this, cx| {
                this.menu = Some(menu);
                cx.notify();
            });
        });
        let body = settings_layout(
            SettingsViewProps {
                tab: self.tab,
                prefs: self.prefs,
                server: &self.server,
                link: self.link,
                server_version: self.server_version.as_deref(),
                appearance: self.appearance,
                compact_nav,
                on_tab,
                on_prefs,
                on_menu,
                on_reconnect: self.on_reconnect.clone(),
                on_sign_out: self.on_sign_out.clone(),
                on_close: Some(self.on_close.clone()),
            },
            window,
            cx,
        );

        let escape = self.on_close.clone();
        let dismiss = self.on_close.clone();
        let menu_el = self.menu.as_ref().map(|menu| {
            let entity = cx.entity();
            let on_dismiss: ClickHandler = Rc::new(move |_, cx| {
                entity.update(cx, |this, cx| {
                    this.menu = None;
                    cx.notify();
                });
            });
            div()
                .absolute()
                .inset_0()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(context_menu_overlay(
                    menu,
                    window.viewport_size(),
                    palette,
                    on_dismiss,
                    Rc::new(|_, _, _| {}),
                ))
        });

        div()
            .id("settings-modal")
            .test_support()
            .role(Role::Dialog)
            .aria_label("Settings")
            .track_focus(&self.focus_handle)
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(palette.bg_scrim))
            .opacity(progress)
            .capture_key_down(move |event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    escape(window, cx);
                }
            })
            .on_mouse_down(MouseButton::Left, move |_, window, cx| dismiss(window, cx))
            .child(
                div()
                    .id("settings-card")
                    .test_support()
                    .w(px(card_w))
                    .h(px(card_h))
                    .rounded(px(tokens::RADIUS_SETTINGS))
                    .bg(rgb(palette.bg_pane))
                    .shadow(tokens::modal_shadows(palette))
                    .overflow_hidden()
                    .flex()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(body),
            )
            .children(menu_el)
            .into_any_element()
    }
}

pub(crate) fn settings_layout(
    props: SettingsViewProps<'_>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let palette = tokens::palette(props.appearance);
    let nav_w = if props.compact_nav {
        tokens::SETTINGS_NAV_COMPACT_WIDTH
    } else {
        tokens::SETTINGS_NAV_WIDTH
    };

    let nav = div()
        .id("settings-nav")
        .test_support()
        .role(Role::Navigation)
        .w(px(nav_w))
        .h_full()
        .flex_shrink_0()
        .border_r(px(tokens::BORDER_CONTROL))
        .border_color(rgba(palette.border_secondary))
        .px(px(if props.compact_nav {
            8.0
        } else {
            tokens::SETTINGS_NAV_PAD_X
        }))
        .pt(px(tokens::SETTINGS_NAV_PAD_TOP))
        .flex()
        .flex_col()
        .gap(px(tokens::SETTINGS_NAV_ROW_GAP))
        .children(SettingsTab::ALL.into_iter().map(|tab| {
            nav_item(
                tab,
                tab == props.tab,
                props.compact_nav,
                palette,
                props.on_tab.clone(),
            )
        }));

    let close_btn = props.on_close.map(|on_close| {
        round_button(
            RoundButton {
                id: "settings-close",
                label: "Close settings".into(),
                size: tokens::SETTINGS_CLOSE_SIZE,
                bg: transparent_black(),
                hover_bg: rgba(palette.bg_hover).into(),
                shadows: Vec::new(),
                enabled: true,
            },
            icon(
                Icon::Close,
                tokens::SETTINGS_CLOSE_ICON_SIZE,
                tokens::SETTINGS_CLOSE_ICON_SIZE,
                rgba(palette.icon_secondary),
            ),
            Some(Box::new(move |window, cx| on_close(window, cx))),
            window,
            cx,
        )
    });

    let panel = match props.tab {
        SettingsTab::General => general_panel(props.prefs, palette, props.on_prefs, props.on_menu),
        SettingsTab::Notifications => notifications_panel(props.prefs, palette, props.on_prefs),
        SettingsTab::Connection => connection_panel(
            props.server,
            props.link,
            palette,
            props.on_reconnect,
            props.on_sign_out,
        ),
        SettingsTab::About => about_panel(props.server_version, palette),
    };

    let content = div()
        .id("settings-content")
        .test_support()
        .flex_1()
        .min_w_0()
        .h_full()
        .bg(rgb(palette.bg_pane))
        .overflow_y_scroll()
        .px(px(tokens::SETTINGS_CONTENT_PAD_X))
        .pt(px(tokens::SETTINGS_CONTENT_PAD_TOP))
        .pb(px(tokens::SETTINGS_CONTENT_PAD_X))
        .flex()
        .flex_col()
        .gap(px(tokens::SETTINGS_TITLE_GAP))
        .child(
            div()
                .id("settings-heading")
                .test_support()
                .px(px(tokens::SETTINGS_TEXT_INSET))
                .text_size(px(tokens::SETTINGS_TITLE_FONT_SIZE))
                .line_height(px(tokens::SETTINGS_TITLE_LINE_HEIGHT))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(palette.text_primary))
                .child(props.tab.title()),
        )
        .child(panel);

    div()
        .id("settings-layout")
        .test_support()
        .relative()
        .size_full()
        .flex()
        .flex_row()
        .child(nav)
        .child(content)
        .when_some(close_btn, |d, close| {
            d.child(
                div()
                    .absolute()
                    .top(px(tokens::SETTINGS_CLOSE_TOP))
                    .right(px(tokens::SETTINGS_CLOSE_RIGHT))
                    .child(close),
            )
        })
        .into_any_element()
}

fn nav_item(
    tab: SettingsTab,
    active: bool,
    compact: bool,
    palette: Palette,
    on_tab: SettingsTabHandler,
) -> impl IntoElement {
    let icon_color = if active {
        rgba(palette.icon_primary)
    } else {
        rgba(palette.icon_secondary)
    };
    let text_color = if active {
        Hsla::from(rgb(palette.text_primary))
    } else {
        Hsla::from(rgba(palette.text_secondary))
    };
    let icon_size = if tab.icon() == Icon::Plug {
        tokens::SETTINGS_PLUG_ICON_SIZE
    } else {
        tokens::SETTINGS_NAV_ICON_SIZE
    };
    div()
        .id(SharedString::from(format!("settings-tab-{}", tab.slug())))
        .test_support()
        .role(Role::Tab)
        .aria_label(tab.title())
        .aria_selected(active)
        .w_full()
        .h(px(tokens::SETTINGS_NAV_ROW_HEIGHT))
        .px(px(if compact {
            0.0
        } else {
            tokens::SETTINGS_NAV_ITEM_PAD_X
        }))
        .rounded(px(tokens::RADIUS_NAV_ROW))
        .cursor_pointer()
        .flex()
        .flex_row()
        .items_center()
        .when(compact, |d| d.justify_center())
        .gap(px(8.0))
        .when(active, |d| d.bg(rgba(palette.bg_active)))
        .when(!active, |d| d.hover(|s| s.bg(rgba(palette.bg_hover))))
        .on_click(move |_, window, cx| on_tab(tab, window, cx))
        .child(
            div()
                .size(px(tokens::SETTINGS_NAV_ICON_SLOT))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .child(icon(tab.icon(), icon_size, icon_size, icon_color)),
        )
        .when(!compact, |d| {
            d.child(
                div()
                    .text_size(px(tokens::FONT_SIZE_BASE))
                    .line_height(px(tokens::LINE_HEIGHT_BASE))
                    .when(active, |d| d.font_weight(FontWeight::MEDIUM))
                    .text_color(text_color)
                    .child(tab.title()),
            )
        })
}

fn section(title: &'static str, palette: Palette, card: Div) -> impl IntoElement {
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(tokens::SETTINGS_LABEL_GAP))
        .child(
            div()
                .px(px(tokens::SETTINGS_TEXT_INSET))
                .text_size(px(tokens::FONT_SIZE_SM))
                .line_height(px(tokens::LINE_HEIGHT_SM))
                .text_color(rgba(palette.text_secondary))
                .child(title),
        )
        .child(
            card.id(SharedString::from(format!("settings-card-{title}")))
                .test_support(),
        )
}

fn card_box(palette: Palette) -> Div {
    div()
        .w_full()
        .rounded(px(tokens::RADIUS_SETTINGS_CARD))
        .bg(rgb(palette.bg_elevated))
        .border(px(tokens::BORDER_CONTROL))
        .border_color(rgba(palette.border_secondary))
        .flex()
        .flex_col()
}

fn setting_row(
    first: bool,
    label: impl IntoElement,
    palette: Palette,
    control: impl IntoElement,
) -> Div {
    div()
        .w_full()
        .h(px(tokens::SETTINGS_ROW_HEIGHT))
        .px(px(tokens::SETTINGS_ROW_PAD_X))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(tokens::PAGE_ROW_GAP))
        .when(!first, |d| {
            d.border_t(px(tokens::BORDER_HAIRLINE))
                .border_color(rgba(palette.border_tertiary))
        })
        .child(
            div()
                .text_size(px(tokens::FONT_SIZE_BASE))
                .line_height(px(tokens::LINE_HEIGHT_BASE))
                .text_color(rgb(palette.text_primary))
                .child(label),
        )
        .child(control)
}

pub(crate) fn dropdown_button(
    id: &'static str,
    label: impl Into<SharedString>,
    palette: Palette,
    on_open: BoundsHandler,
) -> impl IntoElement {
    let bounds = Rc::new(Cell::new(Bounds::default()));
    let label: SharedString = label.into();
    let measured = bounds.clone();
    let button = div()
        .id(id)
        .test_support()
        .role(Role::Button)
        .aria_label(label.clone())
        .h(px(tokens::SETTINGS_CONTROL_HEIGHT))
        .pl(px(tokens::SETTINGS_DROPDOWN_PAD_LEFT))
        .pr(px(tokens::SETTINGS_DROPDOWN_PAD_RIGHT))
        .rounded(px(tokens::RADIUS_CONTROL))
        .bg(rgba(palette.bg_secondary))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(tokens::SETTINGS_DROPDOWN_GAP))
        .cursor_pointer()
        .hover(|s| s.bg(rgba(palette.bg_hover)))
        .text_size(px(tokens::FONT_SIZE_SM))
        .line_height(px(tokens::LINE_HEIGHT_SM))
        .text_color(rgb(palette.text_primary))
        .on_click(move |_, window, cx| on_open(bounds.get(), window, cx))
        .child(label)
        .child(icon(
            Icon::ChevronDown,
            tokens::SETTINGS_DROPDOWN_CHEVRON,
            tokens::SETTINGS_DROPDOWN_CHEVRON,
            rgba(palette.icon_secondary),
        ));
    div()
        .relative()
        .flex_shrink_0()
        .child(
            canvas(move |b, _, _| measured.set(b), |_, _, _, _| {})
                .absolute()
                .size_full(),
        )
        .child(button)
}

pub(crate) fn keycap(
    id: impl Into<ElementId>,
    key: impl Into<SharedString>,
    palette: Palette,
) -> impl IntoElement {
    div()
        .id(id)
        .test_support()
        .size(px(tokens::KEYCAP_SIZE))
        .rounded(px(tokens::RADIUS_KEYCAP))
        .bg(rgba(palette.bg_secondary))
        .border(px(tokens::BORDER_HAIRLINE))
        .border_color(rgba(palette.border_tertiary))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(tokens::FONT_SIZE_XS))
        .line_height(px(tokens::LINE_HEIGHT_XS))
        .text_color(rgba(palette.text_secondary))
        .child(key.into())
}

fn toggle_switch(
    id: &'static str,
    label: &'static str,
    checked: bool,
    enabled: bool,
    palette: Palette,
    on_click: ClickHandler,
) -> impl IntoElement {
    let track_bg = if checked {
        Hsla::from(rgb(palette.accent_primary))
    } else {
        Hsla::from(rgba(palette.bg_secondary_hover))
    };
    div()
        .id(id)
        .test_support()
        .role(Role::Switch)
        .aria_label(label)
        .aria_selected(checked)
        .w(px(tokens::SETTINGS_TOGGLE_WIDTH))
        .h(px(tokens::SETTINGS_TOGGLE_HEIGHT))
        .p(px(tokens::SETTINGS_TOGGLE_PAD))
        .rounded_full()
        .bg(track_bg)
        .flex()
        .flex_row()
        .items_center()
        .when(checked, |d| d.justify_end())
        .when(!checked, |d| d.justify_start())
        .when(enabled, |d| {
            d.cursor_pointer()
                .on_click(move |_, window, cx| on_click(window, cx))
        })
        .when(!enabled, |d| d.opacity(tokens::DISABLED_OPACITY))
        .child(
            div()
                .w(px(tokens::SETTINGS_TOGGLE_KNOB))
                .h(px(tokens::SETTINGS_TOGGLE_KNOB))
                .rounded_full()
                .bg(rgb(palette.text_on_primary))
                .shadow(tokens::control_shadows(palette)),
        )
}

struct Choice {
    id: &'static str,
    label: &'static str,
    next: UserPrefs,
}

fn choice_dropdown(
    id: &'static str,
    choices: Vec<Choice>,
    current: UserPrefs,
    palette: Palette,
    on_menu: MenuOpenHandler,
    on_prefs: UserPrefsHandler,
) -> impl IntoElement {
    let label = choices
        .iter()
        .find(|choice| choice.next == current)
        .map_or("", |choice| choice.label);
    dropdown_button(
        id,
        label,
        palette,
        Rc::new(move |anchor, window, cx| {
            let items = choices
                .iter()
                .map(|choice| {
                    let on_prefs = on_prefs.clone();
                    let next = choice.next;
                    MenuEntry::Choice(SubmenuEntry {
                        id: choice.id.into(),
                        label: choice.label.into(),
                        icon: None,
                        checked: next == current,
                        on_select: Rc::new(move |window, cx| on_prefs(next, window, cx)),
                    })
                })
                .collect();
            let menu = ContextMenuState::new(
                MenuAnchor::BelowRight(anchor),
                tokens::MENU_SUBMENU_WIDTH,
                vec![MenuSection { items }],
            );
            on_menu(menu, window, cx);
        }),
    )
}

fn general_panel(
    prefs: UserPrefs,
    palette: Palette,
    on_prefs: UserPrefsHandler,
    on_menu: MenuOpenHandler,
) -> AnyElement {
    let theme = [
        ("settings-theme-system", "System", ThemeMode::System),
        ("settings-theme-light", "Light", ThemeMode::Light),
        ("settings-theme-dark", "Dark", ThemeMode::Dark),
    ]
    .map(|(id, label, theme)| Choice {
        id,
        label,
        next: UserPrefs { theme, ..prefs },
    });
    let accent = [
        ("settings-accent-bot", "Bot color", AccentMode::Bot),
        ("settings-accent-fixed", "Fixed", AccentMode::Fixed),
    ]
    .map(|(id, label, accent)| Choice {
        id,
        label,
        next: UserPrefs { accent, ..prefs },
    });
    let busy = [
        ("settings-busy-interrupt", "Interrupt", BusySend::Interrupt),
        ("settings-busy-queue", "Queue", BusySend::Queue),
    ]
    .map(|(id, label, busy_send)| Choice {
        id,
        label,
        next: UserPrefs { busy_send, ..prefs },
    });
    let send_key = match prefs.send_key {
        SendKey::Enter => SendKey::CmdEnter,
        SendKey::CmdEnter => SendKey::Enter,
    };
    let on_send = on_prefs.clone();
    let toggle_send: ClickHandler = Rc::new(move |window, cx| {
        on_send(UserPrefs { send_key, ..prefs }, window, cx);
    });

    div()
        .id("settings-panel-general")
        .test_support()
        .flex()
        .flex_col()
        .gap(px(tokens::SETTINGS_SECTION_GAP))
        .child(section(
            "Appearance",
            palette,
            card_box(palette)
                .child(setting_row(
                    true,
                    "Theme",
                    palette,
                    choice_dropdown(
                        "settings-theme",
                        theme.into(),
                        prefs,
                        palette,
                        on_menu.clone(),
                        on_prefs.clone(),
                    ),
                ))
                .child(setting_row(
                    false,
                    "Accent",
                    palette,
                    choice_dropdown(
                        "settings-accent",
                        accent.into(),
                        prefs,
                        palette,
                        on_menu.clone(),
                        on_prefs.clone(),
                    ),
                )),
        ))
        .child(section(
            "Input",
            palette,
            card_box(palette)
                .child(setting_row(
                    true,
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(tokens::KEYCAP_GAP))
                        .child("Send message with")
                        .child(keycap("settings-send-key-cmd", "⌘", palette))
                        .child(keycap("settings-send-key-enter", "↵", palette)),
                    palette,
                    toggle_switch(
                        "settings-send",
                        "Send message with Command Enter",
                        prefs.send_key == SendKey::CmdEnter,
                        true,
                        palette,
                        toggle_send,
                    ),
                ))
                .child(setting_row(
                    false,
                    div()
                        .flex()
                        .flex_col()
                        .child("When the bot is working")
                        .when(prefs.busy_send == BusySend::Queue, |d| {
                            d.child(
                                div()
                                    .text_size(px(tokens::FONT_SIZE_SM))
                                    .text_color(rgba(palette.text_secondary))
                                    .child("⌘↵ interrupts and sends now"),
                            )
                        }),
                    palette,
                    choice_dropdown(
                        "settings-busy",
                        busy.into(),
                        prefs,
                        palette,
                        on_menu.clone(),
                        on_prefs.clone(),
                    ),
                )),
        ))
        .child(dock_icon_section(prefs, palette, on_menu, on_prefs))
        .into_any_element()
}

fn dock_icon_section(
    prefs: UserPrefs,
    palette: Palette,
    on_menu: MenuOpenHandler,
    on_prefs: UserPrefsHandler,
) -> impl IntoElement {
    let icon = prefs.dock_icon;
    let pick = move |dock_icon| UserPrefs { dock_icon, ..prefs };
    let border = match icon.edge {
        DockEdge::Plain => None,
        DockEdge::Perforated { border } => Some(border),
    };
    let colors = [
        ("settings-dock-color-black", "Black", DockColor::Black),
        ("settings-dock-color-blue", "Blue", DockColor::Blue),
        ("settings-dock-color-white", "White", DockColor::White),
    ]
    .map(|(id, label, color)| Choice {
        id,
        label,
        next: pick(DockIcon { color, ..icon }),
    });
    let bodies = [
        (
            "settings-dock-body-halftone",
            "Halftone",
            DockBody::Halftone,
        ),
        ("settings-dock-body-solid", "Solid", DockBody::Solid),
    ]
    .map(|(id, label, body)| Choice {
        id,
        label,
        next: pick(DockIcon { body, ..icon }),
    });
    let edges = [
        ("settings-dock-edge-plain", "Plain", DockEdge::Plain),
        (
            "settings-dock-edge-perforated",
            "Perforated",
            DockEdge::Perforated {
                border: border.unwrap_or(false),
            },
        ),
    ]
    .map(|(id, label, edge)| Choice {
        id,
        label,
        next: pick(DockIcon { edge, ..icon }),
    });
    let border_row = border.map(|border| {
        let on_prefs = on_prefs.clone();
        let edge = DockEdge::Perforated { border: !border };
        let toggle: ClickHandler = Rc::new(move |window, cx| {
            on_prefs(pick(DockIcon { edge, ..icon }), window, cx);
        });
        setting_row(
            false,
            "Paper border",
            palette,
            toggle_switch(
                "settings-dock-border",
                "Paper border",
                border,
                true,
                palette,
                toggle,
            ),
        )
    });
    let controls = div()
        .flex_1()
        .min_w(px(220.0))
        .flex()
        .flex_col()
        .child(setting_row(
            true,
            "Color",
            palette,
            choice_dropdown(
                "settings-dock-color",
                colors.into(),
                prefs,
                palette,
                on_menu.clone(),
                on_prefs.clone(),
            ),
        ))
        .child(setting_row(
            false,
            "Body",
            palette,
            choice_dropdown(
                "settings-dock-body",
                bodies.into(),
                prefs,
                palette,
                on_menu.clone(),
                on_prefs.clone(),
            ),
        ))
        .child(setting_row(
            false,
            "Edge",
            palette,
            choice_dropdown(
                "settings-dock-edge",
                edges.into(),
                prefs,
                palette,
                on_menu,
                on_prefs,
            ),
        ))
        .children(border_row);
    let svg = Image::from_bytes(ImageFormat::Svg, icon.svg(64).into_bytes());
    let preview = div()
        .flex()
        .items_center()
        .justify_center()
        .px(px(tokens::SETTINGS_ROW_PAD_X))
        .child(
            div()
                .id("settings-dock-preview")
                .test_support()
                .size(px(tokens::SETTINGS_DOCK_PREVIEW_SIZE))
                .child(img(Arc::new(svg)).size_full()),
        );
    section(
        "Dock icon",
        palette,
        card_box(palette)
            .flex_row()
            .flex_wrap()
            .justify_center()
            .child(controls)
            .child(preview),
    )
}

fn notifications_panel(
    prefs: UserPrefs,
    palette: Palette,
    on_prefs: UserPrefsHandler,
) -> AnyElement {
    let toggle_notif = {
        let on_prefs = on_prefs.clone();
        Rc::new(move |window: &mut Window, cx: &mut App| {
            on_prefs(
                UserPrefs {
                    notifications: !prefs.notifications,
                    ..prefs
                },
                window,
                cx,
            );
        })
    };
    let toggle_sound = Rc::new(move |window: &mut Window, cx: &mut App| {
        on_prefs(
            UserPrefs {
                notification_sound: !prefs.notification_sound,
                ..prefs
            },
            window,
            cx,
        );
    });

    div()
        .id("settings-panel-notifications")
        .test_support()
        .flex()
        .flex_col()
        .gap(px(tokens::SETTINGS_SECTION_GAP))
        .child(section(
            "Alerts",
            palette,
            card_box(palette)
                .child(setting_row(
                    true,
                    "Notifications",
                    palette,
                    toggle_switch(
                        "settings-notif-toggle",
                        "Notifications",
                        prefs.notifications,
                        true,
                        palette,
                        toggle_notif,
                    ),
                ))
                .child(setting_row(
                    false,
                    "Notification sound",
                    palette,
                    toggle_switch(
                        "settings-notif-sound-toggle",
                        "Notification sound",
                        prefs.notification_sound,
                        prefs.notifications,
                        palette,
                        toggle_sound,
                    ),
                )),
        ))
        .into_any_element()
}

fn value_label(id: &'static str, text: String, palette: Palette) -> impl IntoElement {
    div()
        .id(id)
        .test_support()
        .role(Role::Label)
        .aria_label(text.clone())
        .min_w_0()
        .truncate()
        .text_size(px(tokens::FONT_SIZE_BASE))
        .line_height(px(tokens::LINE_HEIGHT_BASE))
        .text_color(rgba(palette.text_secondary))
        .child(text)
}

fn connection_panel(
    server: &str,
    link: Link,
    palette: Palette,
    on_reconnect: Option<ClickHandler>,
    on_sign_out: Option<ClickHandler>,
) -> AnyElement {
    let status = match link {
        Link::Online => "Connected",
        Link::Connecting => "Connecting",
        Link::Offline => "Offline",
        Link::Refused => "Sign-in needed",
    };

    let has_actions = on_reconnect.is_some() || on_sign_out.is_some();
    let mut actions_card = card_box(palette);
    let mut first_action = true;
    if let Some(reconnect) = on_reconnect {
        actions_card = actions_card.child(setting_row(
            first_action,
            "Connection",
            palette,
            div()
                .id("settings-reconnect")
                .test_support()
                .role(Role::Button)
                .aria_label("Reconnect")
                .h(px(tokens::SETTINGS_CONTROL_HEIGHT))
                .px(px(12.0))
                .rounded_full()
                .bg(rgba(palette.bg_secondary))
                .hover(|s| s.bg(rgba(palette.bg_secondary_hover)))
                .cursor_pointer()
                .flex()
                .items_center()
                .text_size(px(tokens::FONT_SIZE_XS))
                .line_height(px(tokens::LINE_HEIGHT_XS))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(palette.text_primary))
                .on_click(move |_, window, cx| reconnect(window, cx))
                .child("Reconnect"),
        ));
        first_action = false;
    }
    if let Some(sign_out) = on_sign_out {
        actions_card = actions_card.child(
            div()
                .w_full()
                .h(px(tokens::SETTINGS_ROW_HEIGHT))
                .px(px(tokens::SETTINGS_ROW_PAD_X))
                .flex()
                .flex_row()
                .items_center()
                .when(!first_action, |d| {
                    d.border_t(px(tokens::BORDER_HAIRLINE))
                        .border_color(rgba(palette.border_tertiary))
                })
                .child(
                    div()
                        .id("settings-sign-out")
                        .test_support()
                        .role(Role::Button)
                        .aria_label("Sign out")
                        .cursor_pointer()
                        .text_size(px(tokens::FONT_SIZE_BASE))
                        .line_height(px(tokens::LINE_HEIGHT_BASE))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(palette.danger_text))
                        .on_click(move |_, window, cx| sign_out(window, cx))
                        .child("Sign out"),
                ),
        );
    }

    div()
        .id("settings-panel-connection")
        .test_support()
        .flex()
        .flex_col()
        .gap(px(tokens::SETTINGS_SECTION_GAP))
        .child(section(
            "Server",
            palette,
            card_box(palette)
                .child(setting_row(
                    true,
                    "Server",
                    palette,
                    value_label("settings-server", server.to_owned(), palette),
                ))
                .child(setting_row(
                    false,
                    "Status",
                    palette,
                    value_label("settings-status", status.to_owned(), palette),
                )),
        ))
        .when(has_actions, |d| {
            d.child(section("Account", palette, actions_card))
        })
        .into_any_element()
}

fn about_panel(server_version: Option<&str>, palette: Palette) -> AnyElement {
    let app_version = env!("CARGO_PKG_VERSION").to_owned();
    let hermes_version = server_version
        .filter(|v| !v.is_empty())
        .unwrap_or("Unavailable")
        .to_owned();

    div()
        .id("settings-panel-about")
        .test_support()
        .flex()
        .flex_col()
        .gap(px(tokens::SETTINGS_SECTION_GAP))
        .child(section(
            "Version",
            palette,
            card_box(palette)
                .child(setting_row(
                    true,
                    "Hermes Bot",
                    palette,
                    value_label("settings-app-version", app_version, palette),
                ))
                .child(setting_row(
                    false,
                    "Hermes Server",
                    palette,
                    value_label("settings-server-version", hermes_version, palette),
                )),
        ))
        .into_any_element()
}
