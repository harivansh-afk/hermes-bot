use std::cell::Cell;
use std::collections::{BTreeMap, HashSet};
use std::rc::Rc;

use gpui_kit::{
    base::input::{InputBase, InputState},
    prelude::FluentBuilder as _,
    *,
};
use hermes_avatar::pose;
use hermes_core::{
    BotSummary, McpServer, McpStatus, Routine, RoutineState, Row, RowBody, Session, Step,
    SubagentStatus,
};

use crate::avatar::Avatar;
use crate::avatar_editor::bot_identity;
use crate::icon::{Icon, icon};
use crate::routine_dialog::{RoutineAction, RoutineIntent};
use crate::sidebar::{
    BoundsHandler, ClickHandler, DragStartHandler, activity_to_avatar_state, elevated_round_button,
};
use crate::steps::step_list;
use crate::surface::PopoverSurface as _;
use crate::tokens::px;
use crate::tokens::{self, Appearance, Palette};

mod inbox;

const NO_ROUTINES: &str = "No routines yet";
const NO_AGENT_SKILLS: &str = "No skills made yet";
const NO_TOOLS: &str = "No MCP servers configured";
const EMPTY_LIBRARY: &str = "Files and images from this chat show up here.";
const PAUSED: &str = "Paused";

pub type StringHandler = Rc<dyn Fn(&str, &mut Window, &mut App)>;
pub type SessionInspector = Rc<dyn Fn(hermes_core::InspectTarget, Option<String>) -> bool>;
pub(crate) type TabHandler = Rc<dyn Fn(DetailsTab, &mut Window, &mut App)>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DetailsTab {
    #[default]
    Activity,
    Session,
    Library,
}

impl DetailsTab {
    const ALL: [Self; 3] = [Self::Activity, Self::Session, Self::Library];

    const fn label(self) -> &'static str {
        match self {
            Self::Activity => "Activity",
            Self::Session => "Session",
            Self::Library => "Library",
        }
    }

    const fn id(self) -> &'static str {
        match self {
            Self::Activity => "inspector-tab-activity",
            Self::Session => "inspector-tab-session",
            Self::Library => "inspector-tab-library",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkillSource {
    Agent,
    External,
    Bundled,
    Hub,
}

impl SkillSource {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Agent => "Agent",
            Self::External => "External",
            Self::Bundled => "Bundled",
            Self::Hub => "Hub",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillItem {
    pub name: String,
    pub description: String,
    pub provenance: SkillSource,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LibraryItem {
    pub name: String,
    pub path: String,
    pub is_image: bool,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct LibraryItems {
    pub images: Vec<LibraryItem>,
    pub files: Vec<LibraryItem>,
}

#[derive(Default)]
pub(crate) struct Conversation {
    pub(crate) inspection: Option<std::sync::Arc<hermes_core::Inspection>>,
    pub(crate) running: Option<bool>,
    pub(crate) failed: bool,
    usage: Option<(String, String)>,
    children: BTreeMap<String, String>,
}

impl Conversation {
    pub(crate) fn update(&mut self, session: Option<&Session>) -> bool {
        let Some(session) = session else {
            let changed = self.usage.is_some() || !self.children.is_empty();
            self.usage = None;
            self.children.clear();
            return changed;
        };
        let usage = session.usage().map(|tokens| {
            let mut detail = format!("{} in · {} out", tokens.input, tokens.output);
            if let Some((used, limit)) = tokens.context {
                let estimate = if tokens.estimated { "≈" } else { "" };
                detail.push_str(&format!("\nContext: {estimate}{used} of {limit} tokens"));
            }
            (
                format!("{} · {} tokens", tokens.model, tokens.total),
                detail,
            )
        });
        let children_changed = &self.children != session.subagents();
        if children_changed {
            self.children.clone_from(session.subagents());
        }
        if self.usage == usage {
            return children_changed;
        }
        self.usage = usage;
        true
    }
}

pub(crate) struct DetailsCallbacks {
    pub on_refresh_session: ClickHandler,
    pub on_refresh_inbox: Option<ClickHandler>,
    pub on_mark_result: Option<crate::sidebar::MarkChatUnreadHandler>,
    pub on_open_result: crate::sidebar::SelectChatHandler,
    pub on_close: ClickHandler,
    pub on_manage: BoundsHandler,
    pub on_resize_start: DragStartHandler,
    pub on_resize_reset: ClickHandler,
    pub on_select_tab: TabHandler,
    pub on_edit_avatar: StringHandler,
    pub on_start_rename: ClickHandler,
    pub on_open_routine: StringHandler,
    pub on_routine: RoutineAction,
    pub on_new_routine: ClickHandler,
    pub on_toggle_skill: StringHandler,
    pub on_toggle_child: StringHandler,
    pub on_toggle_other_skills: ClickHandler,
    pub on_open_file: StringHandler,
    pub on_open_model: BoundsHandler,
}

pub(crate) struct DetailsPanel<'a> {
    pub bot: &'a BotSummary,
    pub routines: Option<&'a [Routine]>,
    pub routine_error: Option<&'a str>,
    pub inbox: Option<&'a hermes_core::Inbox>,
    pub clock: (i64, i64),
    pub skills: Option<&'a [SkillItem]>,
    pub reveal_skills: bool,
    pub expanded_skill: Option<&'a str>,
    pub skill_contents: &'a BTreeMap<String, String>,
    pub other_skills_open: bool,
    pub mcp_servers: Option<&'a [McpServer]>,
    pub steps: &'a [Step],
    pub conversation: &'a Conversation,
    pub expanded_child: Option<&'a str>,
    pub rows: &'a [Row],
    pub model: String,
    pub tab: DetailsTab,
    pub name_editor: Option<&'a Entity<InputState>>,
    pub avatar_t: f32,
    pub width: f32,
    pub docked: bool,
    pub progress: f32,
    pub appearance: Appearance,
    pub palette: Palette,
    pub callbacks: DetailsCallbacks,
}

struct SectionLink {
    id: &'static str,
    label: SharedString,
    on_click: ClickHandler,
}

pub(crate) fn inspector(props: DetailsPanel<'_>, window: &mut Window, cx: &mut App) -> AnyElement {
    let palette = props.palette;
    let width = props.width;
    let progress = props.progress;
    let on_close = props.callbacks.on_close.clone();
    let resizer = resize_handle(
        props.callbacks.on_resize_start.clone(),
        props.callbacks.on_resize_reset.clone(),
    );
    let header = panel_header(&props.callbacks, palette, window, cx);
    let body = panel_body(&props, window, cx);

    if props.docked {
        return div()
            .id("inspector")
            .test_support()
            .relative()
            .w(px(width * progress))
            .h_full()
            .overflow_hidden()
            .flex_shrink_0()
            .bg(rgb(palette.bg_pane))
            .child(
                div()
                    .w(px(width))
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(header)
                    .child(body),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left_0()
                    .w(px(tokens::BORDER_CONTROL))
                    .bg(rgba(palette.border_tertiary)),
            )
            .child(resizer)
            .into_any_element();
    }

    let slide_offset = (width + tokens::DETAILS_OVERLAY_INSET) * (1.0 - progress);
    div()
        .id("inspector-overlay")
        .test_support()
        .absolute()
        .inset_0()
        .on_mouse_down(MouseButton::Left, move |_, window, cx| on_close(window, cx))
        .child(
            div()
                .id("inspector")
                .test_support()
                .absolute()
                .top(px(tokens::DETAILS_OVERLAY_INSET))
                .bottom(px(tokens::DETAILS_OVERLAY_INSET))
                .right(px(tokens::DETAILS_OVERLAY_INSET - slide_offset))
                .w(px(width))
                .rounded(px(tokens::RADIUS_OVERLAY))
                .overflow_hidden()
                .popover_surface(palette)
                .flex()
                .flex_col()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(header)
                .child(body)
                .child(resizer),
        )
        .into_any_element()
}

fn panel_header(
    callbacks: &DetailsCallbacks,
    palette: Palette,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let gear_bounds = Rc::new(Cell::new(Bounds::default()));
    let measured = gear_bounds.clone();
    let on_manage = callbacks.on_manage.clone();
    let manage = elevated_round_button(
        "inspector-manage",
        "Manage Bot",
        icon(
            Icon::Gear,
            tokens::DETAILS_MANAGE_ICON_SIZE,
            tokens::DETAILS_MANAGE_ICON_SIZE,
            rgba(palette.icon_primary),
        ),
        palette,
        Rc::new(move |window, cx| on_manage(gear_bounds.get(), window, cx)),
        window,
        cx,
    );
    let close = elevated_round_button(
        "inspector-close",
        "Hide Bot details",
        icon(
            Icon::Close,
            tokens::DETAILS_CLOSE_ICON_SIZE,
            tokens::DETAILS_CLOSE_ICON_SIZE,
            rgba(palette.icon_primary),
        ),
        palette,
        callbacks.on_close.clone(),
        window,
        cx,
    );
    div()
        .id("inspector-header")
        .test_support()
        .w_full()
        .pt(px(tokens::DETAILS_HEADER_INSET))
        .px(px(tokens::DETAILS_HEADER_INSET))
        .flex_shrink_0()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .child(
            div()
                .relative()
                .child(
                    canvas(move |b, _, _| measured.set(b), |_, _, _, _| {})
                        .absolute()
                        .size_full(),
                )
                .child(manage),
        )
        .child(close)
        .into_any_element()
}

fn resize_handle(on_resize_start: DragStartHandler, on_resize_reset: ClickHandler) -> AnyElement {
    div()
        .id("inspector-resizer")
        .test_support()
        .absolute()
        .top_0()
        .bottom_0()
        .left_0()
        .w(px(tokens::DETAILS_SPLITTER_WIDTH))
        .cursor(CursorStyle::ResizeLeftRight)
        .on_mouse_down(MouseButton::Left, move |event, window, cx| {
            cx.stop_propagation();
            window.prevent_default();
            if event.click_count >= 2 {
                on_resize_reset(window, cx);
            } else {
                on_resize_start(event.position, window, cx);
            }
        })
        .into_any_element()
}

fn panel_body(props: &DetailsPanel<'_>, window: &mut Window, cx: &mut App) -> impl IntoElement {
    let scroll = window
        .use_keyed_state("details-scroll", cx, |_, _| ScrollHandle::new())
        .read(cx)
        .clone();
    let tab_body = match props.tab {
        DetailsTab::Activity => {
            let anchor = props.reveal_skills.then(|| {
                let anchor = ScrollAnchor::for_handle(scroll.clone());
                anchor.scroll_to(window, cx);
                window.on_next_frame(|window, _| window.refresh());
                anchor
            });
            activity_tab(props, anchor).into_any_element()
        }
        DetailsTab::Session => session_tab(props).into_any_element(),
        DetailsTab::Library => {
            library_tab(props.rows, props.palette, &props.callbacks.on_open_file).into_any_element()
        }
    };
    div()
        .id("inspector-body")
        .track_scroll(&scroll)
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .px(px(tokens::DETAILS_PAD_X))
        .pb(px(tokens::DETAILS_PAD_X))
        .flex()
        .flex_col()
        .child(identity(props, window, cx))
        .child(bot_section(props))
        .child(tab_body)
}

fn identity(props: &DetailsPanel<'_>, window: &Window, cx: &App) -> impl IntoElement {
    let bot = props.bot;
    let avatar_pose = pose(
        bot_identity(bot),
        activity_to_avatar_state(&bot.activity),
        props.avatar_t,
    );
    let profile = bot.profile.clone();
    let on_edit_avatar = props.callbacks.on_edit_avatar.clone();
    div()
        .pt(px(tokens::DETAILS_AVATAR_TOP_GAP))
        .pb(px(tokens::DETAILS_TABS_BOTTOM_GAP))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(tokens::DETAILS_IDENTITY_GAP))
        .child(
            div()
                .id("inspector-avatar")
                .test_support()
                .role(Role::Button)
                .aria_label("Edit Bot avatar")
                .size(px(tokens::DETAILS_AVATAR_SIZE))
                .rounded_full()
                .cursor_pointer()
                .flex_shrink_0()
                .on_click(move |_, window, cx| on_edit_avatar(&profile, window, cx))
                .child(Avatar::themed(
                    avatar_pose,
                    px(tokens::DETAILS_AVATAR_SIZE),
                    props.appearance,
                )),
        )
        .child(name_slot(props, window, cx))
        .child(tabs_bar(
            props.tab,
            props.palette,
            &props.callbacks.on_select_tab,
        ))
}

fn name_slot(props: &DetailsPanel<'_>, window: &Window, cx: &App) -> AnyElement {
    let palette = props.palette;
    if let Some(editor) = props.name_editor {
        let focused = editor.read(cx).focus_handle(cx).is_focused(window);
        return name_text(InputBase::new("inspector-name-input"), palette)
            .semantic_owner(editor.entity_id())
            .focused(focused)
            .w(px(tokens::DETAILS_NAME_EDITOR_WIDTH))
            .px(px(tokens::DETAILS_NAME_EDITOR_PAD_X))
            .rounded(px(tokens::RADIUS_MD))
            .bg(rgba(palette.bg_secondary))
            .border(px(tokens::BORDER_CONTROL))
            .border_color(rgb(palette.accent_primary))
            .child(editor.clone())
            .into_any_element();
    }
    let on_start_rename = props.callbacks.on_start_rename.clone();
    name_text(div(), palette)
        .id("inspector-name")
        .test_support()
        .role(Role::Button)
        .aria_label(props.bot.name.clone())
        .px(px(tokens::DETAILS_NAME_EDITOR_PAD_X))
        .rounded(px(tokens::RADIUS_SM))
        .cursor_pointer()
        .hover(|s| s.bg(rgba(palette.bg_hover)))
        .on_click(move |_, window, cx| on_start_rename(window, cx))
        .child(props.bot.name.clone())
        .into_any_element()
}

fn tabs_bar(active: DetailsTab, palette: Palette, on_select: &TabHandler) -> impl IntoElement {
    div()
        .id("inspector-tabs")
        .test_support()
        .role(Role::TabList)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(tokens::DETAILS_TAB_GAP))
        .children(DetailsTab::ALL.into_iter().map(|tab| {
            let selected = tab == active;
            let on_select = on_select.clone();
            div()
                .id(tab.id())
                .test_support()
                .role(Role::Tab)
                .aria_label(tab.label())
                .aria_selected(selected)
                .h(px(tokens::DETAILS_TAB_HEIGHT))
                .px(px(tokens::DETAILS_TAB_PAD_X))
                .rounded_full()
                .cursor_pointer()
                .flex()
                .items_center()
                .text_size(px(tokens::FONT_SIZE_SM))
                .line_height(px(tokens::LINE_HEIGHT_SM))
                .when(selected, |d| {
                    d.bg(rgba(palette.bg_secondary))
                        .text_color(rgb(palette.text_primary))
                })
                .when(!selected, |d| {
                    d.text_color(rgba(palette.text_secondary))
                        .hover(|s| s.text_color(rgb(palette.text_primary)))
                })
                .on_click(move |_, window, cx| on_select(tab, window, cx))
                .child(tab.label())
        }))
}

fn section(
    id: &'static str,
    title: &'static str,
    link: Option<SectionLink>,
    palette: Palette,
    content: impl IntoElement,
) -> impl IntoElement {
    div()
        .id(id)
        .test_support()
        .pb(px(tokens::DETAILS_SECTION_GAP))
        .flex()
        .flex_col()
        .gap(px(tokens::DETAILS_LABEL_GAP))
        .child(
            div()
                .h(px(tokens::DETAILS_LABEL_HEIGHT))
                .px(px(tokens::DETAILS_LABEL_PAD_X))
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .text_size(px(tokens::FONT_SIZE_SM))
                .line_height(px(tokens::LINE_HEIGHT_SM))
                .text_color(rgba(palette.text_secondary))
                .child(title)
                .when_some(link, |d, link| {
                    let on_click = link.on_click;
                    d.child(
                        div()
                            .id(link.id)
                            .test_support()
                            .role(Role::Button)
                            .aria_label(link.label.clone())
                            .cursor_pointer()
                            .hover(|s| s.text_color(rgb(palette.text_primary)))
                            .on_click(move |_, window, cx| on_click(window, cx))
                            .child(link.label),
                    )
                }),
        )
        .child(
            div()
                .id(SharedString::from(format!("{id}-card")))
                .test_support()
                .child(content),
        )
}

fn card(palette: Palette) -> Div {
    div()
        .w_full()
        .p(px(tokens::DETAILS_CARD_PAD))
        .rounded(px(tokens::RADIUS_CARD))
        .bg(rgb(palette.bg_elevated))
        .border(px(tokens::BORDER_CONTROL))
        .border_color(rgba(palette.border_tertiary))
        .flex()
        .flex_col()
}

fn row_shell(two_line: bool) -> Div {
    div()
        .w_full()
        .h(px(if two_line {
            tokens::DETAILS_ROW_HEIGHT_TWO_LINE
        } else {
            tokens::DETAILS_ROW_HEIGHT
        }))
        .px(px(tokens::DETAILS_ROW_PAD_X))
        .rounded(px(tokens::RADIUS_MD))
        .flex_shrink_0()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(tokens::DETAILS_ROW_GAP))
        .text_size(px(tokens::FONT_SIZE_BASE))
        .line_height(px(tokens::LINE_HEIGHT_BASE))
}

fn row_text(title: String, subtitle: Option<String>, palette: Palette) -> impl IntoElement {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .child(
            div()
                .truncate()
                .text_color(rgb(palette.text_primary))
                .child(title),
        )
        .when_some(subtitle, |d, line| {
            d.child(
                div()
                    .truncate()
                    .text_size(px(tokens::FONT_SIZE_SM))
                    .line_height(px(tokens::LINE_HEIGHT_SM))
                    .text_color(rgba(palette.text_secondary))
                    .child(line),
            )
        })
}

fn empty_row(id: &'static str, text: &'static str, palette: Palette) -> impl IntoElement {
    row_shell(false)
        .id(id)
        .test_support()
        .text_color(rgba(palette.text_tertiary))
        .child(text)
}

fn activity_tab(props: &DetailsPanel<'_>, anchor: Option<ScrollAnchor>) -> impl IntoElement {
    let palette = props.palette;
    let accent_bg = tokens::bot_accent(bot_identity(props.bot).color, props.appearance).cta_bg;
    div()
        .id("inspector-activity")
        .test_support()
        .flex()
        .flex_col()
        .when_some(props.conversation.usage.as_ref(), |d, (title, detail)| {
            d.child(usage_section(title, detail, palette))
        })
        .when(!props.conversation.children.is_empty(), |d| {
            d.child(subagents_section(props))
        })
        .when_some(props.routine_error, |d, error| {
            d.child(
                div()
                    .id("routine-list-error")
                    .test_support()
                    .text_size(px(tokens::FONT_SIZE_SM))
                    .text_color(rgb(palette.danger_text))
                    .child(error.to_owned()),
            )
        })
        .when_some(
            props
                .routines
                .filter(|rows| !rows.is_empty() || props.routine_error.is_none()),
            |d, routines| d.child(routine_list(routines, accent_bg, palette, &props.callbacks)),
        )
        .when_some(props.inbox, |d, results| {
            d.child(inbox::results(props, results))
        })
        .when_some(props.skills, |d, skills| {
            d.child(
                div()
                    .id("skills-anchor")
                    .anchor_scroll(anchor)
                    .child(skills_section(props, skills)),
            )
        })
        .when_some(props.mcp_servers, |d, servers| {
            d.child(tools_section(servers, palette))
        })
        .when(!props.steps.is_empty(), |d| {
            d.child(section(
                "inspector-steps",
                "Steps",
                None,
                palette,
                step_list(props.steps, palette),
            ))
        })
}

fn usage_section(title: &str, detail: &str, palette: Palette) -> impl IntoElement {
    section(
        "inspector-usage",
        "Conversation",
        None,
        palette,
        card(palette)
            .id("inspector-usage-summary")
            .test_support()
            .role(Role::Label)
            .aria_label(format!("{title}, {detail}"))
            .p(px(tokens::DETAILS_ROW_PAD_X))
            .text_size(px(tokens::FONT_SIZE_SM))
            .line_height(px(tokens::LINE_HEIGHT_SM))
            .text_color(rgba(palette.text_secondary))
            .child(
                div()
                    .text_color(rgb(palette.text_primary))
                    .child(title.to_owned()),
            )
            .child(detail.to_owned()),
    )
}

fn session_tab(props: &DetailsPanel<'_>) -> impl IntoElement {
    let palette = props.palette;
    let state = props.conversation.inspection.as_deref();
    let refresh = SectionLink {
        id: "inspector-refresh-session",
        label: "Refresh".into(),
        on_click: props.callbacks.on_refresh_session.clone(),
    };
    let usage = match state {
        _ if props.conversation.failed => "Could not load session.".into(),
        None => "Session unavailable.".into(),
        Some(_) if props.conversation.running.is_none() => "Open a chat to see usage.".into(),
        Some(s) => s.usage(),
    };
    let body = |id, text| card(palette).child(detail_body(id, text, palette));
    div()
        .flex()
        .flex_col()
        .child(section(
            "inspector-session",
            "Session model and usage",
            Some(refresh),
            palette,
            body("inspector-stats", usage),
        ))
        .when_some(state, |d, state| {
            d.when(props.conversation.running.is_some(), |d| {
                d.child(section(
                    "inspector-context",
                    "Context",
                    None,
                    palette,
                    body("inspector-context-content", state.context.clone()),
                ))
                .child(subagents_section(props))
            })
            .child(section(
                "inspector-profile",
                "Profile",
                None,
                palette,
                body("inspector-profile-content", state.profile.clone()),
            ))
        })
}

fn subagents_section(props: &DetailsPanel<'_>) -> impl IntoElement {
    let palette = props.palette;
    let state = props.conversation.inspection.as_deref();
    let mut children = Vec::new();
    let mut live = state
        .into_iter()
        .flat_map(|s| &s.agents)
        .map(|(id, title, detail)| (id, (title, detail)))
        .collect::<BTreeMap<_, _>>();
    for (index, row) in props.rows.iter().enumerate() {
        let RowBody::Subagent { id, title, status } = &row.body else {
            continue;
        };
        let mut detail = props
            .conversation
            .children
            .get(id)
            .cloned()
            .unwrap_or_default();
        if let Some((_, extra)) = live.remove(id)
            && *status == SubagentStatus::Running
        {
            detail.push('\n');
            detail.push_str(extra);
        }
        children.push(child_row(
            props,
            index,
            id,
            title,
            child_label(*status),
            detail,
        ));
    }
    for (index, (id, (title, detail))) in live.into_iter().enumerate() {
        children.push(child_row(
            props,
            props.rows.len() + index,
            id,
            title,
            "Live",
            detail.clone(),
        ));
    }
    let status = state.map(|s| s.agent_status.as_str()).unwrap_or_default();
    let empty = children.is_empty() && status.is_empty();
    section(
        "inspector-subagents",
        "Subagents",
        None,
        palette,
        card(palette)
            .children(children)
            .when(empty, |d| {
                d.child(empty_row("inspector-no-agents", "No subagents", palette))
            })
            .when(!status.is_empty(), |d| {
                d.child(detail_body(
                    "inspector-agent-status",
                    status.to_owned(),
                    palette,
                ))
            }),
    )
}

fn child_label(status: SubagentStatus) -> &'static str {
    match status {
        SubagentStatus::Queued => "Queued",
        SubagentStatus::Running => "Running",
        SubagentStatus::Completed => "Completed",
        SubagentStatus::Failed => "Failed",
    }
}

fn child_row(
    props: &DetailsPanel<'_>,
    index: usize,
    id: &str,
    title: &str,
    label: &str,
    mut detail: String,
) -> AnyElement {
    let palette = props.palette;
    let expanded = props.expanded_child == Some(id);
    let toggle = props.callbacks.on_toggle_child.clone();
    if expanded && props.conversation.failed {
        detail.push_str("\nCould not load subagent details.");
    } else if expanded
        && let Some(extra) = props
            .conversation
            .inspection
            .as_ref()
            .and_then(|s| s.child_detail(id))
    {
        if !detail.is_empty() {
            detail.push_str("\n\n");
        }
        detail.push_str(&extra);
    }
    let id = id.to_owned();
    div()
        .child(
            row_shell(true)
                .id(("inspector-child", index))
                .test_support()
                .role(Role::Button)
                .aria_label(format!("{title}, {label}"))
                .cursor_pointer()
                .hover(|s| s.bg(rgba(palette.bg_hover)))
                .on_click(move |_, window, cx| toggle(&id, window, cx))
                .child(row_text(title.to_owned(), Some(label.to_owned()), palette))
                .child(disclosure_icon(expanded, palette)),
        )
        .when(expanded, |d| {
            d.child(detail_body("inspector-child-content", detail, palette))
        })
        .into_any_element()
}

fn bot_section(props: &DetailsPanel<'_>) -> impl IntoElement {
    let palette = props.palette;
    let bot = props.bot;
    let description = (!bot.description.is_empty()).then(|| {
        row_shell(true)
            .id("inspector-description")
            .test_support()
            .role(Role::Label)
            .aria_label(bot.description.clone())
            .child(row_text(
                "Description".to_owned(),
                Some(bot.description.clone()),
                palette,
            ))
    });
    section(
        "inspector-bot",
        "Bot",
        None,
        palette,
        card(palette)
            .child(default_model(props))
            .children(description),
    )
}

fn default_model(props: &DetailsPanel<'_>) -> impl IntoElement {
    let palette = props.palette;
    let label = if props.model.is_empty() {
        "Choose model".to_owned()
    } else {
        props.model.clone()
    };
    let bounds = Rc::new(Cell::new(Bounds::default()));
    let measured = bounds.clone();
    let open = props.callbacks.on_open_model.clone();
    row_shell(false)
        .id("inspector-model")
        .test_support()
        .role(Role::Label)
        .aria_label(label.clone())
        .text_color(rgb(palette.text_primary))
        .child(div().flex_shrink_0().child("Default model"))
        .child(
            div()
                .id("inspector-model-button")
                .test_support()
                .role(Role::Button)
                .aria_label(label.clone())
                .relative()
                .flex_1()
                .min_w_0()
                .h(px(tokens::SETTINGS_CONTROL_HEIGHT))
                .rounded(px(tokens::RADIUS_CONTROL))
                .bg(rgba(palette.bg_secondary))
                .hover(|s| s.bg(rgba(palette.bg_hover)))
                .cursor_pointer()
                .flex()
                .items_center()
                .gap(px(tokens::SETTINGS_DROPDOWN_GAP))
                .pl(px(tokens::SETTINGS_DROPDOWN_PAD_RIGHT
                    + tokens::DETAILS_CHEVRON_SIZE
                    + tokens::SETTINGS_DROPDOWN_GAP))
                .pr(px(tokens::SETTINGS_DROPDOWN_PAD_RIGHT))
                .text_size(px(tokens::FONT_SIZE_SM))
                .line_height(px(tokens::LINE_HEIGHT_SM))
                .on_click(move |_, window, cx| open(bounds.get(), window, cx))
                .child(
                    canvas(move |b, _, _| measured.set(b), |_, _, _, _| {})
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full(),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_center()
                        .child(label),
                )
                .child(disclosure_icon(true, palette)),
        )
}

fn routine_list(
    routines: &[Routine],
    accent_bg: u32,
    palette: Palette,
    callbacks: &DetailsCallbacks,
) -> impl IntoElement {
    section(
        "inspector-routines",
        "Routines",
        Some(SectionLink {
            id: "inspector-new-routine",
            label: "Create routine".into(),
            on_click: callbacks.on_new_routine.clone(),
        }),
        palette,
        card(palette)
            .when(routines.is_empty(), |d| {
                d.child(empty_row("inspector-no-routines", NO_ROUTINES, palette))
            })
            .children(routines.iter().enumerate().map(|(index, routine)| {
                routine_row(index, routine, accent_bg, palette, callbacks)
            })),
    )
}

fn routine_row(
    index: usize,
    routine: &Routine,
    accent_bg: u32,
    palette: Palette,
    callbacks: &DetailsCallbacks,
) -> impl IntoElement {
    let active = routine.enabled && routine.state != RoutineState::Paused;
    let (glyph, color, subtitle) = if active {
        (
            Icon::Clock,
            rgb(palette.success_primary),
            routine.schedule.as_str(),
        )
    } else {
        (Icon::Pause, rgba(palette.icon_secondary), PAUSED)
    };
    let open_id = routine.id.clone();
    let on_open = callbacks.on_open_routine.clone();
    let switch_id = routine.id.clone();
    let on_toggle = callbacks.on_routine.clone();

    row_shell(true)
        .id(("inspector-routine", index))
        .test_support()
        .role(Role::ListItem)
        .aria_label(format!("{}, {subtitle}", routine.name))
        .cursor_pointer()
        .hover(|s| s.bg(rgba(palette.bg_hover)))
        .on_click(move |_, window, cx| on_open(&open_id, window, cx))
        .child(icon(
            glyph,
            tokens::DETAILS_ROW_ICON_SIZE,
            tokens::DETAILS_ROW_ICON_SIZE,
            color,
        ))
        .child(row_text(
            routine.name.clone(),
            Some(subtitle.to_owned()),
            palette,
        ))
        .child(routine_switch(
            index,
            active,
            accent_bg,
            palette,
            move |window, cx| on_toggle(&switch_id, RoutineIntent::toggle(active), window, cx),
        ))
}

fn routine_switch(
    index: usize,
    on: bool,
    accent_bg: u32,
    palette: Palette,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let track_bg = if on {
        rgb(accent_bg)
    } else {
        rgba(palette.bg_secondary_hover)
    };
    div()
        .id(("inspector-routine-switch", index))
        .test_support()
        .role(Role::Switch)
        .aria_label(if on {
            "Pause routine"
        } else {
            "Resume routine"
        })
        .aria_selected(on)
        .w(px(tokens::DETAILS_SWITCH_WIDTH))
        .h(px(tokens::DETAILS_SWITCH_HEIGHT))
        .p(px(tokens::DETAILS_SWITCH_INSET))
        .rounded_full()
        .flex_shrink_0()
        .flex()
        .flex_row()
        .when(on, |d| d.justify_end())
        .bg(track_bg)
        .cursor_pointer()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            on_click(window, cx);
        })
        .child(
            div()
                .size(px(tokens::DETAILS_SWITCH_THUMB))
                .rounded_full()
                .bg(rgb(palette.text_on_primary)),
        )
}

fn skills_section(props: &DetailsPanel<'_>, skills: &[SkillItem]) -> impl IntoElement {
    let palette = props.palette;
    let callbacks = &props.callbacks;
    let (agent_skills, other_skills): (Vec<&SkillItem>, Vec<&SkillItem>) = skills
        .iter()
        .partition(|skill| skill.provenance == SkillSource::Agent);
    let link_label = if props.other_skills_open {
        "Hide other skills"
    } else {
        "Other skills"
    };
    div()
        .child(section(
            "inspector-skills",
            "Skills it made",
            Some(SectionLink {
                id: "inspector-other-skills-toggle",
                label: link_label.into(),
                on_click: callbacks.on_toggle_other_skills.clone(),
            }),
            palette,
            card(palette)
                .when(agent_skills.is_empty(), |d| {
                    d.child(empty_row(
                        "inspector-no-agent-skills",
                        NO_AGENT_SKILLS,
                        palette,
                    ))
                })
                .children(agent_skills.iter().enumerate().map(|(index, skill)| {
                    agent_skill_row(
                        index,
                        skill,
                        props.expanded_skill == Some(skill.name.as_str()),
                        props.skill_contents.get(&skill.name).map(String::as_str),
                        palette,
                        callbacks.on_toggle_skill.clone(),
                    )
                })),
        ))
        .when(props.other_skills_open, |d| {
            d.child(section(
                "inspector-other-skills",
                "Other skills",
                None,
                palette,
                other_skills_list(&other_skills, palette),
            ))
        })
}

fn agent_skill_row(
    index: usize,
    skill: &SkillItem,
    expanded: bool,
    content: Option<&str>,
    palette: Palette,
    on_toggle: StringHandler,
) -> impl IntoElement {
    let name = skill.name.clone();
    let subtitle = (!skill.description.is_empty()).then(|| skill.description.clone());
    div()
        .flex()
        .flex_col()
        .child(
            row_shell(subtitle.is_some())
                .id(("inspector-agent-skill", index))
                .test_support()
                .role(Role::Button)
                .aria_label(skill.name.clone())
                .cursor_pointer()
                .hover(|s| s.bg(rgba(palette.bg_hover)))
                .on_click(move |_, window, cx| on_toggle(&name, window, cx))
                .child(icon(
                    Icon::Sparkle,
                    tokens::DETAILS_ROW_ICON_SIZE,
                    tokens::DETAILS_ROW_ICON_SIZE,
                    rgba(palette.icon_secondary),
                ))
                .child(row_text(skill.name.clone(), subtitle, palette))
                .child(disclosure_icon(expanded, palette)),
        )
        .when(expanded, |d| {
            let body = content.unwrap_or("Loading skill...").to_owned();
            d.child(detail_body("inspector-skill-content", body, palette))
        })
}

fn disclosure_icon(expanded: bool, palette: Palette) -> impl IntoElement {
    icon(
        if expanded {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        },
        tokens::DETAILS_CHEVRON_SIZE,
        tokens::DETAILS_CHEVRON_SIZE,
        rgba(palette.icon_tertiary),
    )
}

fn detail_body(id: &'static str, body: String, palette: Palette) -> impl IntoElement {
    div()
        .id(id)
        .test_support()
        .role(Role::Label)
        .aria_label(body.clone())
        .m(px(tokens::DETAILS_CARD_PAD))
        .p(px(tokens::DETAILS_CARD_PAD))
        .max_h(px(tokens::DETAILS_SKILL_CONTENT_MAX_HEIGHT))
        .overflow_y_scroll()
        .rounded(px(tokens::RADIUS_MD))
        .bg(rgb(palette.bg_pane))
        .text_size(px(tokens::FONT_SIZE_XS))
        .line_height(px(tokens::LINE_HEIGHT_XS))
        .text_color(rgba(palette.text_secondary))
        .child(body)
}

fn other_skills_list(other: &[&SkillItem], palette: Palette) -> impl IntoElement {
    card(palette)
        .id("inspector-other-skills-list")
        .test_support()
        .children(
            [
                SkillSource::Bundled,
                SkillSource::External,
                SkillSource::Hub,
            ]
            .into_iter()
            .filter_map(|source| {
                let names: Vec<&str> = other
                    .iter()
                    .filter(|s| s.provenance == source)
                    .map(|s| s.name.as_str())
                    .collect();
                (!names.is_empty()).then(|| {
                    row_shell(true).child(row_text(
                        format!("{} ({})", source.label(), names.len()),
                        Some(names.join(", ")),
                        palette,
                    ))
                })
            }),
        )
}

fn tools_section(servers: &[McpServer], palette: Palette) -> impl IntoElement {
    section(
        "inspector-tools",
        "Tools",
        None,
        palette,
        card(palette)
            .when(servers.is_empty(), |d| {
                d.child(empty_row("inspector-no-tools", NO_TOOLS, palette))
            })
            .children(servers.iter().enumerate().map(|(index, server)| {
                let detail = if server.needs_auth {
                    "Needs auth".to_owned()
                } else if server.tools > 0 {
                    format!("{} tools", server.tools)
                } else {
                    server.status.label().to_owned()
                };
                row_shell(false)
                    .id(("inspector-mcp-server", index))
                    .test_support()
                    .role(Role::ListItem)
                    .aria_label(format!("{}, {detail}", server.name))
                    .child(
                        div()
                            .id(("inspector-mcp-dot", index))
                            .test_support()
                            .size(px(tokens::STATUS_DOT_SIZE))
                            .rounded_full()
                            .flex_shrink_0()
                            .bg(mcp_dot_color(server.status, palette)),
                    )
                    .child(row_text(server.name.clone(), None, palette))
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_size(px(tokens::FONT_SIZE_SM))
                            .line_height(px(tokens::LINE_HEIGHT_SM))
                            .text_color(rgba(palette.text_secondary))
                            .child(detail),
                    )
            })),
    )
}

fn mcp_dot_color(status: McpStatus, palette: Palette) -> Rgba {
    match status {
        McpStatus::Connected => rgb(palette.success_primary),
        McpStatus::Connecting | McpStatus::Lazy | McpStatus::Configured => {
            rgb(palette.warn_primary)
        }
        McpStatus::Failed => rgb(palette.danger_primary),
        McpStatus::Disabled => rgba(palette.icon_quaternary),
    }
}

fn library_tab(rows: &[Row], palette: Palette, on_open: &StringHandler) -> impl IntoElement {
    let items = extract_library(rows);
    let is_empty = items.images.is_empty() && items.files.is_empty();
    div()
        .id("inspector-library")
        .test_support()
        .flex()
        .flex_col()
        .when(is_empty, |d| {
            d.child(
                card(palette).child(
                    div()
                        .id("inspector-library-empty")
                        .test_support()
                        .p(px(tokens::DETAILS_ROW_PAD_X))
                        .text_center()
                        .text_size(px(tokens::FONT_SIZE_SM))
                        .line_height(px(tokens::LINE_HEIGHT_SM))
                        .text_color(rgba(palette.text_tertiary))
                        .child(EMPTY_LIBRARY),
                ),
            )
        })
        .when(!items.images.is_empty(), |d| {
            d.child(library_section(
                "inspector-library-images",
                "Images",
                "inspector-library-image",
                &items.images,
                palette,
                on_open,
            ))
        })
        .when(!items.files.is_empty(), |d| {
            d.child(library_section(
                "inspector-library-files",
                "Files",
                "inspector-library-file",
                &items.files,
                palette,
                on_open,
            ))
        })
}

fn library_section(
    id: &'static str,
    title: &'static str,
    row_id: &'static str,
    items: &[LibraryItem],
    palette: Palette,
    on_open: &StringHandler,
) -> impl IntoElement {
    section(
        id,
        title,
        None,
        palette,
        card(palette).children(items.iter().enumerate().map(|(index, item)| {
            let path = item.path.clone();
            let open = on_open.clone();
            row_shell(false)
                .id((row_id, index))
                .test_support()
                .role(Role::Button)
                .aria_label(item.name.clone())
                .cursor_pointer()
                .hover(|s| s.bg(rgba(palette.bg_hover)))
                .on_click(move |_, window, cx| open(&path, window, cx))
                .child(library_thumb(item, palette))
                .child(row_text(item.name.clone(), None, palette))
        })),
    )
}

fn library_thumb(item: &LibraryItem, palette: Palette) -> AnyElement {
    if item.is_image {
        return crate::blocks::gateway_image(&item.path)
            .size(px(tokens::DETAILS_THUMB_SIZE))
            .rounded(px(tokens::RADIUS_SM))
            .object_fit(ObjectFit::Cover)
            .with_fallback(move || library_icon(Icon::Image, palette))
            .into_any_element();
    }
    library_icon(Icon::File, palette)
}

fn library_icon(glyph: Icon, palette: Palette) -> AnyElement {
    div()
        .size(px(tokens::DETAILS_THUMB_SIZE))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .child(icon(
            glyph,
            tokens::DETAILS_ROW_ICON_SIZE,
            tokens::DETAILS_ROW_ICON_SIZE,
            rgba(palette.icon_secondary),
        ))
        .into_any_element()
}

fn name_text<E: Styled>(element: E, palette: Palette) -> E {
    element
        .h(px(tokens::DETAILS_NAME_LINE_HEIGHT))
        .text_size(px(tokens::DETAILS_NAME_FONT_SIZE))
        .line_height(px(tokens::DETAILS_NAME_LINE_HEIGHT))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgb(palette.text_primary))
}

pub(crate) fn extract_library(rows: &[Row]) -> LibraryItems {
    let mut items = LibraryItems::default();
    let mut seen = HashSet::new();
    for row in rows {
        match &row.body {
            RowBody::User { attachments, .. } => {
                for att in attachments {
                    let is_image = att.mime.starts_with("image/") || has_image_extension(&att.path);
                    push_library_item(
                        &mut items,
                        &mut seen,
                        att.name.clone(),
                        att.path.clone(),
                        is_image,
                    );
                }
            }
            RowBody::Assistant { text, .. }
            | RowBody::Routine { text, .. }
            | RowBody::Relay { text, .. } => {
                extract_text_media(text, &mut items, &mut seen);
            }
            _ => {}
        }
    }
    items
}

fn extract_text_media(text: &str, items: &mut LibraryItems, seen: &mut HashSet<String>) {
    for file in hermes_blocks::artifacts(text) {
        let name = if file.label.is_empty() {
            path_basename(&file.path)
        } else {
            file.label
        };
        push_library_item(items, seen, name, file.path, file.is_image);
    }
}

fn push_library_item(
    items: &mut LibraryItems,
    seen: &mut HashSet<String>,
    name: String,
    path: String,
    is_image: bool,
) {
    if !seen.insert(path.clone()) {
        return;
    }
    let entry = LibraryItem {
        name,
        path,
        is_image,
    };
    if is_image {
        items.images.push(entry);
    } else {
        items.files.push(entry);
    }
}

fn has_image_extension(path: &str) -> bool {
    let clean = path.split(['?', '#']).next().unwrap_or(path);
    let Some(ext) = clean.rsplit('.').next() else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "ico"
    )
}

fn path_basename(path: &str) -> String {
    let clean = path.split(['?', '#']).next().unwrap_or(path);
    clean
        .rsplit(['/', '\\'])
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(clean)
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::extract_library;
    use hermes_core::{Attachment, Row, RowBody};

    fn make_row(body: RowBody) -> Row {
        let raw = serde_json::json!({ "id": 1, "body": body });
        serde_json::from_value(raw).unwrap()
    }

    #[test]
    fn extract_library_collects_media_lines_markdown_images_and_attachments() {
        let rows = vec![
            make_row(RowBody::User {
                submission_id: "s1".to_owned(),
                text: "see attached".to_owned(),
                attachments: vec![
                    Attachment {
                        name: "shot.png".to_owned(),
                        mime: "image/png".to_owned(),
                        path: "/tmp/shot.png".to_owned(),
                    },
                    Attachment {
                        name: "report.pdf".to_owned(),
                        mime: "application/pdf".to_owned(),
                        path: "/tmp/report.pdf".to_owned(),
                    },
                ],
            }),
            make_row(RowBody::Assistant {
                turn_id: "t1".to_owned(),
                segment: 0,
                text: "Here are outputs:\nMEDIA:/tmp/chart.webp\nMEDIA:/tmp/data.csv\n![diagram](/tmp/arch.svg)\nMEDIA:/tmp/shot.png"
                    .to_owned(),
                streaming: false,
            }),
        ];
        let lib = extract_library(&rows);
        let img_names: Vec<&str> = lib.images.iter().map(|i| i.name.as_str()).collect();
        let file_names: Vec<&str> = lib.files.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(img_names, vec!["shot.png", "chart.webp", "diagram"]);
        assert_eq!(file_names, vec!["report.pdf", "data.csv"]);
    }
}
