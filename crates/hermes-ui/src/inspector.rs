use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::{
    base::input::{InputBase, InputState},
    prelude::FluentBuilder as _,
    *,
};
use hermes_avatar::{Color, Identity, Look, Shape, pose};
use hermes_core::{BotSummary, McpServer, McpStatus, Routine, RoutineState, Row, RowBody, Step};

use crate::avatar::Avatar;
use crate::icon::{Icon, icon};
use crate::routine_dialog::RoutineActionHandler;
use crate::sidebar::{ClickHandler, DragStartHandler, activity_to_avatar_state};
use crate::steps::step_list;
use crate::tokens::{self, Appearance, Palette};

const NO_ROUTINES: &str = "No routines yet";
const NO_AGENT_SKILLS: &str = "No skills made yet";
const NO_TOOLS: &str = "No MCP servers configured";
const EMPTY_LIBRARY: &str = "Files and images from this chat show up here.";
const PAUSED: &str = "Paused";

pub type StringHandler = Rc<dyn Fn(&str, &mut Window, &mut App)>;
pub type RenameBotHandler = Rc<dyn Fn(&str, String, &mut Window, &mut App)>;
pub(crate) type TabHandler = Rc<dyn Fn(DetailsTab, &mut Window, &mut App)>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DetailsTab {
    #[default]
    Activity,
    Library,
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

pub(crate) struct DetailsCallbacks {
    pub on_close: ClickHandler,
    pub on_resize_start: DragStartHandler,
    pub on_resize_reset: ClickHandler,
    pub on_select_tab: TabHandler,
    pub on_edit_avatar: StringHandler,
    pub on_start_rename: ClickHandler,
    pub on_open_routine: RoutineActionHandler,
    pub on_pause_routine: RoutineActionHandler,
    pub on_resume_routine: RoutineActionHandler,
    pub on_new_routine: ClickHandler,
    pub on_toggle_skill: StringHandler,
    pub on_toggle_other_skills: ClickHandler,
    pub on_open_file: StringHandler,
}

pub(crate) struct DetailsPanel<'a> {
    pub bot: &'a BotSummary,
    pub routines: Option<&'a [Routine]>,
    pub skills: Option<&'a [SkillItem]>,
    pub expanded_skill: Option<&'a str>,
    pub skill_contents: &'a BTreeMap<String, String>,
    pub other_skills_open: bool,
    pub mcp_servers: Option<&'a [McpServer]>,
    pub steps: &'a [Step],
    pub rows: &'a [Row],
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

pub(crate) fn inspector(
    props: DetailsPanel<'_>,
    header: impl IntoElement,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let palette = props.palette;
    let width = props.width;
    let docked = props.docked;
    let progress = props.progress;
    let on_close = props.callbacks.on_close.clone();
    let resizer = resize_handle(
        props.callbacks.on_resize_start.clone(),
        props.callbacks.on_resize_reset.clone(),
    );
    let body = panel_body(&props, window, cx);

    if docked {
        let visible_width = (width * progress).max(0.0);
        return div()
            .id("inspector")
            .test_support()
            .relative()
            .w(px(visible_width))
            .h_full()
            .overflow_hidden()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .bg(rgb(palette.bg_pane))
            .child(header)
            .child(
                div()
                    .w(px(width))
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(body),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left_0()
                    .w(px(tokens::BORDER_HAIRLINE))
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
                .bg(rgb(palette.bg_elevated))
                .border(px(tokens::BORDER_HAIRLINE))
                .border_color(rgba(palette.border_secondary))
                .shadow(tokens::popover_shadows(palette))
                .flex()
                .flex_col()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(header)
                .child(body)
                .child(resizer),
        )
        .into_any_element()
}

pub(crate) fn bot_identity(bot: &BotSummary) -> Identity {
    let fallback = Identity::from_name(&bot.profile);
    let shape = Shape::parse(&bot.look_shape).unwrap_or(fallback.shape);
    let color = Color::parse(&bot.look_color).unwrap_or(fallback.color);
    Identity::from_look(Look { shape, color }, fallback.seed)
}

fn resize_handle(on_resize_start: DragStartHandler, on_resize_reset: ClickHandler) -> AnyElement {
    div()
        .id("inspector-resizer")
        .test_support()
        .absolute()
        .top_0()
        .bottom_0()
        .left_0()
        .w(px(tokens::SIDEBAR_RESIZER_WIDTH))
        .cursor(CursorStyle::ResizeLeftRight)
        .on_mouse_down(MouseButton::Left, move |event, window, cx| {
            cx.stop_propagation();
            if event.click_count >= 2 {
                on_resize_reset(window, cx);
            } else {
                on_resize_start(event.position, window, cx);
            }
        })
        .into_any_element()
}

fn panel_body(props: &DetailsPanel<'_>, window: &mut Window, cx: &mut App) -> impl IntoElement {
    let palette = props.palette;
    let bot = props.bot;
    let identity = bot_identity(bot);
    let accent = tokens::bot_accent(identity.color, props.appearance);
    let avatar_pose = pose(
        identity,
        activity_to_avatar_state(&bot.activity),
        props.avatar_t,
    );
    let profile = bot.profile.clone();
    let on_edit_avatar = props.callbacks.on_edit_avatar.clone();
    let on_start_rename = props.callbacks.on_start_rename.clone();

    let name_slot = match props.name_editor {
        Some(editor) => {
            let focused = editor.read(cx).focus_handle(cx).is_focused(window);
            InputBase::new("inspector-name-input")
                .semantic_owner(editor.entity_id())
                .focused(focused)
                .w(px(200.0))
                .h(px(28.0))
                .px(px(8.0))
                .rounded(px(tokens::RADIUS_MD))
                .bg(rgba(palette.bg_secondary))
                .border(px(tokens::BORDER_CONTROL))
                .border_color(rgb(palette.accent_primary))
                .text_size(px(tokens::FONT_SIZE_BASE))
                .line_height(px(tokens::LINE_HEIGHT_BASE))
                .text_color(rgb(palette.text_primary))
                .child(editor.clone())
                .into_any_element()
        }
        None => div()
            .id("inspector-name")
            .test_support()
            .role(Role::Button)
            .aria_label(bot.name.clone())
            .px(px(6.0))
            .py(px(2.0))
            .rounded(px(tokens::RADIUS_SM))
            .cursor_pointer()
            .hover(|s| s.bg(rgba(palette.bg_hover)))
            .text_size(px(tokens::FONT_SIZE_BASE))
            .line_height(px(tokens::LINE_HEIGHT_BASE))
            .font_weight(FontWeight::MEDIUM)
            .text_color(rgb(palette.text_primary))
            .on_click(move |_, window, cx| on_start_rename(window, cx))
            .child(bot.name.clone())
            .into_any_element(),
    };

    let tab_bar = tabs_bar(props.tab, palette, props.callbacks.on_select_tab.clone());
    let tab_body = match props.tab {
        DetailsTab::Activity => activity_tab(props, accent.cta_bg).into_any_element(),
        DetailsTab::Library => {
            library_tab(props.rows, palette, props.callbacks.on_open_file.clone())
                .into_any_element()
        }
    };

    div()
        .id("inspector-body")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .px(px(tokens::DETAILS_PAD_X))
        .pb(px(tokens::DETAILS_PAD_X))
        .flex()
        .flex_col()
        .child(
            div()
                .py(px(tokens::DETAILS_IDENTITY_PAD_Y))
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
                        .w(px(tokens::DETAILS_AVATAR_SIZE))
                        .h(px(tokens::DETAILS_AVATAR_SIZE))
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
                .child(name_slot)
                .when(!bot.description.is_empty(), |d| {
                    d.child(caption(
                        "inspector-description",
                        bot.description.clone(),
                        tokens::FONT_SIZE_SM,
                        tokens::LINE_HEIGHT_SM,
                        rgba(palette.text_secondary),
                    ))
                })
                .when(!bot.model.is_empty(), |d| {
                    d.child(caption(
                        "inspector-model",
                        bot.model.clone(),
                        tokens::FONT_SIZE_XS,
                        tokens::LINE_HEIGHT_XS,
                        rgba(palette.text_tertiary),
                    ))
                })
                .child(tab_bar),
        )
        .child(tab_body)
}

fn tabs_bar(active: DetailsTab, palette: Palette, on_select: TabHandler) -> impl IntoElement {
    div()
        .id("inspector-tabs")
        .test_support()
        .pt(px(4.0))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(4.0))
        .child(tab_pill(
            "inspector-tab-activity",
            "Activity",
            DetailsTab::Activity,
            active == DetailsTab::Activity,
            palette,
            on_select.clone(),
        ))
        .child(tab_pill(
            "inspector-tab-library",
            "Library",
            DetailsTab::Library,
            active == DetailsTab::Library,
            palette,
            on_select,
        ))
}

fn tab_pill(
    id: &'static str,
    label: &'static str,
    tab: DetailsTab,
    selected: bool,
    palette: Palette,
    on_select: TabHandler,
) -> impl IntoElement {
    div()
        .id(id)
        .test_support()
        .role(Role::Tab)
        .aria_label(label)
        .aria_selected(selected)
        .h(px(tokens::DETAILS_TAB_HEIGHT))
        .px(px(tokens::DETAILS_TAB_PAD_X))
        .rounded_full()
        .when(selected, |d| d.bg(rgba(palette.bg_active)))
        .hover(|s| s.bg(rgba(palette.bg_hover)))
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(tokens::FONT_SIZE_SM))
        .line_height(px(tokens::LINE_HEIGHT_SM))
        .font_weight(if selected {
            FontWeight::MEDIUM
        } else {
            FontWeight::NORMAL
        })
        .text_color(if selected {
            rgb(palette.text_primary)
        } else {
            rgba(palette.text_secondary)
        })
        .on_click(move |_, window, cx| on_select(tab, window, cx))
        .child(label)
}

fn activity_tab(props: &DetailsPanel<'_>, accent_bg: u32) -> impl IntoElement {
    let palette = props.palette;
    div()
        .id("inspector-activity")
        .test_support()
        .flex()
        .flex_col()
        .gap(px(tokens::DETAILS_SECTION_GAP))
        .when_some(props.routines, |d, routines| {
            d.child(routine_list(routines, accent_bg, palette, &props.callbacks))
        })
        .when_some(props.skills, |d, skills| {
            d.child(skills_section(
                skills,
                props.expanded_skill,
                props.skill_contents,
                props.other_skills_open,
                palette,
                &props.callbacks,
            ))
        })
        .when_some(props.mcp_servers, |d, servers| {
            d.child(tools_section(servers, palette))
        })
        .when(!props.steps.is_empty(), |d| {
            d.child(steps_section(props.steps, palette))
        })
}

fn caption(
    id: &'static str,
    text: String,
    size: f32,
    line_height: f32,
    color: Rgba,
) -> impl IntoElement {
    div()
        .id(id)
        .test_support()
        .role(Role::Label)
        .aria_label(text.clone())
        .w_full()
        .text_center()
        .text_size(px(size))
        .line_height(px(line_height))
        .text_color(color)
        .child(text)
}

fn section_heading(title: &'static str, palette: Palette) -> impl IntoElement {
    div()
        .px(px(tokens::ROUTINE_ROW_PAD_X))
        .pt(px(tokens::ROUTINE_HEADING_PAD_TOP))
        .pb(px(tokens::ROUTINE_HEADING_PAD_BOTTOM))
        .text_size(px(tokens::FONT_SIZE_XS))
        .line_height(px(tokens::LINE_HEIGHT_XS))
        .text_color(rgba(palette.text_secondary))
        .child(title)
}

fn section_card(palette: Palette) -> Div {
    div()
        .p(px(4.0))
        .rounded(px(tokens::RADIUS_ROW))
        .bg(rgba(palette.bg_secondary))
        .border(px(tokens::BORDER_HAIRLINE))
        .border_color(rgba(palette.border_tertiary))
        .flex()
        .flex_col()
        .gap(px(tokens::ROUTINE_LIST_GAP))
}

fn routine_list(
    routines: &[Routine],
    accent_bg: u32,
    palette: Palette,
    callbacks: &DetailsCallbacks,
) -> impl IntoElement {
    let on_new = callbacks.on_new_routine.clone();
    div()
        .id("inspector-routines")
        .test_support()
        .flex()
        .flex_col()
        .child(section_heading("Routines", palette))
        .child(
            section_card(palette)
                .when(routines.is_empty(), |d| {
                    d.child(
                        div()
                            .id("inspector-no-routines")
                            .test_support()
                            .px(px(tokens::ROUTINE_ROW_PAD_X))
                            .py(px(tokens::ROUTINE_ROW_PAD_Y))
                            .text_size(px(tokens::FONT_SIZE_SM))
                            .line_height(px(tokens::LINE_HEIGHT_SM))
                            .text_color(rgba(palette.text_quaternary))
                            .child(NO_ROUTINES),
                    )
                })
                .children(routines.iter().enumerate().map(|(index, routine)| {
                    routine_row(index, routine, accent_bg, palette, callbacks)
                }))
                .child(
                    div()
                        .id("inspector-new-routine")
                        .test_support()
                        .role(Role::Button)
                        .aria_label("New routine")
                        .px(px(tokens::ROUTINE_ROW_PAD_X))
                        .py(px(tokens::ROUTINE_ROW_PAD_Y))
                        .rounded(px(tokens::RADIUS_MD))
                        .cursor_pointer()
                        .hover(|s| s.bg(rgba(palette.bg_hover)))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(tokens::ROUTINE_ROW_GAP))
                        .text_size(px(tokens::FONT_SIZE_SM))
                        .line_height(px(tokens::LINE_HEIGHT_SM))
                        .text_color(rgba(palette.text_secondary))
                        .on_click(move |_, window, cx| on_new(window, cx))
                        .child(icon(Icon::Plus, 12.0, 12.0, rgba(palette.icon_secondary)))
                        .child("New routine"),
                ),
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
    let meta_line = routine_meta_line(routine);
    let open_id = routine.id.clone();
    let on_open = callbacks.on_open_routine.clone();
    let switch_id = routine.id.clone();
    let on_toggle = if active {
        callbacks.on_pause_routine.clone()
    } else {
        callbacks.on_resume_routine.clone()
    };

    div()
        .id(("inspector-routine", index))
        .test_support()
        .role(Role::ListItem)
        .aria_label(format!("{}, {subtitle}", routine.name))
        .px(px(tokens::ROUTINE_ROW_PAD_X))
        .py(px(tokens::ROUTINE_ROW_PAD_Y))
        .rounded(px(tokens::RADIUS_MD))
        .cursor_pointer()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(tokens::ROUTINE_ROW_GAP))
        .text_size(px(tokens::FONT_SIZE_SM))
        .line_height(px(tokens::LINE_HEIGHT_SM))
        .hover(|s| s.bg(rgba(palette.bg_hover)))
        .on_click(move |_, window, cx| on_open(&open_id, window, cx))
        .child(icon(
            glyph,
            tokens::ROUTINE_ICON_SIZE,
            tokens::ROUTINE_ICON_SIZE,
            color,
        ))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .truncate()
                        .text_color(rgb(palette.text_primary))
                        .child(routine.name.clone()),
                )
                .child(
                    div()
                        .truncate()
                        .text_color(rgba(palette.text_secondary))
                        .child(subtitle.to_owned()),
                )
                .when_some(meta_line, |d, line| {
                    d.child(
                        div()
                            .id(("inspector-routine-meta", index))
                            .test_support()
                            .truncate()
                            .text_size(px(tokens::FONT_SIZE_XS))
                            .line_height(px(tokens::LINE_HEIGHT_XS))
                            .text_color(rgba(palette.text_tertiary))
                            .child(line),
                    )
                }),
        )
        .child(routine_switch(
            index,
            active,
            accent_bg,
            palette,
            move |window, cx| on_toggle(&switch_id, window, cx),
        ))
}

fn routine_switch(
    index: usize,
    on: bool,
    accent_bg: u32,
    palette: Palette,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let thumb_offset = if on {
        tokens::DETAILS_SWITCH_WIDTH - tokens::DETAILS_SWITCH_THUMB - tokens::DETAILS_SWITCH_INSET
    } else {
        tokens::DETAILS_SWITCH_INSET
    };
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
        .relative()
        .w(px(tokens::DETAILS_SWITCH_WIDTH))
        .h(px(tokens::DETAILS_SWITCH_HEIGHT))
        .rounded_full()
        .flex_shrink_0()
        .bg(track_bg)
        .cursor_pointer()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            on_click(window, cx);
        })
        .child(
            div()
                .absolute()
                .top(px(tokens::DETAILS_SWITCH_INSET))
                .left(px(thumb_offset))
                .w(px(tokens::DETAILS_SWITCH_THUMB))
                .h(px(tokens::DETAILS_SWITCH_THUMB))
                .rounded_full()
                .bg(rgb(palette.text_on_primary)),
        )
}

fn routine_meta_line(routine: &Routine) -> Option<String> {
    let mut parts = Vec::new();
    if let Some(next) = routine.next_run.as_deref().filter(|s| !s.is_empty()) {
        parts.push(format!("Next: {next}"));
    }
    if let Some(last) = routine.last_run.as_deref().filter(|s| !s.is_empty()) {
        parts.push(format!("Last: {last}"));
    }
    if let Some(status) = routine.last_status.as_deref().filter(|s| !s.is_empty()) {
        parts.push(status.to_owned());
    }
    if parts.is_empty() {
        return None;
    }
    Some(parts.join(" · "))
}

fn skills_section(
    skills: &[SkillItem],
    expanded_skill: Option<&str>,
    contents: &BTreeMap<String, String>,
    other_open: bool,
    palette: Palette,
    callbacks: &DetailsCallbacks,
) -> impl IntoElement {
    let agent_skills: Vec<&SkillItem> = skills
        .iter()
        .filter(|s| s.provenance == SkillSource::Agent)
        .collect();
    let other_skills: Vec<&SkillItem> = skills
        .iter()
        .filter(|s| s.provenance != SkillSource::Agent)
        .collect();
    let counts_summary = other_skills_summary(&other_skills);
    let on_toggle_other = callbacks.on_toggle_other_skills.clone();

    div()
        .id("inspector-skills")
        .test_support()
        .flex()
        .flex_col()
        .child(section_heading("Skills it made", palette))
        .child(
            section_card(palette)
                .when(agent_skills.is_empty(), |d| {
                    d.child(
                        div()
                            .id("inspector-no-agent-skills")
                            .test_support()
                            .px(px(tokens::ROUTINE_ROW_PAD_X))
                            .py(px(tokens::ROUTINE_ROW_PAD_Y))
                            .text_size(px(tokens::FONT_SIZE_SM))
                            .line_height(px(tokens::LINE_HEIGHT_SM))
                            .text_color(rgba(palette.text_quaternary))
                            .child(NO_AGENT_SKILLS),
                    )
                })
                .children(agent_skills.iter().enumerate().map(|(index, skill)| {
                    let is_expanded = expanded_skill == Some(skill.name.as_str());
                    let text = contents.get(&skill.name).map(String::as_str);
                    agent_skill_row(
                        index,
                        skill,
                        is_expanded,
                        text,
                        palette,
                        callbacks.on_toggle_skill.clone(),
                    )
                })),
        )
        .child(
            div()
                .pt(px(6.0))
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .id("inspector-other-skills-toggle")
                        .test_support()
                        .role(Role::Button)
                        .aria_label(format!("Other skills, {counts_summary}"))
                        .px(px(tokens::ROUTINE_ROW_PAD_X))
                        .py(px(tokens::ROUTINE_ROW_PAD_Y))
                        .rounded(px(tokens::RADIUS_MD))
                        .cursor_pointer()
                        .hover(|s| s.bg(rgba(palette.bg_hover)))
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(6.0))
                        .on_click(move |_, window, cx| on_toggle_other(window, cx))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_size(px(tokens::FONT_SIZE_XS))
                                        .line_height(px(tokens::LINE_HEIGHT_XS))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(rgba(palette.text_secondary))
                                        .child("Other skills"),
                                )
                                .child(
                                    div()
                                        .id("inspector-other-skills-counts")
                                        .test_support()
                                        .truncate()
                                        .text_size(px(tokens::FONT_SIZE_XS))
                                        .line_height(px(tokens::LINE_HEIGHT_XS))
                                        .text_color(rgba(palette.text_tertiary))
                                        .child(counts_summary),
                                ),
                        )
                        .child(icon(
                            if other_open {
                                Icon::ChevronDown
                            } else {
                                Icon::ChevronRight
                            },
                            12.0,
                            12.0,
                            rgba(palette.icon_tertiary),
                        )),
                )
                .when(other_open, |d| {
                    d.child(other_skills_list(&other_skills, palette))
                }),
        )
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
    div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(
            div()
                .id(("inspector-agent-skill", index))
                .test_support()
                .role(Role::Button)
                .aria_label(skill.name.clone())
                .px(px(tokens::ROUTINE_ROW_PAD_X))
                .py(px(tokens::ROUTINE_ROW_PAD_Y))
                .rounded(px(tokens::RADIUS_MD))
                .cursor_pointer()
                .hover(|s| s.bg(rgba(palette.bg_hover)))
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(6.0))
                .on_click(move |_, window, cx| on_toggle(&name, window, cx))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .truncate()
                                .text_size(px(tokens::FONT_SIZE_SM))
                                .line_height(px(tokens::LINE_HEIGHT_SM))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(palette.text_primary))
                                .child(skill.name.clone()),
                        )
                        .when(!skill.description.is_empty(), |d| {
                            d.child(
                                div()
                                    .truncate()
                                    .text_size(px(tokens::FONT_SIZE_XS))
                                    .line_height(px(tokens::LINE_HEIGHT_XS))
                                    .text_color(rgba(palette.text_secondary))
                                    .child(skill.description.clone()),
                            )
                        }),
                )
                .child(icon(
                    if expanded {
                        Icon::ChevronDown
                    } else {
                        Icon::ChevronRight
                    },
                    12.0,
                    12.0,
                    rgba(palette.icon_tertiary),
                )),
        )
        .when(expanded, |d| {
            let body = content.unwrap_or("Loading skill...").to_owned();
            d.child(
                div()
                    .id("inspector-skill-content")
                    .test_support()
                    .role(Role::Label)
                    .aria_label(body.clone())
                    .mx(px(tokens::ROUTINE_ROW_PAD_X))
                    .mb(px(4.0))
                    .p(px(8.0))
                    .max_h(px(180.0))
                    .overflow_y_scroll()
                    .rounded(px(tokens::RADIUS_MD))
                    .bg(rgb(palette.bg_pane))
                    .border(px(tokens::BORDER_HAIRLINE))
                    .border_color(rgba(palette.border_tertiary))
                    .text_size(px(tokens::FONT_SIZE_XS))
                    .line_height(px(tokens::LINE_HEIGHT_XS))
                    .text_color(rgba(palette.text_secondary))
                    .child(body),
            )
        })
}

fn other_skills_list(other: &[&SkillItem], palette: Palette) -> impl IntoElement {
    let groups = [
        (SkillSource::Bundled, "Bundled"),
        (SkillSource::External, "External"),
        (SkillSource::Hub, "Hub"),
    ];
    section_card(palette)
        .id("inspector-other-skills-list")
        .test_support()
        .children(groups.into_iter().filter_map(|(source, heading)| {
            let matching: Vec<&&SkillItem> =
                other.iter().filter(|s| s.provenance == source).collect();
            if matching.is_empty() {
                return None;
            }
            let names = matching
                .iter()
                .take(6)
                .map(|s| s.name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            Some(
                div()
                    .px(px(tokens::ROUTINE_ROW_PAD_X))
                    .py(px(4.0))
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .text_size(px(tokens::FONT_SIZE_XS))
                            .line_height(px(tokens::LINE_HEIGHT_XS))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(palette.text_primary))
                            .child(format!("{heading} ({})", matching.len())),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(tokens::FONT_SIZE_XS))
                            .line_height(px(tokens::LINE_HEIGHT_XS))
                            .text_color(rgba(palette.text_tertiary))
                            .child(names),
                    ),
            )
        }))
}

pub(crate) fn other_skills_summary(other: &[&SkillItem]) -> String {
    let mut bundled = 0usize;
    let mut external = 0usize;
    let mut hub = 0usize;
    for skill in other {
        match skill.provenance {
            SkillSource::Bundled => bundled += 1,
            SkillSource::External => external += 1,
            SkillSource::Hub => hub += 1,
            SkillSource::Agent => {}
        }
    }
    let mut parts = Vec::new();
    for (count, label) in [(bundled, "bundled"), (external, "external"), (hub, "hub")] {
        if count > 0 {
            parts.push(format!("{count} {label}"));
        }
    }
    if parts.is_empty() {
        "None".to_owned()
    } else {
        parts.join(" · ")
    }
}

fn tools_section(servers: &[McpServer], palette: Palette) -> impl IntoElement {
    div()
        .id("inspector-tools")
        .test_support()
        .flex()
        .flex_col()
        .child(section_heading("Tools", palette))
        .child(
            section_card(palette)
                .when(servers.is_empty(), |d| {
                    d.child(
                        div()
                            .id("inspector-no-tools")
                            .test_support()
                            .px(px(tokens::ROUTINE_ROW_PAD_X))
                            .py(px(tokens::ROUTINE_ROW_PAD_Y))
                            .text_size(px(tokens::FONT_SIZE_SM))
                            .line_height(px(tokens::LINE_HEIGHT_SM))
                            .text_color(rgba(palette.text_quaternary))
                            .child(NO_TOOLS),
                    )
                })
                .children(servers.iter().enumerate().map(|(index, server)| {
                    let dot_color = mcp_dot_color(server.status, palette);
                    let detail = if server.needs_auth {
                        "Needs auth".to_owned()
                    } else if server.tools > 0 {
                        format!("{} tools", server.tools)
                    } else {
                        server.status.label().to_owned()
                    };
                    div()
                        .id(("inspector-mcp-server", index))
                        .test_support()
                        .role(Role::ListItem)
                        .aria_label(format!("{}, {detail}", server.name))
                        .px(px(tokens::ROUTINE_ROW_PAD_X))
                        .py(px(tokens::ROUTINE_ROW_PAD_Y))
                        .rounded(px(tokens::RADIUS_MD))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(tokens::ROUTINE_ROW_GAP))
                        .child(
                            div()
                                .id(("inspector-mcp-dot", index))
                                .test_support()
                                .w(px(tokens::STATUS_DOT_SIZE))
                                .h(px(tokens::STATUS_DOT_SIZE))
                                .rounded_full()
                                .flex_shrink_0()
                                .bg(dot_color),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(tokens::FONT_SIZE_SM))
                                .line_height(px(tokens::LINE_HEIGHT_SM))
                                .text_color(rgb(palette.text_primary))
                                .child(server.name.clone()),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_size(px(tokens::FONT_SIZE_XS))
                                .line_height(px(tokens::LINE_HEIGHT_XS))
                                .text_color(rgba(palette.text_tertiary))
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

fn steps_section(steps: &[Step], palette: Palette) -> impl IntoElement {
    div()
        .id("inspector-steps")
        .test_support()
        .flex()
        .flex_col()
        .child(section_heading("Steps", palette))
        .child(section_card(palette).child(step_list(steps, palette)))
}

fn library_tab(rows: &[Row], palette: Palette, on_open: StringHandler) -> impl IntoElement {
    let items = extract_library(rows);
    let is_empty = items.images.is_empty() && items.files.is_empty();
    div()
        .id("inspector-library")
        .test_support()
        .flex()
        .flex_col()
        .gap(px(tokens::DETAILS_SECTION_GAP))
        .when(is_empty, |d| {
            d.child(
                div()
                    .id("inspector-library-empty")
                    .test_support()
                    .py(px(24.0))
                    .px(px(tokens::ROUTINE_ROW_PAD_X))
                    .text_center()
                    .text_size(px(tokens::FONT_SIZE_SM))
                    .line_height(px(tokens::LINE_HEIGHT_SM))
                    .text_color(rgba(palette.text_tertiary))
                    .child(EMPTY_LIBRARY),
            )
        })
        .when(!items.images.is_empty(), |d| {
            d.child(library_images_grid(&items.images, palette, on_open.clone()))
        })
        .when(!items.files.is_empty(), |d| {
            d.child(library_files_list(&items.files, palette, on_open))
        })
}

fn library_images_grid(
    images: &[LibraryItem],
    palette: Palette,
    on_open: StringHandler,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .child(section_heading("Images", palette))
        .child(
            div()
                .id("inspector-library-images")
                .test_support()
                .grid()
                .grid_cols(2)
                .gap(px(8.0))
                .children(images.iter().enumerate().map(|(index, item)| {
                    let path = item.path.clone();
                    let open = on_open.clone();
                    let local_path = PathBuf::from(&item.path);
                    let preview = if local_path.is_file() {
                        img(local_path)
                            .w_full()
                            .h(px(64.0))
                            .rounded(px(tokens::RADIUS_SM))
                            .object_fit(ObjectFit::Cover)
                            .into_any_element()
                    } else {
                        div()
                            .w_full()
                            .h(px(64.0))
                            .rounded(px(tokens::RADIUS_SM))
                            .bg(rgba(palette.bg_active))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon(Icon::Image, 20.0, 20.0, rgba(palette.icon_secondary)))
                            .into_any_element()
                    };
                    div()
                        .id(("inspector-library-image", index))
                        .test_support()
                        .role(Role::Button)
                        .aria_label(item.name.clone())
                        .h(px(tokens::LIBRARY_IMAGE_TILE_HEIGHT))
                        .p(px(6.0))
                        .rounded(px(tokens::RADIUS_ROW))
                        .bg(rgba(palette.bg_secondary))
                        .border(px(tokens::BORDER_HAIRLINE))
                        .border_color(rgba(palette.border_tertiary))
                        .hover(|s| s.bg(rgba(palette.bg_hover)))
                        .cursor_pointer()
                        .flex()
                        .flex_col()
                        .justify_between()
                        .gap(px(4.0))
                        .on_click(move |_, window, cx| open(&path, window, cx))
                        .child(preview)
                        .child(
                            div()
                                .truncate()
                                .text_size(px(tokens::FONT_SIZE_XS))
                                .line_height(px(tokens::LINE_HEIGHT_XS))
                                .text_color(rgba(palette.text_secondary))
                                .child(item.name.clone()),
                        )
                })),
        )
}

fn library_files_list(
    files: &[LibraryItem],
    palette: Palette,
    on_open: StringHandler,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .child(section_heading("Files", palette))
        .child(
            section_card(palette)
                .id("inspector-library-files")
                .test_support()
                .children(files.iter().enumerate().map(|(index, item)| {
                    let path = item.path.clone();
                    let open = on_open.clone();
                    div()
                        .id(("inspector-library-file", index))
                        .test_support()
                        .role(Role::Button)
                        .aria_label(item.name.clone())
                        .px(px(tokens::ROUTINE_ROW_PAD_X))
                        .py(px(tokens::ROUTINE_ROW_PAD_Y))
                        .rounded(px(tokens::RADIUS_MD))
                        .hover(|s| s.bg(rgba(palette.bg_hover)))
                        .cursor_pointer()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(tokens::ROUTINE_ROW_GAP))
                        .on_click(move |_, window, cx| open(&path, window, cx))
                        .child(icon(
                            Icon::File,
                            tokens::ROUTINE_ICON_SIZE,
                            tokens::ROUTINE_ICON_SIZE,
                            rgba(palette.icon_secondary),
                        ))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(tokens::FONT_SIZE_SM))
                                .line_height(px(tokens::LINE_HEIGHT_SM))
                                .text_color(rgb(palette.text_primary))
                                .child(item.name.clone()),
                        )
                })),
        )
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
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(raw_path) = trimmed.strip_prefix("MEDIA:") {
            let path = raw_path.trim();
            if !path.is_empty() {
                let name = path_basename(path);
                let is_image = has_image_extension(path);
                push_library_item(items, seen, name, path.to_owned(), is_image);
            }
        }
    }
    let mut rest = text;
    while let Some(start) = rest.find("![") {
        let after = &rest[start + 2..];
        let Some(alt_end) = after.find("](") else {
            break;
        };
        let alt = after[..alt_end].trim();
        let url_start = &after[alt_end + 2..];
        let Some(url_end) = url_start.find(')') else {
            break;
        };
        let target = url_start[..url_end].trim();
        if !target.is_empty() {
            let name = if alt.is_empty() {
                path_basename(target)
            } else {
                alt.to_owned()
            };
            push_library_item(items, seen, name, target.to_owned(), true);
        }
        rest = &url_start[url_end + 1..];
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
        .rsplit('/')
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(clean)
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::{SkillItem, SkillSource, extract_library, other_skills_summary};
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

    #[test]
    fn other_skills_summary_counts_by_provenance() {
        let items = [
            SkillItem {
                name: "b1".to_owned(),
                description: String::new(),
                provenance: SkillSource::Bundled,
                enabled: true,
            },
            SkillItem {
                name: "b2".to_owned(),
                description: String::new(),
                provenance: SkillSource::Bundled,
                enabled: true,
            },
            SkillItem {
                name: "e1".to_owned(),
                description: String::new(),
                provenance: SkillSource::External,
                enabled: true,
            },
        ];
        let refs: Vec<&SkillItem> = items.iter().collect();
        assert_eq!(other_skills_summary(&refs), "2 bundled · 1 external");
        assert_eq!(other_skills_summary(&[]), "None");
    }
}
