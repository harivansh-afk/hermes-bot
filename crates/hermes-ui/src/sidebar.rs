use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui_kit::{
    base::{
        RoleOverride,
        input::{InputBase, InputState},
        motion::{Easing, Transition, transition},
    },
    prelude::FluentBuilder as _,
    *,
};
use hermes_avatar::{AvatarRig, Look, State, still};
use hermes_core::{Activity, Attention, BotSummary, ChatSummary};

use crate::avatar::Avatar;
use crate::avatar_editor::{bot_identity, bot_look};
use crate::icon::{Icon, icon};
use crate::motion::{RoundButton, round_button};
use crate::surface::{Fade, PopoverSurface as _, local_popover, paint_fade};
use crate::tokens::px;
use crate::tokens::{self, Appearance, Palette};

pub type SelectBotHandler = Rc<dyn Fn(&str, &mut Window, &mut App)>;
pub type PreviewChatsHandler = Rc<dyn Fn(&str)>;
pub type ClickHandler = Rc<dyn Fn(&mut Window, &mut App)>;
pub type SelectChatHandler = Rc<dyn Fn(&str, &str, &mut Window, &mut App)>;
pub type CreateChatHandler = Rc<dyn Fn(&str, &mut Window, &mut App)>;
pub type RenameChatHandler = Rc<dyn Fn(&str, &str, &str, &mut Window, &mut App)>;
pub type PinChatHandler = Rc<dyn Fn(&str, &str, bool, &mut Window, &mut App)>;
pub type MarkChatUnreadHandler = Rc<dyn Fn(&str, &str, bool, &mut Window, &mut App)>;
pub type DeleteChatHandler = Rc<dyn Fn(&str, &str, &mut Window, &mut App)>;
pub type PinBotHandler = Rc<dyn Fn(&str, Option<u64>, &mut Window, &mut App)>;
pub type UnpinBotHandler = Rc<dyn Fn(&str, &mut Window, &mut App)>;
pub type MoveBotSectionHandler =
    Rc<dyn Fn(&str, Option<&str>, Option<&str>, &mut Window, &mut App)>;
pub type BotProfileHandler = Rc<dyn Fn(&str, &mut Window, &mut App)>;
pub type MarkBotUnreadHandler = Rc<dyn Fn(&str, bool, &mut Window, &mut App)>;
pub type RenameBotHandler = Rc<dyn Fn(&str, &str, &mut Window, &mut App)>;
pub type SaveLookHandler = Rc<dyn Fn(&str, BotLook, &mut Window, &mut App)>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BotLook {
    pub shape: String,
    pub desktop_shape: String,
    pub color: String,
    pub extras: Vec<String>,
}

impl From<Look> for BotLook {
    fn from(look: Look) -> Self {
        Self {
            shape: look.shape.as_str().to_owned(),
            desktop_shape: look.nearest_desktop_shape().to_owned(),
            color: look.color.as_str().to_owned(),
            extras: look.extras.names().into_iter().map(str::to_owned).collect(),
        }
    }
}

pub(crate) type DragStartHandler = Rc<dyn Fn(Point<Pixels>, &mut Window, &mut App)>;
pub(crate) type BotContextHandler = Rc<dyn Fn(BotSummary, Point<Pixels>, &mut Window, &mut App)>;
pub(crate) type ChatContextHandler =
    Rc<dyn Fn(String, ChatSummary, Point<Pixels>, &mut Window, &mut App)>;
pub(crate) type SectionContextHandler = Rc<dyn Fn(String, Point<Pixels>, &mut Window, &mut App)>;
pub(crate) type SectionToggleHandler = Rc<dyn Fn(&str, &mut Window, &mut App)>;
pub(crate) type DropBotHandler = Rc<dyn Fn(DraggedBot, DropTarget, &mut Window, &mut App)>;
pub(crate) type DropHoverHandler = Rc<dyn Fn(Option<DropTarget>, &mut Window, &mut App)>;
pub(crate) type BoundsHandler = Rc<dyn Fn(Bounds<Pixels>, &mut Window, &mut App)>;

#[derive(Default, Clone)]
pub struct SidebarActions {
    pub on_preview_chats: Option<PreviewChatsHandler>,
    pub on_select_chat: Option<SelectChatHandler>,
    pub on_create_chat: Option<CreateChatHandler>,
    pub on_rename_chat: Option<RenameChatHandler>,
    pub on_pin_chat: Option<PinChatHandler>,
    pub on_mark_chat_unread: Option<MarkChatUnreadHandler>,
    pub on_delete_chat: Option<DeleteChatHandler>,
    pub on_pin_bot: Option<PinBotHandler>,
    pub on_unpin_bot: Option<UnpinBotHandler>,
    pub on_move_bot_section: Option<MoveBotSectionHandler>,
    pub on_hide_bot: Option<BotProfileHandler>,
    pub on_show_bot: Option<BotProfileHandler>,
    pub on_rename_bot: Option<RenameBotHandler>,
    pub on_mark_bot_unread: Option<MarkBotUnreadHandler>,
    pub on_delete_bot: Option<BotProfileHandler>,
    pub on_save_look: Option<SaveLookHandler>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DraggedBot {
    pub profile: String,
    pub name: String,
    pub look: Look,
    pub was_pinned: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DropTarget {
    PinAt(usize),
    PinEmpty,
    Section(String),
    Uncategorized,
    Hide,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum InlineRenameTarget {
    Chat { profile: String, session_id: String },
    Bot { profile: String },
    Section { name: String },
}

pub(crate) struct InlineRename<'a> {
    pub target: &'a InlineRenameTarget,
    pub input: &'a Entity<InputState>,
}

struct CachedAvatar {
    rig: Rc<RefCell<AvatarRig>>,
    view: AnyView,
    size: Pixels,
    appearance: Appearance,
    last_state: State,
}

#[derive(Default)]
pub(crate) struct SidebarAvatars {
    entries: HashMap<String, CachedAvatar>,
    appearance: Rc<Cell<Appearance>>,
    dragging: Rc<RefCell<Option<String>>>,
    pin_grid_origin: Rc<Cell<Option<Point<Pixels>>>>,
    settle: Option<(String, Point<Pixels>)>,
}

impl SidebarAvatars {
    pub(crate) fn set_appearance(&self, appearance: Appearance) {
        self.appearance.set(appearance);
    }

    pub(crate) fn settle_at(&mut self, profile: &str, pointer: Point<Pixels>) {
        self.settle = Some((profile.to_owned(), pointer));
    }

    fn take_settle(&mut self, profile: &str) -> Option<(f32, f32)> {
        let (_, pointer) = self.settle.take_if(|(p, _)| p == profile)?;
        let origin = self.pin_grid_origin.get()?;
        Some((
            tokens::unzoom(pointer.x - origin.x) - tokens::PINNED_TILE_WIDTH / 2.0,
            tokens::unzoom(pointer.y - origin.y) - tokens::PINNED_TILE_HEIGHT / 2.0,
        ))
    }

    fn is_dragged(&self, profile: &str, cx: &App) -> bool {
        cx.has_active_drag() && self.dragging.borrow().as_deref() == Some(profile)
    }

    fn drag_ghost(
        &self,
    ) -> impl Fn(&DraggedBot, Point<Pixels>, &mut Window, &mut App) -> Entity<BotDragGhost> + use<>
    {
        let appearance = self.appearance.clone();
        let dragging = self.dragging.clone();
        move |drag, grab, _, cx| {
            dragging.replace(Some(drag.profile.clone()));
            let appearance = appearance.clone();
            cx.new(|_| BotDragGhost {
                name: drag.name.clone(),
                look: drag.look,
                profile: drag.profile.clone(),
                appearance,
                grab,
            })
        }
    }
    pub(crate) fn view_for(
        &mut self,
        bot: &BotSummary,
        size_px: f32,
        appearance: Appearance,
        cx: &mut App,
    ) -> AnyView {
        let identity = bot_identity(bot);
        let state = activity_to_avatar_state(&bot.activity);
        let size = px(size_px);
        if let Some(entry) = self.entries.get_mut(&bot.profile) {
            let state_changed = entry.last_state != state;
            {
                let mut rig = entry.rig.borrow_mut();
                rig.set_identity(identity);
                if state_changed {
                    rig.set_state(state);
                }
            }
            if state_changed || entry.size != size || entry.appearance != appearance {
                entry.last_state = state;
                entry.size = size;
                entry.appearance = appearance;
                entry.view = Avatar::roster(entry.rig.clone(), size, appearance, cx);
            }
            return entry.view.clone();
        }
        let mut rig = AvatarRig::new(identity);
        rig.set_state(state);
        let rig = Rc::new(RefCell::new(rig));
        let view = Avatar::roster(rig.clone(), size, appearance, cx);
        self.entries.insert(
            bot.profile.clone(),
            CachedAvatar {
                rig,
                view: view.clone(),
                size,
                appearance,
                last_state: state,
            },
        );
        view
    }

    fn attend(&self, profile: &str) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
        let entry = &self.entries[profile];
        let rig = entry.rig.clone();
        let view = entry.view.entity_id();
        move |&hovered, _, cx| {
            rig.borrow_mut().set_attending(hovered);
            cx.notify(view);
        }
    }

    pub(crate) fn retain_visible(&mut self, visible: &HashSet<String>) {
        self.entries.retain(|profile, _| visible.contains(profile));
    }

    pub(crate) fn count(&self) -> usize {
        self.entries.len()
    }

    pub(crate) fn attending(&self) -> Vec<String> {
        let mut profiles: Vec<String> = self
            .entries
            .iter()
            .filter(|(_, entry)| entry.rig.borrow().attending())
            .map(|(profile, _)| profile.clone())
            .collect();
        profiles.sort();
        profiles
    }

    pub(crate) fn any_idle_animating(&self) -> bool {
        self.entries.values().any(|entry| {
            let rig = entry.rig.borrow();
            rig.state() == State::Idle && rig.is_animating()
        })
    }
}

struct BotDragGhost {
    name: String,
    look: Look,
    profile: String,
    appearance: Rc<Cell<Appearance>>,
    grab: Point<Pixels>,
}

impl Render for BotDragGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let appearance = self.appearance.get();
        let palette = tokens::palette(appearance);
        let pose = still(self.look.into_identity(&self.profile));
        div()
            .id("drag-ghost")
            .test_support()
            .relative()
            .left(self.grab.x - px(tokens::DRAG_GHOST_WIDTH / 2.0))
            .top(self.grab.y - px(tokens::DRAG_GHOST_HEIGHT / 2.0))
            .w(px(tokens::DRAG_GHOST_WIDTH))
            .h(px(tokens::DRAG_GHOST_HEIGHT))
            .pt(px(tokens::DRAG_GHOST_PAD_TOP))
            .px(px(tokens::PINNED_TILE_PAD_X))
            .rounded(px(tokens::RADIUS_PINNED_TILE))
            .popover_surface(palette)
            .flex()
            .flex_col()
            .items_center()
            .gap(px(tokens::PINNED_NAME_GAP / 2.0))
            .child(Avatar::themed(
                pose,
                px(tokens::DRAG_GHOST_AVATAR),
                appearance,
            ))
            .child(
                div()
                    .w_full()
                    .truncate()
                    .text_center()
                    .text_size(px(tokens::FONT_SIZE_SM))
                    .line_height(px(tokens::LINE_HEIGHT_SM))
                    .text_color(rgb(palette.text_primary))
                    .child(self.name.clone()),
            )
    }
}

const BOT_CHAT_TITLE: &str = "Bot Chat";
const UNTITLED_CHAT: &str = "Untitled chat";
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum RailPart {
    Avatar,
    Preview,
}

pub(crate) type RailHover = Rc<dyn Fn(&str, RailPart, bool, &mut Window, &mut App)>;

pub(crate) struct Sidebar<'a> {
    pub bots: &'a [BotSummary],
    pub selected: Option<&'a str>,
    pub chats: &'a [ChatSummary],
    pub selected_chat: Option<&'a str>,
    pub server: &'a str,
    pub appearance: Appearance,
    pub width: f32,
    pub rail: bool,
    pub rail_popover: Option<(&'a str, AnyElement)>,
    pub collapsed_sections: &'a HashSet<String>,
    pub hidden_expanded: bool,
    pub inline_rename: Option<InlineRename<'a>>,
    pub drop_hover: Option<&'a DropTarget>,
    pub avatars: &'a mut SidebarAvatars,
    pub on_select: SelectBotHandler,
    pub on_rail_hover: RailHover,
    pub on_select_chat: SelectChatHandler,
    pub on_create_chat: CreateChatHandler,
    pub on_new_bot: ClickHandler,
    pub on_search: ClickHandler,
    pub on_server: BoundsHandler,
    pub on_resize_start: DragStartHandler,
    pub on_bot_context: BotContextHandler,
    pub on_chat_context: ChatContextHandler,
    pub on_section_context: SectionContextHandler,
    pub on_toggle_section: SectionToggleHandler,
    pub on_toggle_hidden: ClickHandler,
    pub on_unhide_bot: BotProfileHandler,
    pub on_drop_bot: DropBotHandler,
    pub on_drop_hover: DropHoverHandler,
}

fn tooltip_bubble(
    id: impl Into<ElementId>,
    label: String,
    palette: Palette,
) -> gpui_kit::base::ObservedElement<Stateful<Div>> {
    div()
        .id(id)
        .test_support()
        .role(Role::Tooltip)
        .aria_label(label.clone())
        .px(px(tokens::TOOLTIP_PAD_X))
        .py(px(tokens::TOOLTIP_PAD_Y))
        .rounded(px(tokens::RADIUS_SM))
        .bg(rgb(palette.bg_elevated))
        .border(px(tokens::BORDER_HAIRLINE))
        .border_color(rgba(palette.border_secondary))
        .shadow(tokens::inline_shadows(palette))
        .text_size(px(tokens::FONT_SIZE_XS))
        .line_height(px(tokens::LINE_HEIGHT_XS))
        .text_color(rgb(palette.text_primary))
        .whitespace_nowrap()
        .child(label)
}

pub(crate) fn activity_to_avatar_state(activity: &Activity) -> State {
    match activity {
        Activity::Idle => State::Idle,
        Activity::Thinking { .. } => State::Thinking,
        Activity::Working { .. } | Activity::Streaming => State::Working,
        Activity::Blocked => State::Blocked,
    }
}

pub(crate) fn visible_chats_for_selected(chats: &[ChatSummary]) -> Vec<ChatSummary> {
    let mut list: Vec<ChatSummary> = chats
        .iter()
        .filter(|chat| chat.is_chat())
        .cloned()
        .collect();
    if !list.iter().any(|c| c.is_bot_chat) {
        list.insert(
            0,
            ChatSummary {
                id: "bot-chat".to_owned(),
                title: BOT_CHAT_TITLE.to_owned(),
                preview: String::new(),
                last_active_unix: None,
                pinned: false,
                unread: false,
                activity: Activity::Idle,
                is_bot_chat: true,
                model: String::new(),
                source: String::new(),
            },
        );
    }
    list
}

pub(crate) fn roster_order<'a>(
    bots: impl IntoIterator<Item = &'a BotSummary>,
) -> (Vec<&'a BotSummary>, Vec<&'a BotSummary>) {
    let (mut pinned, mut unpinned): (Vec<&BotSummary>, Vec<&BotSummary>) =
        bots.into_iter().partition(|bot| bot.pinned);
    pinned.sort_by(|a, b| {
        b.is_default
            .cmp(&a.is_default)
            .then_with(|| {
                a.pin_order
                    .unwrap_or(u64::MAX)
                    .cmp(&b.pin_order.unwrap_or(u64::MAX))
            })
            .then_with(|| a.profile.cmp(&b.profile))
    });
    let mut sections: Vec<&str> = Vec::new();
    for section in unpinned.iter().filter_map(|bot| bot.section.as_deref()) {
        if !sections.contains(&section) {
            sections.push(section);
        }
    }
    unpinned.sort_by_key(|bot| {
        let section = bot
            .section
            .as_deref()
            .and_then(|section| sections.iter().position(|s| *s == section))
            .unwrap_or(sections.len());
        (section, !bot.is_default)
    });
    (pinned, unpinned)
}

fn row_label(bot: &BotSummary) -> String {
    match bot.activity {
        Activity::Idle => bot.name.clone(),
        _ => format!("{}, Working", bot.name),
    }
}

pub(crate) fn sidebar(
    mut props: Sidebar<'_>,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    props.avatars.set_appearance(props.appearance);
    let palette = tokens::palette(props.appearance);
    let mut visible_profiles = HashSet::new();
    let shown: Vec<BotSummary> = props
        .bots
        .iter()
        .filter(|bot| !bot.hidden)
        .cloned()
        .collect();
    let hidden: Vec<BotSummary> = props
        .bots
        .iter()
        .filter(|bot| bot.hidden)
        .cloned()
        .collect();
    let (pinned, unpinned) = roster_order(&shown);

    let header = (!props.rail).then(|| sidebar_header(&props, palette, window, cx));
    let id = if props.rail {
        "rail-scroll"
    } else {
        "roster-scroll"
    };
    let scroll = window
        .use_keyed_state(id, cx, |_, _| ScrollHandle::new())
        .read(cx)
        .clone();
    let roster = if props.rail {
        rail_roster(
            &pinned,
            &unpinned,
            &mut props,
            &mut visible_profiles,
            palette,
            &scroll,
            cx,
        )
        .into_any_element()
    } else {
        let mut pass = RosterPass {
            props: &mut props,
            visible: &mut visible_profiles,
            palette,
            row_top: 0.0,
            next_row: 0,
        };
        expanded_roster(&mut pass, &pinned, &unpinned, &hidden, &scroll, window, cx)
            .into_any_element()
    };
    props.avatars.retain_visible(&visible_profiles);

    let footer = if props.rail {
        rail_footer(&props, palette, window, cx).into_any_element()
    } else {
        expanded_footer(&props, palette).into_any_element()
    };
    let on_resize_start = props.on_resize_start;

    div()
        .id("sidebar")
        .test_support()
        .relative()
        .w(px(props.width))
        .h_full()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .bg(rgb(palette.bg_sidebar))
        .border_r(px(tokens::SIDEBAR_EDGE_WIDTH))
        .border_color(rgba(palette.border_tertiary))
        .children(header)
        .child(roster)
        .child(
            canvas(
                |_, _, _| (),
                move |_, _, window, _| {
                    let bounds = scroll.bounds();
                    let offset = -scroll.offset().y;
                    let limit = px(tokens::SIDEBAR_FOOTER_FADE).min(bounds.size.height / 3.0);
                    let top = offset.min(limit);
                    let bottom = (scroll.max_offset().y - offset).min(limit);
                    if top > px(0.0) {
                        paint_fade(
                            Bounds::new(bounds.origin, size(bounds.size.width, top)),
                            palette.bg_sidebar,
                            Fade::Top,
                            window,
                        );
                    }
                    if bottom > px(0.0) {
                        paint_fade(
                            Bounds::new(
                                point(bounds.left(), bounds.bottom() - bottom),
                                size(bounds.size.width, bottom),
                            ),
                            palette.bg_sidebar,
                            Fade::Bottom,
                            window,
                        );
                    }
                },
            )
            .absolute()
            .size_full(),
        )
        .child(footer)
        .child(
            div()
                .id("sidebar-resizer")
                .test_support()
                .absolute()
                .top_0()
                .bottom_0()
                .right(px(
                    -tokens::SIDEBAR_SPLITTER_OVERHANG - tokens::SIDEBAR_EDGE_WIDTH
                ))
                .w(px(tokens::SIDEBAR_SPLITTER_WIDTH))
                .cursor(CursorStyle::ResizeLeftRight)
                .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                    on_resize_start(event.position, window, cx);
                }),
        )
}

fn header_button(
    id: &'static str,
    label: &'static str,
    glyph: Icon,
    palette: Palette,
    on_click: ClickHandler,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let hovered = hover_flag(format!("{id}-hover"), window, cx);
    let shown = *hovered.read(cx);
    let button = elevated_round_button(
        id,
        label,
        icon(
            glyph,
            tokens::SIDEBAR_HEADER_ICON_SIZE,
            tokens::SIDEBAR_HEADER_ICON_SIZE,
            rgba(palette.icon_primary),
        ),
        palette,
        on_click,
        window,
        cx,
    );
    let tooltip_id = SharedString::from(format!("{id}-tooltip"));
    let delay = tokens::TOOLTIP_DELAY.as_secs_f32();
    let fade = tokens::TOOLTIP_FADE.as_secs_f32();
    div()
        .id(SharedString::from(format!("{id}-slot")))
        .relative()
        .flex_shrink_0()
        .on_hover(track_hover(hovered))
        .child(button)
        .when(shown, |d| {
            d.child(deferred(
                div()
                    .absolute()
                    .top(px(
                        tokens::SIDEBAR_HEADER_BUTTON_SIZE + tokens::SIDEBAR_TOOLTIP_GAP
                    ))
                    .left(px((tokens::SIDEBAR_HEADER_BUTTON_SIZE
                        - tokens::SIDEBAR_TOOLTIP_SLOT)
                        / 2.0))
                    .w(px(tokens::SIDEBAR_TOOLTIP_SLOT))
                    .flex()
                    .justify_center()
                    .child(tooltip_bubble(
                        tooltip_id.clone(),
                        label.to_owned(),
                        palette,
                    ))
                    .with_animation(
                        tooltip_id,
                        Animation::new(tokens::TOOLTIP_DELAY + tokens::TOOLTIP_FADE),
                        move |el, t| {
                            let elapsed = t * (delay + fade);
                            el.opacity(((elapsed - delay) / fade).clamp(0.0, 1.0))
                        },
                    ),
            ))
        })
        .into_any_element()
}

fn hover_flag(key: String, window: &mut Window, cx: &mut App) -> Entity<bool> {
    window.use_keyed_state(SharedString::from(key), cx, |_, _| false)
}

fn track_hover(state: Entity<bool>) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
    move |&hovered, _, cx| {
        state.update(cx, |value, cx| {
            if *value != hovered {
                *value = hovered;
                cx.notify();
            }
        });
    }
}

fn sidebar_header(
    props: &Sidebar<'_>,
    palette: Palette,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let search_btn = header_button(
        "sidebar-search",
        "Search",
        Icon::Search,
        palette,
        props.on_search.clone(),
        window,
        cx,
    );
    let new_bot_btn = header_button(
        "sidebar-new-bot",
        "New Bot",
        Icon::Plus,
        palette,
        props.on_new_bot.clone(),
        window,
        cx,
    );

    div()
        .id("sidebar-titlebar")
        .test_support()
        .pt(px(tokens::SIDEBAR_HEADER_PAD_TOP))
        .pr(px(tokens::SIDEBAR_HEADER_PAD_RIGHT))
        .h(px(
            tokens::SIDEBAR_HEADER_PAD_TOP + tokens::SIDEBAR_HEADER_BUTTON_SIZE
        ))
        .flex_shrink_0()
        .flex()
        .flex_row()
        .items_center()
        .justify_end()
        .gap(px(tokens::SIDEBAR_HEADER_BUTTON_GAP))
        .child(search_btn)
        .child(new_bot_btn)
        .into_any_element()
}

pub(crate) fn elevated_round_button(
    id: &'static str,
    label: &'static str,
    glyph: Svg,
    palette: Palette,
    on_click: ClickHandler,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    round_button(
        RoundButton {
            id,
            label: label.into(),
            size: tokens::SIDEBAR_HEADER_BUTTON_SIZE,
            bg: rgb(palette.bg_elevated).into(),
            hover_bg: rgb(palette.bg_elevated_hover).into(),
            shadows: tokens::control_shadows(palette),
            enabled: true,
        },
        glyph,
        Some(Box::new(move |window, cx| on_click(window, cx))),
        window,
        cx,
    )
}

struct RosterPass<'a, 'b> {
    props: &'a mut Sidebar<'b>,
    visible: &'a mut HashSet<String>,
    palette: Palette,
    row_top: f32,
    next_row: usize,
}

fn expanded_roster(
    pass: &mut RosterPass<'_, '_>,
    pinned: &[&BotSummary],
    unpinned: &[&BotSummary],
    hidden: &[BotSummary],
    scroll: &ScrollHandle,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let palette = pass.palette;
    let dragging = cx.has_active_drag() || pass.props.drop_hover.is_some();

    let gap = pin_gap_slot(pinned, pass.props, cx);
    let slots = pinned.len() + usize::from(gap.is_some());
    pass.row_top = pinned_height(slots, pass.props.width);
    let pinned_el = if !pinned.is_empty() {
        Some(pinned_grid(pinned, gap, pass, window, cx).into_any_element())
    } else if dragging {
        Some(empty_pin_drop_zone(pass.props, palette).into_any_element())
    } else {
        None
    };

    let pinned_chats: Vec<AnyElement> = pinned
        .iter()
        .filter_map(|bot| chat_reveal(&bot.profile, pass.props, palette, window, cx))
        .collect();

    let sections_el = build_unpinned_sections(unpinned, pass, window, cx);

    let hide_drop = dragging.then(|| hidden_drop_row(pass.props, palette).into_any_element());

    let hidden_el = (!hidden.is_empty())
        .then(|| hidden_group(hidden, pass.props, pass.visible, palette, cx).into_any_element());

    div()
        .id("sidebar-roster")
        .test_support()
        .mt(px(tokens::ROSTER_TOP
            - tokens::SIDEBAR_HEADER_PAD_TOP
            - tokens::SIDEBAR_HEADER_BUTTON_SIZE
            - row_hit_slop()))
        .px(px(tokens::ROSTER_PAD_X))
        .pb(px(tokens::SIDEBAR_FOOTER_FADE))
        .flex_1()
        .min_h_0()
        .track_scroll(scroll)
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .children(pinned_el)
        .children(pinned_chats)
        .child(sections_el)
        .children(hide_drop)
        .children(hidden_el)
}

fn hidden_drop_row(props: &Sidebar<'_>, palette: Palette) -> impl IntoElement {
    let on_drop = props.on_drop_bot.clone();
    let on_hover = props.on_drop_hover.clone();
    let active = props.drop_hover == Some(&DropTarget::Hide);
    div()
        .id("sidebar-hide-drop")
        .test_support()
        .role(Role::ListItem)
        .aria_label("Hidden Bots")
        .flex_shrink_0()
        .w_full()
        .h(px(tokens::HIDDEN_DROP_HEIGHT))
        .mt(px(tokens::HIDDEN_DROP_GAP - row_hit_slop()))
        .px(px(tokens::ROSTER_ROW_PAD_X))
        .rounded(px(tokens::RADIUS_SIDEBAR_ROW))
        .flex()
        .items_center()
        .text_size(px(tokens::FONT_SIZE_SM))
        .line_height(px(tokens::LINE_HEIGHT_SM))
        .text_color(rgba(palette.text_secondary))
        .when(active, |d| d.bg(rgb(palette.bg_elevated)))
        .on_drag_move::<DraggedBot>(move |event, window, cx| {
            if event.bounds.contains(&event.event.position) {
                on_hover(Some(DropTarget::Hide), window, cx);
            }
        })
        .on_drop::<DraggedBot>(move |drag, window, cx| {
            on_drop(drag.clone(), DropTarget::Hide, window, cx);
        })
        .child("Hidden Bots")
}

fn row_hit_slop() -> f32 {
    (tokens::ROSTER_ROW_PITCH - tokens::ROSTER_ROW_HEIGHT) / 2.0
}

fn empty_pin_drop_zone(props: &Sidebar<'_>, palette: Palette) -> impl IntoElement {
    let active = props.drop_hover == Some(&DropTarget::PinEmpty);
    let on_drop = props.on_drop_bot.clone();
    let on_hover = props.on_drop_hover.clone();
    let origin = props.avatars.pin_grid_origin.clone();
    div()
        .id("sidebar-pin-drop-zone")
        .test_support()
        .w_full()
        .h(px(tokens::PIN_DROP_ZONE_HEIGHT))
        .mt(px(row_hit_slop()))
        .mb(px(tokens::PINNED_BOTTOM_GAP))
        .rounded(px(tokens::RADIUS_SIDEBAR_ROW))
        .border(px(tokens::BORDER_CONTROL))
        .border_color(if active {
            rgb(palette.accent_primary)
        } else {
            rgba(palette.border_primary)
        })
        .when(active, |d| d.bg(rgba(palette.bg_hover)))
        .drag_over::<DraggedBot>(move |style, _, _, _| {
            style
                .border_color(rgb(palette.accent_primary))
                .bg(rgba(palette.bg_hover))
        })
        .on_drag_move::<DraggedBot>(move |event, window, cx| {
            if event.bounds.contains(&event.event.position) {
                on_hover(Some(DropTarget::PinEmpty), window, cx);
            }
            origin.set(Some(event.bounds.origin));
        })
        .on_drop::<DraggedBot>(move |drag, window, cx| {
            on_drop(drag.clone(), DropTarget::PinEmpty, window, cx);
        })
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(tokens::FONT_SIZE_XS))
        .line_height(px(tokens::LINE_HEIGHT_XS))
        .text_color(rgba(palette.text_secondary))
        .child("Drop here to pin")
}

fn pinned_grid(
    pinned: &[&BotSummary],
    gap: Option<usize>,
    pass: &mut RosterPass<'_, '_>,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let (props, palette) = (&mut *pass.props, pass.palette);
    let slots = pinned.len() + usize::from(gap.is_some());
    let inner = pinned_inner_width(props.width);
    let mut tiles: Vec<AnyElement> = Vec::new();
    for (index, bot) in pinned.iter().enumerate() {
        if gap == Some(index) {
            tiles.push(pin_gap().into_any_element());
        }
        let slot = index + usize::from(gap.is_some_and(|gap| index >= gap));
        let home = tile_origin(slot, slots, inner);
        let offset = slide(
            format!("pinned-slide-{}", bot.profile),
            home,
            props
                .avatars
                .take_settle(&bot.profile)
                .map(|(x, y)| (x - inner / 2.0, y)),
            window,
            cx,
        );
        pass.visible.insert(bot.profile.clone());
        tiles.push(pinned_tile(bot, index, offset, props, palette, window, cx));
    }
    let on_drop = props.on_drop_bot.clone();
    let drop_at = gap.unwrap_or(pinned.len());
    let origin = props.avatars.pin_grid_origin.clone();
    div()
        .id("sidebar-pinned")
        .test_support()
        .on_drag_move::<DraggedBot>(move |event, _, _| origin.set(Some(event.bounds.origin)))
        .on_drop::<DraggedBot>(move |drag, window, cx| {
            on_drop(drag.clone(), DropTarget::PinAt(drop_at), window, cx);
        })
        .w_full()
        .mt(px(row_hit_slop()))
        .mb(px(tokens::PINNED_BOTTOM_GAP))
        .flex()
        .flex_row()
        .flex_wrap()
        .justify_center()
        .gap(px(tokens::PINNED_GAP))
        .children(tiles)
}

fn pin_gap_slot(pinned: &[&BotSummary], props: &Sidebar<'_>, cx: &App) -> Option<usize> {
    let Some(DropTarget::PinAt(index)) = props.drop_hover else {
        return None;
    };
    let over_source = pinned
        .get(*index)
        .is_some_and(|bot| props.avatars.is_dragged(&bot.profile, cx));
    (cx.has_active_drag() && !over_source).then_some(*index)
}

fn pin_gap() -> impl IntoElement {
    div()
        .id("sidebar-pin-gap")
        .test_support()
        .flex_shrink_0()
        .w(px(tokens::PINNED_TILE_WIDTH))
        .h(px(tokens::PINNED_TILE_HEIGHT))
}

fn pinned_inner_width(sidebar_width: f32) -> f32 {
    sidebar_width - tokens::SIDEBAR_EDGE_WIDTH - 2.0 * tokens::ROSTER_PAD_X
}

fn tile_origin(slot: usize, slots: usize, inner: f32) -> (f32, f32) {
    let pitch_x = tokens::PINNED_TILE_WIDTH + tokens::PINNED_GAP;
    let per_row = (((inner + tokens::PINNED_GAP) / pitch_x).floor() as usize).max(1);
    let (row, col) = (slot / per_row, slot % per_row);
    let in_row = per_row.min(slots - row * per_row);
    let row_width = in_row as f32 * pitch_x - tokens::PINNED_GAP;
    (
        col as f32 * pitch_x - row_width / 2.0,
        row as f32 * (tokens::PINNED_TILE_HEIGHT + tokens::PINNED_GAP),
    )
}

fn pinned_height(slots: usize, sidebar_width: f32) -> f32 {
    if slots == 0 {
        return 0.0;
    }
    let (_, last_top) = tile_origin(slots - 1, slots, pinned_inner_width(sidebar_width));
    last_top + tokens::PINNED_TILE_HEIGHT + tokens::PINNED_BOTTOM_GAP
}

fn slide(
    key: String,
    home: (f32, f32),
    from: Option<(f32, f32)>,
    window: &mut Window,
    cx: &mut App,
) -> (f32, f32) {
    let start = from.unwrap_or(home);
    let policy = Transition::new(tokens::DURATION_DRAG_SLIDE).easing(Easing::EaseOut);
    let x = transition(
        SharedString::from(format!("{key}-x")),
        start.0,
        policy.clone(),
        window,
        cx,
    );
    let y = transition(
        SharedString::from(format!("{key}-y")),
        start.1,
        policy,
        window,
        cx,
    );
    if from.is_some() {
        window.request_animation_frame();
    }
    (x - home.0, y - home.1)
}

fn dragged(bot: &BotSummary) -> DraggedBot {
    DraggedBot {
        profile: bot.profile.clone(),
        name: bot.name.clone(),
        look: bot_look(bot),
        was_pinned: bot.pinned,
    }
}

fn pinned_tile(
    bot: &BotSummary,
    index: usize,
    offset: (f32, f32),
    props: &mut Sidebar<'_>,
    palette: Palette,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let selected = props.selected == Some(bot.profile.as_str());
    let avatar_view =
        props
            .avatars
            .view_for(bot, tokens::PINNED_AVATAR_PAINT, props.appearance, cx);
    let profile = bot.profile.clone();
    let bot_for_ctx = bot.clone();
    let on_select = props.on_select.clone();
    let on_ctx = props.on_bot_context.clone();
    let on_drop = props.on_drop_bot.clone();
    let on_hover = props.on_drop_hover.clone();
    let attention_color = attention_color(bot.attention, palette);
    let hovered = hover_flag(format!("pinned-hover-{}", bot.profile), window, cx);
    let show_card = *hovered.read(cx) && !cx.has_active_drag();
    let attend = props.avatars.attend(&bot.profile);
    let group = SharedString::from(format!("roster-row-{}", bot.profile));
    let track = track_hover(hovered);

    div()
        .id(group.clone())
        .test_support()
        .group(group.clone())
        .role(Role::ListItem)
        .aria_label(row_label(bot))
        .aria_selected(selected)
        .relative()
        .left(px(offset.0))
        .top(px(offset.1))
        .w(px(tokens::PINNED_TILE_WIDTH))
        .h(px(tokens::PINNED_TILE_HEIGHT))
        .flex_shrink_0()
        .pt(px(tokens::PINNED_TILE_PAD_TOP))
        .px(px(tokens::PINNED_TILE_PAD_X))
        .rounded(px(tokens::RADIUS_PINNED_TILE))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(tokens::PINNED_NAME_GAP))
        .cursor_pointer()
        .when(selected, |d| d.bg(rgb(palette.bg_elevated)))
        .when(!selected, |d| d.hover(|s| s.bg(rgb(palette.bg_row_hover))))
        .on_hover(move |hovered, window, cx| {
            attend(hovered, window, cx);
            track(hovered, window, cx);
        })
        .on_click(move |_, window, cx| on_select(&profile, window, cx))
        .on_mouse_down(MouseButton::Right, move |event, window, cx| {
            cx.stop_propagation();
            on_ctx(bot_for_ctx.clone(), event.position, window, cx);
        })
        .on_drag(dragged(bot), props.avatars.drag_ghost())
        .when(props.avatars.is_dragged(&bot.profile, cx), |d| {
            d.opacity(tokens::DRAG_SOURCE_OPACITY)
        })
        .drag_over::<DraggedBot>(move |style, _, _, _| style.bg(rgba(palette.bg_hover)))
        .on_drag_move::<DraggedBot>(move |event, window, cx| {
            if event.bounds.contains(&event.event.position) {
                on_hover(Some(DropTarget::PinAt(index)), window, cx);
            }
        })
        .on_drop::<DraggedBot>(move |drag, window, cx| {
            on_drop(drag.clone(), DropTarget::PinAt(index), window, cx);
        })
        .child(
            div()
                .id("roster-avatar")
                .test_support()
                .relative()
                .w(px(tokens::PINNED_AVATAR_SIZE))
                .h(px(tokens::PINNED_AVATAR_SIZE))
                .flex_shrink_0()
                .child(centred_avatar(
                    avatar_view,
                    tokens::PINNED_AVATAR_SIZE,
                    tokens::PINNED_AVATAR_PAINT,
                ))
                .when(bot.is_default, |d| {
                    d.child(star_badge(StarSize::Tile, palette, selected, group.clone()))
                })
                .when_some(attention_color, |d, color| {
                    d.child(
                        div()
                            .id("roster-unread")
                            .test_support()
                            .absolute()
                            .top(px(0.0))
                            .right(px(0.0))
                            .w(px(tokens::UNREAD_DOT_PINNED))
                            .h(px(tokens::UNREAD_DOT_PINNED))
                            .rounded_full()
                            .bg(rgb(color)),
                    )
                }),
        )
        .child(
            div()
                .w_full()
                .truncate()
                .text_center()
                .text_size(px(tokens::FONT_SIZE_SM))
                .line_height(px(tokens::LINE_HEIGHT_SM))
                .text_color(rgb(palette.text_primary))
                .child(bot.name.clone()),
        )
        .when(show_card, |d| {
            let tile = Bounds::new(
                Point::default(),
                size(
                    px(tokens::PINNED_TILE_WIDTH),
                    px(tokens::PINNED_TILE_HEIGHT),
                ),
            );
            d.child(local_popover(
                anchored().attach(tile, Anchor::TopRight).offset(point(
                    px(tokens::PREVIEW_CARD_GAP),
                    px(tokens::PREVIEW_CARD_OFFSET_Y),
                )),
                preview_card(bot, props.appearance, palette),
            ))
        })
        .into_any_element()
}

fn preview_card(bot: &BotSummary, appearance: Appearance, palette: Palette) -> impl IntoElement {
    div()
        .id("pinned-preview")
        .test_support()
        .role(Role::Tooltip)
        .aria_label(bot.name.clone())
        .flex_shrink_0()
        .w(px(tokens::PREVIEW_CARD_WIDTH))
        .px(px(tokens::PREVIEW_CARD_PAD_X))
        .pt(px(tokens::PREVIEW_CARD_PAD_TOP))
        .pb(px(tokens::PREVIEW_CARD_PAD_BOTTOM))
        .rounded(px(tokens::RADIUS_SIDEBAR_ROW))
        .popover_surface(palette)
        .flex()
        .flex_col()
        .child(
            div()
                .h(px(tokens::PREVIEW_CARD_LINE_HEIGHT))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(tokens::CHAT_SUBROW_GAP))
                .child(Avatar::themed(
                    still(bot_identity(bot)),
                    px(tokens::PREVIEW_CARD_AVATAR_SIZE),
                    appearance,
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(tokens::FONT_SIZE_SM))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(palette.text_primary))
                        .child(bot.name.clone()),
                ),
        )
        .when(!bot.preview.is_empty(), |d| {
            d.child(
                div()
                    .id("pinned-preview-text")
                    .test_support()
                    .w_full()
                    .text_size(px(tokens::FONT_SIZE_SM))
                    .line_height(px(tokens::PREVIEW_CARD_LINE_HEIGHT))
                    .text_color(rgba(palette.text_secondary))
                    .line_clamp(tokens::PREVIEW_CARD_LINES)
                    .child(bot.preview.clone()),
            )
        })
        .popover_enter("pinned-preview-enter")
}

fn build_unpinned_sections(
    unpinned: &[&BotSummary],
    pass: &mut RosterPass<'_, '_>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let mut sections: Vec<String> = Vec::new();
    for section in unpinned.iter().filter_map(|bot| bot.section.as_deref()) {
        if !sections.iter().any(|s| s == section) {
            sections.push(section.to_owned());
        }
    }

    let mut groups: Vec<AnyElement> = Vec::new();
    for section in sections {
        let bots_in: Vec<&BotSummary> = unpinned
            .iter()
            .copied()
            .filter(|bot| bot.section.as_deref() == Some(section.as_str()))
            .collect();
        groups.push(section_group(&section, &bots_in, pass, window, cx).into_any_element());
    }

    let uncategorized: Vec<&BotSummary> = unpinned
        .iter()
        .copied()
        .filter(|bot| bot.section.is_none())
        .collect();
    groups.push(uncategorized_group(&uncategorized, pass, window, cx).into_any_element());

    div().flex().flex_col().children(groups).into_any_element()
}

fn section_group(
    name: &str,
    bots: &[&BotSummary],
    pass: &mut RosterPass<'_, '_>,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let palette = pass.palette;
    let collapsed = pass.props.collapsed_sections.contains(name);
    let drop_active = pass.props.drop_hover == Some(&DropTarget::Section(name.to_owned()));
    let header = section_header(name, collapsed, pass.props, palette, window, cx);
    let mut rows: Vec<AnyElement> = Vec::new();
    if !collapsed {
        for bot in bots {
            rows.push(sliding_row(bot, pass, window, cx));
        }
    }

    let section_for_drop = name.to_owned();
    let section_for_hover = name.to_owned();
    let on_drop = pass.props.on_drop_bot.clone();
    let on_hover = pass.props.on_drop_hover.clone();

    div()
        .id(SharedString::from(format!("roster-section-group-{name}")))
        .test_support()
        .flex()
        .flex_col()
        .drag_over::<DraggedBot>(move |style, _, _, _| style.bg(rgba(palette.bg_hover)))
        .on_drag_move::<DraggedBot>(move |event, window, cx| {
            if event.bounds.contains(&event.event.position) {
                on_hover(
                    Some(DropTarget::Section(section_for_hover.clone())),
                    window,
                    cx,
                );
            }
        })
        .on_drop::<DraggedBot>(move |drag, window, cx| {
            on_drop(
                drag.clone(),
                DropTarget::Section(section_for_drop.clone()),
                window,
                cx,
            );
        })
        .child(header)
        .when(drop_active, |d| d.child(drop_line(palette)))
        .children(rows)
}

fn uncategorized_group(
    bots: &[&BotSummary],
    pass: &mut RosterPass<'_, '_>,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let palette = pass.palette;
    let drop_active = pass.props.drop_hover == Some(&DropTarget::Uncategorized);
    let mut rows: Vec<AnyElement> = Vec::new();
    for bot in bots {
        rows.push(sliding_row(bot, pass, window, cx));
    }
    let on_drop = pass.props.on_drop_bot.clone();
    let on_hover = pass.props.on_drop_hover.clone();
    let show_drop_pad = cx.has_active_drag() || drop_active;

    div()
        .id("sidebar-unpinned-drop")
        .test_support()
        .flex()
        .flex_col()
        .when(show_drop_pad, |d| d.min_h(px(28.0)))
        .drag_over::<DraggedBot>(move |style, _, _, _| style.bg(rgba(palette.bg_hover)))
        .on_drag_move::<DraggedBot>(move |event, window, cx| {
            if event.bounds.contains(&event.event.position) {
                on_hover(Some(DropTarget::Uncategorized), window, cx);
            }
        })
        .on_drop::<DraggedBot>(move |drag, window, cx| {
            on_drop(drag.clone(), DropTarget::Uncategorized, window, cx);
        })
        .when(drop_active, |d| d.child(drop_line(palette)))
        .children(rows)
}

fn drop_line(palette: Palette) -> impl IntoElement {
    div()
        .id("sidebar-drop-indicator")
        .test_support()
        .w_full()
        .h(px(tokens::DROP_INDICATOR_HEIGHT))
        .rounded_full()
        .bg(rgb(palette.accent_primary))
}

fn sliding_row(
    bot: &BotSummary,
    pass: &mut RosterPass<'_, '_>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    pass.visible.insert(bot.profile.clone());
    let home = pass.row_top + pass.next_row as f32 * tokens::ROSTER_ROW_PITCH;
    pass.next_row += 1;
    let (_, offset) = slide(
        format!("roster-slide-{}", bot.profile),
        (0.0, home),
        None,
        window,
        cx,
    );
    let entry = roster_entry_with_chats(bot, pass.props, pass.palette, window, cx);
    div()
        .relative()
        .top(px(offset))
        .flex()
        .flex_col()
        .child(entry)
        .into_any_element()
}

fn roster_entry_with_chats(
    bot: &BotSummary,
    props: &mut Sidebar<'_>,
    palette: Palette,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let is_selected = props.selected == Some(bot.profile.as_str());
    let row = roster_row(bot, is_selected, props, palette, window, cx);
    let Some(chats) = chat_reveal(&bot.profile, props, palette, window, cx) else {
        return row;
    };
    div()
        .flex()
        .flex_col()
        .child(row)
        .child(chats)
        .into_any_element()
}

fn chat_reveal(
    profile: &str,
    props: &Sidebar<'_>,
    palette: Palette,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let open = props.selected == Some(profile)
        && props
            .chats
            .iter()
            .any(|chat| chat.is_chat() && !chat.is_bot_chat);
    let shown = window.use_keyed_state(
        SharedString::from(format!("sidebar-chats-shown-{profile}")),
        cx,
        |_, _| Vec::<ChatSummary>::new(),
    );
    if open {
        let chats = visible_chats_for_selected(props.chats);
        shown.update(cx, |shown, _| *shown = chats);
    }
    let progress = transition(
        SharedString::from(format!("sidebar-chats-reveal-{profile}")),
        if open { 1.0 } else { 0.0 },
        Transition::new(tokens::DURATION_CHAT_REVEAL).easing(Easing::EaseOut),
        window,
        cx,
    );
    if progress <= 0.0 {
        return None;
    }
    let mut chats = shown.read(cx).clone();
    let toggle = limit_chats(
        profile,
        &mut chats,
        props.selected_chat,
        palette,
        window,
        cx,
    );
    let items = (chats.len() + 1 + usize::from(toggle.is_some())) as f32;
    let full = items * tokens::CHAT_SUBROW_HEIGHT
        + (items - 1.0) * tokens::CHAT_SUBROW_SPACING
        + row_hit_slop();
    let list = nested_chat_list(profile, &chats, toggle, props, palette, window, cx);
    Some(
        div()
            .id(SharedString::from(format!(
                "sidebar-chats-reveal-{profile}"
            )))
            .test_support()
            .flex_shrink_0()
            .when(progress < 1.0, |d| {
                d.h(px(full * progress)).overflow_hidden()
            })
            .opacity(progress)
            .child(list)
            .into_any_element(),
    )
}

fn nested_chat_list(
    profile: &str,
    chats: &[ChatSummary],
    toggle: Option<gpui_kit::base::ObservedElement<Stateful<Div>>>,
    props: &Sidebar<'_>,
    palette: Palette,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    let selected_chat = props.selected_chat;
    let rows = chats.iter().map(|chat| {
        let active = match selected_chat {
            Some(sid) => chat.id == sid,
            None => chat.is_bot_chat,
        };
        chat_subrow(profile, chat, active, props, palette, window, cx).into_any_element()
    });
    let new_chat = new_chat_subrow(profile, palette, props.on_create_chat.clone());

    div()
        .id(SharedString::from(format!("sidebar-chats-{profile}")))
        .test_support()
        .pb(px(row_hit_slop()))
        .flex()
        .flex_col()
        .gap(px(tokens::CHAT_SUBROW_SPACING))
        .children(rows)
        .children(toggle.map(|row| row.ml(px(tokens::CHAT_SUBROW_INDENT))))
        .child(new_chat)
}

fn chat_subrow(
    profile: &str,
    chat: &ChatSummary,
    selected: bool,
    props: &Sidebar<'_>,
    palette: Palette,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    let renaming = props.inline_rename.as_ref().and_then(|rename| {
        matches!(
            rename.target,
            InlineRenameTarget::Chat {
                profile: p,
                session_id: sid,
            } if p == profile && sid == &chat.id
        )
        .then_some(rename.input)
    });
    let label = chat_display_title(chat);
    let profile_click = profile.to_owned();
    let sid_click = chat.id.clone();
    let on_select = props.on_select_chat.clone();
    let profile_ctx = profile.to_owned();
    let chat_ctx = chat.clone();
    let on_ctx = props.on_chat_context.clone();

    let inner = if let Some(input) = renaming {
        inline_rename_box("chat-rename-input", input, palette, window, cx).into_any_element()
    } else {
        div()
            .id(SharedString::from(format!("chat-row-{}", chat.id)))
            .test_support()
            .role(Role::Button)
            .aria_label(label.clone())
            .aria_selected(selected)
            .flex_1()
            .min_w_0()
            .h(px(tokens::CHAT_SUBROW_HEIGHT))
            .px(px(tokens::CHAT_SUBROW_PAD_X))
            .rounded(px(tokens::RADIUS_SIDEBAR_ROW))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(tokens::CHAT_SUBROW_GAP))
            .cursor_pointer()
            .when(selected, |d| d.bg(rgb(palette.bg_elevated)))
            .when(!selected, |d| d.hover(|s| s.bg(rgb(palette.bg_row_hover))))
            .on_click(move |_, window, cx| on_select(&profile_click, &sid_click, window, cx))
            .on_mouse_down(MouseButton::Right, move |event, window, cx| {
                cx.stop_propagation();
                on_ctx(
                    profile_ctx.clone(),
                    chat_ctx.clone(),
                    event.position,
                    window,
                    cx,
                );
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(tokens::FONT_SIZE_SM))
                    .line_height(px(tokens::LINE_HEIGHT_SM))
                    .when(selected, |d| d.font_weight(FontWeight::MEDIUM))
                    .text_color(if selected {
                        rgb(palette.text_primary)
                    } else {
                        rgba(palette.text_secondary)
                    })
                    .child(label),
            )
            .when(chat.pinned, |d| {
                d.child(
                    div()
                        .id(SharedString::from(format!("chat-pinned-{}", chat.id)))
                        .test_support()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(
                            Icon::Pin,
                            tokens::CHAT_PIN_ICON_SIZE,
                            tokens::CHAT_PIN_ICON_SIZE,
                            rgba(palette.icon_tertiary),
                        )),
                )
            })
            .when(chat.activity != Activity::Idle, |d| {
                d.child(chat_dot(
                    format!("chat-running-{}", chat.id),
                    palette.success_primary,
                ))
            })
            .when(chat.unread, |d| {
                d.child(chat_dot(
                    format!("chat-unread-{}", chat.id),
                    palette.accent_primary,
                ))
            })
            .into_any_element()
    };

    div()
        .w_full()
        .pl(px(tokens::CHAT_SUBROW_INDENT))
        .flex()
        .flex_row()
        .child(inner)
}

fn chat_dot(id: String, color: u32) -> impl IntoElement {
    div()
        .id(SharedString::from(id))
        .test_support()
        .w(px(tokens::CHAT_DOT_SIZE))
        .h(px(tokens::CHAT_DOT_SIZE))
        .rounded_full()
        .flex_shrink_0()
        .bg(rgb(color))
}

fn limit_chats(
    profile: &str,
    chats: &mut Vec<ChatSummary>,
    selected: Option<&str>,
    palette: Palette,
    window: &mut Window,
    cx: &mut App,
) -> Option<gpui_kit::base::ObservedElement<Stateful<Div>>> {
    const LIMIT: usize = 5;
    if chats.len() <= LIMIT {
        return None;
    }
    let id = SharedString::from(format!("chat-toggle-{profile}"));
    let expanded = window.use_keyed_state(id.clone(), cx, |_, _| false);
    let (label, glyph) = if *expanded.read(cx) {
        ("Show less", Icon::ChevronDown)
    } else {
        if let Some(index) = chats
            .iter()
            .position(|chat| match selected {
                Some(id) => chat.id == id,
                None => chat.is_bot_chat,
            })
            .filter(|&index| index >= LIMIT)
        {
            chats.swap(LIMIT - 1, index);
        }
        chats.truncate(LIMIT);
        ("Show more", Icon::ChevronRight)
    };
    Some(
        chat_action_row(id, label, glyph, palette).on_click(move |_, window, cx| {
            expanded.update(cx, |value, _| *value = !*value);
            window.refresh();
        }),
    )
}

fn chat_action_row(
    id: impl Into<ElementId>,
    label: &'static str,
    glyph: Icon,
    palette: Palette,
) -> gpui_kit::base::ObservedElement<Stateful<Div>> {
    div()
        .id(id)
        .test_support()
        .role(Role::Button)
        .aria_label(label)
        .flex_shrink_0()
        .h(px(tokens::CHAT_SUBROW_HEIGHT))
        .px(px(tokens::CHAT_SUBROW_PAD_X))
        .rounded(px(tokens::RADIUS_SIDEBAR_ROW))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(tokens::CHAT_SUBROW_GAP))
        .cursor_pointer()
        .hover(|s| s.bg(rgb(palette.bg_row_hover)))
        .child(icon(
            glyph,
            tokens::SECTION_CHEVRON_SIZE,
            tokens::SECTION_CHEVRON_SIZE,
            rgba(palette.icon_tertiary),
        ))
        .child(
            div()
                .text_size(px(tokens::FONT_SIZE_SM))
                .line_height(px(tokens::LINE_HEIGHT_SM))
                .text_color(rgba(palette.text_tertiary))
                .child(label),
        )
}

fn new_chat_subrow(
    profile: &str,
    palette: Palette,
    on_create_chat: CreateChatHandler,
) -> impl IntoElement {
    let profile = profile.to_owned();
    div()
        .w_full()
        .pl(px(tokens::CHAT_SUBROW_INDENT))
        .flex()
        .flex_row()
        .child(
            chat_action_row("sidebar-new-chat", "New chat", Icon::Plus, palette)
                .flex_1()
                .min_w_0()
                .on_click(move |_, window, cx| on_create_chat(&profile, window, cx)),
        )
}

fn chat_display_title(chat: &ChatSummary) -> String {
    if chat.is_bot_chat {
        BOT_CHAT_TITLE.to_owned()
    } else if chat.title.trim().is_empty() {
        UNTITLED_CHAT.to_owned()
    } else {
        chat.title.clone()
    }
}

fn inline_rename_box(
    id: &'static str,
    input: &Entity<InputState>,
    palette: Palette,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    let focused = input.read(cx).focus_handle(cx).is_focused(window);
    let focus_entity = input.clone();
    InputBase::new(id)
        .semantic_owner(input.entity_id())
        .role(RoleOverride::Presentational)
        .focused(focused)
        .flex_1()
        .min_w_0()
        .h(px(tokens::CHAT_SUBROW_HEIGHT))
        .px(px(tokens::CHAT_SUBROW_PAD_X))
        .rounded(px(tokens::RADIUS_MD))
        .bg(rgb(palette.bg_elevated))
        .border(px(tokens::BORDER_CONTROL))
        .border_color(rgb(palette.accent_primary))
        .flex()
        .items_center()
        .text_size(px(tokens::FONT_SIZE_SM))
        .line_height(px(tokens::LINE_HEIGHT_SM))
        .text_color(rgb(palette.text_primary))
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            cx.stop_propagation();
            let handle = focus_entity.read(cx).focus_handle(cx);
            window.focus(&handle, cx);
        })
        .child(input.clone())
}

fn hidden_group(
    hidden: &[BotSummary],
    props: &mut Sidebar<'_>,
    visible_profiles: &mut HashSet<String>,
    palette: Palette,
    cx: &mut App,
) -> impl IntoElement {
    let expanded = props.hidden_expanded;
    let on_toggle = props.on_toggle_hidden.clone();
    let count = hidden.len();
    let rows: Vec<AnyElement> = if expanded {
        hidden
            .iter()
            .map(|bot| {
                visible_profiles.insert(bot.profile.clone());
                hidden_bot_row(bot, props, palette, cx).into_any_element()
            })
            .collect()
    } else {
        Vec::new()
    };

    div()
        .mt(px(tokens::ROSTER_SECTION_PAD_TOP))
        .flex()
        .flex_col()
        .gap(px(tokens::CHAT_SUBROW_SPACING))
        .child(
            section_label_row(
                "sidebar-hidden-toggle",
                format!("Hidden ({count})"),
                expanded,
                palette,
            )
            .py(px(tokens::ROSTER_SECTION_PAD_BOTTOM))
            .rounded(px(tokens::RADIUS_SIDEBAR_ROW))
            .on_click(move |_, window, cx| on_toggle(window, cx)),
        )
        .when(expanded, |d| {
            d.child(
                div()
                    .id("sidebar-hidden-list")
                    .test_support()
                    .flex()
                    .flex_col()
                    .gap(px(tokens::CHAT_SUBROW_SPACING))
                    .children(rows),
            )
        })
}

fn section_label_row(
    id: impl Into<ElementId>,
    label: String,
    expanded: bool,
    palette: Palette,
) -> gpui_kit::base::ObservedElement<Stateful<Div>> {
    let chevron = if expanded {
        Icon::ChevronDown
    } else {
        Icon::ChevronRight
    };
    div()
        .id(id)
        .test_support()
        .role(Role::Button)
        .aria_label(label.clone())
        .px(px(tokens::ROSTER_SECTION_PAD_X))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(tokens::SECTION_HEADER_GAP))
        .cursor_pointer()
        .hover(|s| s.bg(rgb(palette.bg_row_hover)))
        .child(icon(
            chevron,
            tokens::SECTION_CHEVRON_SIZE,
            tokens::SECTION_CHEVRON_SIZE,
            rgba(palette.icon_tertiary),
        ))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(tokens::FONT_SIZE_XS))
                .line_height(px(tokens::LINE_HEIGHT_XS))
                .text_color(rgba(palette.text_secondary))
                .child(label),
        )
}

fn hidden_bot_row(
    bot: &BotSummary,
    props: &mut Sidebar<'_>,
    palette: Palette,
    cx: &mut App,
) -> impl IntoElement {
    let avatar_view = props
        .avatars
        .view_for(bot, tokens::HEADER_AVATAR_SIZE, props.appearance, cx);
    let profile_unhide = bot.profile.clone();
    let on_unhide = props.on_unhide_bot.clone();
    let bot_ctx = bot.clone();
    let on_ctx = props.on_bot_context.clone();

    div()
        .id(SharedString::from(format!("roster-row-{}", bot.profile)))
        .test_support()
        .role(Role::ListItem)
        .aria_label(bot.name.clone())
        .w_full()
        .h(px(tokens::ROSTER_HIDDEN_ROW_HEIGHT))
        .px(px(tokens::ROSTER_ROW_PAD_X))
        .rounded(px(tokens::RADIUS_SIDEBAR_ROW))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(tokens::ROSTER_ROW_GAP))
        .hover(|s| s.bg(rgb(palette.bg_row_hover)))
        .on_mouse_down(MouseButton::Right, move |event, window, cx| {
            cx.stop_propagation();
            on_ctx(bot_ctx.clone(), event.position, window, cx);
        })
        .child(
            div()
                .w(px(tokens::HEADER_AVATAR_SIZE))
                .h(px(tokens::HEADER_AVATAR_SIZE))
                .flex_shrink_0()
                .opacity(0.65)
                .child(avatar_view),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(tokens::FONT_SIZE_SM))
                .line_height(px(tokens::LINE_HEIGHT_SM))
                .text_color(rgba(palette.text_secondary))
                .child(bot.name.clone()),
        )
        .child(
            div()
                .id(SharedString::from(format!("roster-unhide-{}", bot.profile)))
                .test_support()
                .role(Role::Button)
                .aria_label(format!("Show {}", bot.name))
                .px(px(8.0))
                .py(px(2.0))
                .rounded(px(tokens::RADIUS_SM))
                .cursor_pointer()
                .hover(|s| s.bg(rgba(palette.bg_secondary_hover)))
                .text_size(px(tokens::FONT_SIZE_XS))
                .line_height(px(tokens::LINE_HEIGHT_XS))
                .text_color(rgb(palette.text_primary))
                .on_click(move |_, window, cx| on_unhide(&profile_unhide, window, cx))
                .child("Show"),
        )
}

fn rail_roster(
    pinned: &[&BotSummary],
    unpinned: &[&BotSummary],
    props: &mut Sidebar<'_>,
    visible_profiles: &mut HashSet<String>,
    palette: Palette,
    scroll: &ScrollHandle,
    cx: &mut App,
) -> impl IntoElement {
    let mut item = |bot: &&BotSummary, height: f32| {
        visible_profiles.insert(bot.profile.clone());
        rail_item(bot, height, props, palette, cx)
    };
    let pinned_items: Vec<AnyElement> = pinned
        .iter()
        .map(|bot| item(bot, tokens::RAIL_PINNED_HEIGHT))
        .collect();
    let unpinned_items: Vec<AnyElement> = unpinned
        .iter()
        .map(|bot| item(bot, tokens::RAIL_ROW_HEIGHT))
        .collect();
    let show_divider = !pinned.is_empty() && !unpinned.is_empty();

    div()
        .id("sidebar-roster")
        .test_support()
        .flex_1()
        .min_h_0()
        .track_scroll(scroll)
        .overflow_y_scroll()
        .mt(px(tokens::RAIL_TOP).max(gpui_kit::px(38.0)))
        .flex()
        .flex_col()
        .items_center()
        .children(pinned_items)
        .when(show_divider, |d| {
            d.child(
                div()
                    .id("sidebar-rail-divider")
                    .test_support()
                    .flex_shrink_0()
                    .w(px(tokens::RAIL_ITEM_WIDTH))
                    .h(px(tokens::SIDEBAR_EDGE_WIDTH))
                    .mt(px(tokens::RAIL_DIVIDER_GAP_ABOVE))
                    .mb(px(tokens::RAIL_DIVIDER_GAP_BELOW))
                    .bg(rgba(palette.border_secondary)),
            )
        })
        .children(unpinned_items)
}

fn rail_item(
    bot: &BotSummary,
    height: f32,
    props: &mut Sidebar<'_>,
    palette: Palette,
    cx: &mut App,
) -> AnyElement {
    let selected = props.selected == Some(bot.profile.as_str());
    let avatar_view =
        props
            .avatars
            .view_for(bot, tokens::ROSTER_AVATAR_PAINT, props.appearance, cx);
    let profile = bot.profile.clone();
    let hover_profile = profile.clone();
    let hover = props.on_rail_hover.clone();
    let attend = props.avatars.attend(&profile);
    let bot_ctx = bot.clone();
    let on_select = props.on_select.clone();
    let on_ctx = props.on_bot_context.clone();
    let attention_color = attention_color(bot.attention, palette);
    let group = SharedString::from(format!("roster-row-{}", bot.profile));
    let slop = if bot.pinned {
        0.0
    } else {
        tokens::ROSTER_ROW_PITCH - tokens::RAIL_ROW_HEIGHT
    };
    let preview = props.rail_popover.take_if(|(name, _)| *name == profile);

    div()
        .id(group.clone())
        .test_support()
        .group(group.clone())
        .role(Role::ListItem)
        .aria_label(row_label(bot))
        .aria_selected(selected)
        .flex_shrink_0()
        .pb(px(slop))
        .cursor_pointer()
        .on_hover(move |inside, window, cx| {
            attend(inside, window, cx);
            hover(&hover_profile, RailPart::Avatar, *inside, window, cx);
        })
        .on_click(move |_, window, cx| on_select(&profile, window, cx))
        .on_mouse_down(MouseButton::Right, move |event, window, cx| {
            cx.stop_propagation();
            on_ctx(bot_ctx.clone(), event.position, window, cx);
        })
        .when_some(preview, |row, (_, panel)| {
            let x = (props.width + tokens::SIDEBAR_EDGE_WIDTH + tokens::RAIL_ITEM_WIDTH) / 2.0
                + tokens::RAIL_POPOVER_OFFSET_X;
            row.child(local_popover(
                anchored().position(point(px(x), px(height / 2.0 - tokens::CHAT_SUBROW_HEIGHT))),
                panel,
            ))
        })
        .child(
            div()
                .id("roster-row-fill")
                .test_support()
                .w(px(tokens::RAIL_ITEM_WIDTH))
                .h(px(height))
                .rounded(px(tokens::RADIUS_SIDEBAR_ROW))
                .flex()
                .items_center()
                .justify_center()
                .when(selected, |d| d.bg(rgb(palette.bg_elevated)))
                .when(!selected, |d| {
                    d.group_hover(group.clone(), |s| s.bg(rgb(palette.bg_row_hover)))
                })
                .child(
                    div()
                        .id("roster-avatar")
                        .test_support()
                        .relative()
                        .w(px(tokens::ROSTER_AVATAR_SIZE))
                        .h(px(tokens::ROSTER_AVATAR_SIZE))
                        .flex_shrink_0()
                        .child(centred_avatar(
                            avatar_view,
                            tokens::ROSTER_AVATAR_SIZE,
                            tokens::ROSTER_AVATAR_PAINT,
                        ))
                        .when(bot.is_default, |d| {
                            d.child(star_badge(StarSize::Row, palette, selected, group.clone()))
                        })
                        .when_some(attention_color, |d, color| {
                            d.child(
                                div()
                                    .id("roster-unread")
                                    .test_support()
                                    .absolute()
                                    .top(px(0.0))
                                    .right(px(0.0))
                                    .w(px(tokens::UNREAD_DOT_ROW))
                                    .h(px(tokens::UNREAD_DOT_ROW))
                                    .rounded_full()
                                    .bg(rgb(color)),
                            )
                        }),
                ),
        )
        .into_any_element()
}

pub(crate) struct RailPopoverSpec<'a> {
    pub on_hover: RailHover,
    pub bot: &'a BotSummary,
    pub chats: &'a [ChatSummary],
    pub selected_chat: Option<&'a str>,
    pub palette: Palette,
    pub on_select_chat: SelectChatHandler,
    pub on_create_chat: CreateChatHandler,
    pub on_chat_context: ChatContextHandler,
    pub on_dismiss: ClickHandler,
}

pub(crate) fn rail_chats_popover(
    spec: RailPopoverSpec<'_>,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let RailPopoverSpec {
        on_hover,
        bot,
        chats,
        selected_chat,
        palette,
        on_select_chat,
        on_create_chat,
        on_chat_context,
        on_dismiss,
    } = spec;
    let profile = bot.profile.clone();
    let mut chats: Vec<_> = chats.iter().filter(|c| c.is_chat()).cloned().collect();
    let toggle = limit_chats(&profile, &mut chats, selected_chat, palette, window, cx);
    let rows: Vec<AnyElement> = chats
        .into_iter()
        .map(|chat| {
            let active = match selected_chat {
                Some(sid) => chat.id == sid,
                None => chat.is_bot_chat,
            };
            let label = chat_display_title(&chat);
            let p = profile.clone();
            let sid = chat.id.clone();
            let on_sel = on_select_chat.clone();
            let on_close = on_dismiss.clone();
            let p_ctx = profile.clone();
            let chat_ctx = chat.clone();
            let on_ctx = on_chat_context.clone();
            div()
                .id(SharedString::from(format!("rail-chat-row-{}", chat.id)))
                .test_support()
                .role(Role::ListItem)
                .aria_label(label.clone())
                .aria_selected(active)
                .w_full()
                .flex_shrink_0()
                .h(px(tokens::CHAT_SUBROW_HEIGHT))
                .px(px(tokens::CHAT_SUBROW_PAD_X))
                .rounded(px(tokens::RADIUS_MD))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(tokens::CHAT_SUBROW_GAP))
                .cursor_pointer()
                .when(active, |d| d.bg(rgba(palette.bg_active)))
                .when(!active, |d| d.hover(|s| s.bg(rgba(palette.bg_hover))))
                .on_click(move |_, window, cx| {
                    on_sel(&p, &sid, window, cx);
                    on_close(window, cx);
                })
                .on_mouse_down(MouseButton::Right, move |event, window, cx| {
                    cx.stop_propagation();
                    on_ctx(p_ctx.clone(), chat_ctx.clone(), event.position, window, cx);
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(tokens::FONT_SIZE_SM))
                        .line_height(px(tokens::LINE_HEIGHT_SM))
                        .text_color(rgb(palette.text_primary))
                        .child(label),
                )
                .when(chat.activity != Activity::Idle, |d| {
                    d.child(chat_dot(
                        format!("rail-chat-running-{}", chat.id),
                        palette.success_primary,
                    ))
                })
                .when(chat.unread, |d| {
                    d.child(chat_dot(
                        format!("rail-chat-unread-{}", chat.id),
                        palette.accent_primary,
                    ))
                })
                .into_any_element()
        })
        .collect();

    let p_new = profile.clone();
    let on_close_new = on_dismiss;

    div()
        .id("rail-chats-popover")
        .test_support()
        .role(Role::Menu)
        .aria_label(format!("{} chats", bot.name))
        .flex_shrink_0()
        .w(px(tokens::RAIL_POPOVER_WIDTH))
        .max_h(window.viewport_size().height - px(2.0 * tokens::MENU_VIEWPORT_MARGIN))
        .occlude()
        .on_click(|_, _, cx| cx.stop_propagation())
        .on_hover(move |inside, window, cx| {
            on_hover(&profile, RailPart::Preview, *inside, window, cx)
        })
        .overflow_y_scroll()
        .p(px(tokens::RAIL_POPOVER_PAD))
        .rounded(px(tokens::RADIUS_MENU))
        .popover_surface(palette)
        .flex()
        .flex_col()
        .gap(px(tokens::CHAT_SUBROW_SPACING))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .px(px(tokens::CHAT_SUBROW_PAD_X))
                .py(px(4.0))
                .text_size(px(tokens::FONT_SIZE_XS))
                .line_height(px(tokens::LINE_HEIGHT_XS))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgba(palette.text_secondary))
                .child(bot.name.clone()),
        )
        .children(rows)
        .children(toggle)
        .child(
            chat_action_row("rail-new-chat", "New chat", Icon::Plus, palette)
                .w_full()
                .on_click(move |_, window, cx| {
                    on_create_chat(&p_new, window, cx);
                    on_close_new(window, cx);
                }),
        )
        .popover_enter(SharedString::from(format!("rail-enter-{}", bot.profile)))
}

fn server_initial(server: &str) -> String {
    let host = server
        .split("://")
        .last()
        .unwrap_or(server)
        .trim_start_matches("www.");
    host.chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_default()
}

fn server_host(server: &str) -> &str {
    let host = server.split("://").last().unwrap_or(server);
    host.split('/').next().unwrap_or(host)
}

fn server_badge(server: &str, palette: Palette) -> impl IntoElement {
    div()
        .id("sidebar-server-avatar")
        .test_support()
        .w(px(tokens::SIDEBAR_HEADER_BUTTON_SIZE))
        .h(px(tokens::SIDEBAR_HEADER_BUTTON_SIZE))
        .flex_shrink_0()
        .rounded_full()
        .bg(rgb(palette.bg_elevated))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(tokens::FONT_SIZE_SM))
        .line_height(px(tokens::LINE_HEIGHT_SM))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgba(palette.text_secondary))
        .child(server_initial(server))
}

fn server_trigger(
    id: &'static str,
    props: &Sidebar<'_>,
) -> gpui_kit::base::ObservedElement<Stateful<Div>> {
    let on_server = props.on_server.clone();
    let bounds = Rc::new(Cell::new(Bounds::default()));
    let measured = bounds.clone();
    div()
        .id(id)
        .test_support()
        .role(Role::Button)
        .aria_label(server_host(props.server).to_owned())
        .relative()
        .flex_shrink_0()
        .cursor_pointer()
        .on_click(move |_, window, cx| on_server(bounds.get(), window, cx))
        .child(
            canvas(move |b, _, _| measured.set(b), |_, _, _, _| {})
                .absolute()
                .size_full(),
        )
}

fn expanded_footer(props: &Sidebar<'_>, palette: Palette) -> impl IntoElement {
    div()
        .id("sidebar-footer")
        .test_support()
        .relative()
        .flex_shrink_0()
        .h(px(
            tokens::SIDEBAR_FOOTER_HEIGHT + tokens::SIDEBAR_FOOTER_PAD_BOTTOM
        ))
        .pb(px(tokens::SIDEBAR_FOOTER_PAD_BOTTOM))
        .pl(px(tokens::SIDEBAR_FOOTER_PAD_LEFT))
        .pr(px(tokens::SIDEBAR_HEADER_PAD_RIGHT))
        .bg(rgb(palette.bg_sidebar))
        .flex()
        .flex_row()
        .items_center()
        .child(
            server_trigger("sidebar-server", props)
                .min_w_0()
                .h(px(tokens::SIDEBAR_FOOTER_HEIGHT))
                .pr(px(tokens::SERVER_PILL_PAD_RIGHT))
                .rounded_full()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(tokens::SERVER_PILL_GAP))
                .child(server_badge(props.server, palette))
                .child(
                    div()
                        .id("sidebar-server-name")
                        .test_support()
                        .min_w_0()
                        .truncate()
                        .text_size(px(tokens::FONT_SIZE_BASE))
                        .line_height(px(tokens::LINE_HEIGHT_BASE))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(palette.text_primary))
                        .child(server_host(props.server).to_owned()),
                ),
        )
}

fn rail_footer(
    props: &Sidebar<'_>,
    palette: Palette,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let stack: Vec<AnyElement> = [
        (
            "sidebar-search",
            "Search",
            Icon::Search,
            props.on_search.clone(),
        ),
        (
            "sidebar-new-bot",
            "New Bot",
            Icon::Plus,
            props.on_new_bot.clone(),
        ),
    ]
    .into_iter()
    .map(|(id, label, glyph, on_click)| {
        round_button(
            RoundButton {
                id,
                label: label.into(),
                size: tokens::RAIL_STACK_BUTTON_SIZE,
                bg: transparent_black(),
                hover_bg: rgba(palette.bg_hover).into(),
                shadows: Vec::new(),
                enabled: true,
            },
            icon(
                glyph,
                tokens::SIDEBAR_HEADER_ICON_SIZE,
                tokens::SIDEBAR_HEADER_ICON_SIZE,
                rgba(palette.icon_secondary),
            ),
            Some(Box::new(move |window, cx| on_click(window, cx))),
            window,
            cx,
        )
    })
    .collect();

    div()
        .id("sidebar-footer")
        .test_support()
        .flex_shrink_0()
        .pb(px(tokens::RAIL_PAD_BOTTOM))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(tokens::RAIL_STACK_PITCH - tokens::RAIL_STACK_BUTTON_SIZE))
        .children(stack)
        .child(
            server_trigger("sidebar-server", props)
                .w(px(tokens::RAIL_ITEM_WIDTH))
                .h(px(tokens::RAIL_PINNED_HEIGHT))
                .rounded(px(tokens::RADIUS_SIDEBAR_ROW))
                .flex()
                .items_center()
                .justify_center()
                .child(server_badge(props.server, palette)),
        )
}

fn section_header(
    name: &str,
    collapsed: bool,
    props: &Sidebar<'_>,
    palette: Palette,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let renaming = props.inline_rename.as_ref().and_then(|rename| {
        matches!(rename.target, InlineRenameTarget::Section { name: n } if n == name)
            .then_some(rename.input)
    });
    if let Some(input) = renaming {
        return div()
            .id(SharedString::from(format!("roster-section-{name}")))
            .test_support()
            .px(px(tokens::ROSTER_SECTION_PAD_X))
            .pt(px(tokens::ROSTER_SECTION_PAD_TOP))
            .pb(px(tokens::ROSTER_SECTION_PAD_BOTTOM))
            .flex()
            .child(inline_rename_box(
                "section-rename-input",
                input,
                palette,
                window,
                cx,
            ))
            .into_any_element();
    }

    let toggle_name = name.to_owned();
    let ctx_name = name.to_owned();
    let on_toggle = props.on_toggle_section.clone();
    let on_ctx = props.on_section_context.clone();

    section_label_row(
        SharedString::from(format!("roster-section-{name}")),
        name.to_owned(),
        !collapsed,
        palette,
    )
    .pt(px(tokens::ROSTER_SECTION_PAD_TOP))
    .pb(px(tokens::ROSTER_SECTION_PAD_BOTTOM))
    .rounded(px(tokens::RADIUS_SIDEBAR_ROW))
    .on_click(move |_, window, cx| on_toggle(&toggle_name, window, cx))
    .on_mouse_down(MouseButton::Right, move |event, window, cx| {
        cx.stop_propagation();
        on_ctx(ctx_name.clone(), event.position, window, cx);
    })
    .into_any_element()
}

fn roster_row(
    bot: &BotSummary,
    selected: bool,
    props: &mut Sidebar<'_>,
    palette: Palette,
    window: &Window,
    cx: &mut App,
) -> AnyElement {
    let avatar_view =
        props
            .avatars
            .view_for(bot, tokens::ROSTER_AVATAR_PAINT, props.appearance, cx);
    let attention = attention_color(bot.attention, palette);
    let preview_color = if bot.attention == Attention::NeedsAnswer {
        rgb(palette.warn_text)
    } else {
        rgba(palette.text_secondary)
    };
    let profile = bot.profile.clone();
    let bot_ctx = bot.clone();
    let on_select = props.on_select.clone();
    let on_ctx = props.on_bot_context.clone();
    let renaming = props.inline_rename.as_ref().and_then(|rename| {
        matches!(rename.target, InlineRenameTarget::Bot { profile: p } if p == &bot.profile)
            .then_some(rename.input)
    });
    let has_preview = renaming.is_none() && (!bot.preview.is_empty() || attention.is_some());
    let group = SharedString::from(format!("roster-row-{}", bot.profile));

    let name_el = if let Some(input) = renaming {
        inline_rename_box("bot-rename-input", input, palette, window, cx).into_any_element()
    } else {
        div()
            .id("roster-name")
            .test_support()
            .w_full()
            .truncate()
            .text_size(px(tokens::FONT_SIZE_LG))
            .line_height(px(tokens::ROSTER_NAME_LINE_HEIGHT))
            .font_weight(FontWeight::MEDIUM)
            .text_color(rgb(palette.text_primary))
            .child(bot.name.clone())
            .into_any_element()
    };

    div()
        .id(group.clone())
        .test_support()
        .group(group.clone())
        .role(Role::ListItem)
        .aria_label(row_label(bot))
        .aria_selected(selected)
        .w_full()
        .py(px(row_hit_slop()))
        .flex_shrink_0()
        .cursor_pointer()
        .on_click(move |_, window, cx| on_select(&profile, window, cx))
        .on_mouse_down(MouseButton::Right, move |event, window, cx| {
            cx.stop_propagation();
            on_ctx(bot_ctx.clone(), event.position, window, cx);
        })
        .on_drag(dragged(bot), props.avatars.drag_ghost())
        .when(props.avatars.is_dragged(&bot.profile, cx), |d| {
            d.opacity(tokens::DRAG_SOURCE_OPACITY)
        })
        .on_hover(props.avatars.attend(&bot.profile))
        .child(
            div()
                .id("roster-row-fill")
                .test_support()
                .w_full()
                .h(px(tokens::ROSTER_ROW_HEIGHT))
                .px(px(tokens::ROSTER_ROW_PAD_X))
                .rounded(px(tokens::RADIUS_SIDEBAR_ROW))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(tokens::ROSTER_ROW_GAP))
                .when(selected, |d| d.bg(rgb(palette.bg_elevated)))
                .when(!selected, |d| {
                    d.group_hover(group.clone(), |s| s.bg(rgb(palette.bg_row_hover)))
                })
                .child(
                    div()
                        .id("roster-avatar")
                        .test_support()
                        .relative()
                        .w(px(tokens::ROSTER_AVATAR_SIZE))
                        .h(px(tokens::ROSTER_AVATAR_SIZE))
                        .flex_shrink_0()
                        .child(centred_avatar(
                            avatar_view,
                            tokens::ROSTER_AVATAR_SIZE,
                            tokens::ROSTER_AVATAR_PAINT,
                        ))
                        .when(bot.is_default, |d| {
                            d.child(star_badge(StarSize::Row, palette, selected, group.clone()))
                        }),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .h_full()
                        .when(has_preview, |d| d.pt(px(tokens::ROSTER_NAME_TOP)))
                        .when(!has_preview, |d| d.justify_center())
                        .child(name_el)
                        .when(has_preview, |d| {
                            d.child(
                                div()
                                    .w_full()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(tokens::CHAT_SUBROW_GAP))
                                    .child(
                                        div()
                                            .id("roster-preview")
                                            .test_support()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_size(px(tokens::FONT_SIZE_SM))
                                            .line_height(px(tokens::LINE_HEIGHT_SM))
                                            .text_color(preview_color)
                                            .child(bot.preview.clone()),
                                    )
                                    .when_some(attention, |d, color| {
                                        d.child(
                                            div()
                                                .id("roster-unread")
                                                .test_support()
                                                .w(px(tokens::UNREAD_DOT_ROW))
                                                .h(px(tokens::UNREAD_DOT_ROW))
                                                .rounded_full()
                                                .flex_shrink_0()
                                                .bg(rgb(color)),
                                        )
                                    }),
                            )
                        }),
                ),
        )
        .into_any_element()
}

fn centred_avatar(view: AnyView, slot: f32, size: f32) -> impl IntoElement {
    let inset = px((slot - size) / 2.0);
    div()
        .id("roster-avatar-paint")
        .test_support()
        .absolute()
        .left(inset)
        .top(inset)
        .size(px(size))
        .child(view)
}

#[derive(Clone, Copy)]
enum StarSize {
    Tile,
    Row,
}

fn star_badge(
    size: StarSize,
    palette: Palette,
    selected: bool,
    group: SharedString,
) -> impl IntoElement {
    let ring = |color: u32| {
        vec![BoxShadow {
            color: rgb(color).into(),
            offset: point(px(0.0), px(0.0)),
            blur_radius: px(0.0),
            spread_radius: px(tokens::STAR_BADGE_RING),
            inset: false,
        }]
    };
    let surface = if selected {
        palette.bg_elevated
    } else {
        palette.bg_sidebar
    };
    let (disc, glyph) = match size {
        StarSize::Tile => (tokens::STAR_BADGE_DISC, tokens::STAR_BADGE_GLYPH),
        StarSize::Row => (tokens::STAR_BADGE_DISC_ROW, tokens::STAR_BADGE_GLYPH_ROW),
    };
    div()
        .id("roster-star-badge")
        .test_support()
        .role(Role::Image)
        .aria_label("Default Bot")
        .absolute()
        .bottom_0()
        .right_0()
        .w(px(disc))
        .h(px(disc))
        .rounded_full()
        .shadow(ring(surface))
        .when(!selected, |d| {
            d.group_hover(group, move |s| s.shadow(ring(palette.bg_row_hover)))
        })
        .bg(rgb(tokens::STAR_BADGE_COLOR))
        .flex()
        .items_center()
        .justify_center()
        .child(icon(Icon::Star, glyph, glyph, rgb(0xffffff)))
}

fn attention_color(attention: Attention, palette: Palette) -> Option<u32> {
    match attention {
        Attention::None => None,
        Attention::Unread => Some(palette.accent_primary),
        Attention::NeedsAnswer => Some(palette.warn_primary),
    }
}
