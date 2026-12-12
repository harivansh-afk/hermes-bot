pub(crate) mod find;
mod math;

use std::borrow::Cow;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::{base::TextViewStyle, prelude::FluentBuilder as _, *};
use hermes_avatar::Color;
use hermes_blocks::{
    Alignment, Block, BlockKind, CalloutKind, GitHubKind, Image, InlineCodeKind, InlineSpan,
    LinkKind, MediaKind, inline_spans,
};
use hermes_core::{Attachment, RowId};

use crate::icon::{Icon, icon};
use crate::tokens::px;
use crate::tokens::{self, Appearance, BotAccent, Palette};

pub type OpenUrlHandler = Arc<dyn Fn(&str, &mut Window, &mut App) + Send + Sync>;
pub type OpenFileHandler = Arc<dyn Fn(&str, &mut Window, &mut App) + Send + Sync>;
pub(crate) type CodeKey = (RowId, usize);
pub(crate) type ToggleCodeHandler = Rc<dyn Fn(CodeKey, &mut Window, &mut App)>;
pub(crate) type CopyCodeHandler = Rc<dyn Fn(CodeKey, String, &mut Window, &mut App)>;
pub(crate) type OpenMermaidHandler = Rc<dyn Fn(u64, String, &mut Window, &mut App)>;
pub(crate) type CloseModalHandler = Rc<dyn Fn(&mut Window, &mut App)>;

const MERMAID_CACHE_CAP: usize = 64;
const MERMAID_INLINE_SCALE: f32 = 1.0;
const MERMAID_MODAL_SCALE: f32 = 2.0;
const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0100_0000_01b3;
const CODE_GROUP: &str = "block-code-group";

#[derive(Clone)]
pub(crate) enum MermaidEntry {
    Pending,
    Ready {
        image: Arc<RenderImage>,
        parsed: Arc<ParsedSvg>,
    },
    Failed,
}

#[derive(Default)]
pub(crate) struct MermaidCache {
    entries: HashMap<(u64, bool), MermaidEntry>,
    order: VecDeque<(u64, bool)>,
}

impl MermaidCache {
    pub(crate) fn insert(&mut self, hash: u64, appearance: Appearance, entry: MermaidEntry) {
        let key = (hash, appearance == Appearance::Dark);
        if !self.entries.contains_key(&key) {
            if self.order.len() >= MERMAID_CACHE_CAP
                && let Some(oldest) = self.order.pop_front()
            {
                self.entries.remove(&oldest);
            }
            self.order.push_back(key);
        }
        self.entries.insert(key, entry);
    }

    pub(crate) fn get(&self, hash: u64, appearance: Appearance) -> Option<&MermaidEntry> {
        self.entries.get(&(hash, appearance == Appearance::Dark))
    }

    pub(crate) fn zoom_image(
        &self,
        hash: u64,
        appearance: Appearance,
        renderer: &SvgRenderer,
    ) -> Option<Arc<RenderImage>> {
        let MermaidEntry::Ready { image, parsed } = self.get(hash, appearance)? else {
            return None;
        };
        renderer
            .render_parsed(parsed, MERMAID_MODAL_SCALE)
            .ok()
            .or_else(|| Some(image.clone()))
    }
}

pub(crate) struct BlockRenderContext<'a> {
    pub(crate) row_id: RowId,
    pub(crate) find: find::Marks,
    pub(crate) appearance: Appearance,
    pub(crate) bot_color: Color,
    pub(crate) max_w: f32,
    pub(crate) card_max_w: f32,
    pub(crate) text_system: Arc<TextSystem>,
    pub(crate) font: Font,
    pub(crate) expanded_code: &'a HashSet<CodeKey>,
    pub(crate) copied_code: Option<CodeKey>,
    pub(crate) on_toggle_code: ToggleCodeHandler,
    pub(crate) on_copy_code: CopyCodeHandler,
    pub(crate) on_open_mermaid: OpenMermaidHandler,
    pub(crate) on_open_url: Option<OpenUrlHandler>,
    pub(crate) on_open_file: Option<OpenFileHandler>,
}

pub(crate) fn source_hash(source: &str) -> u64 {
    let mut hash = FNV_OFFSET;
    for byte in source.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

pub(crate) fn mermaid_theme(appearance: Appearance) -> mermaid_svg::Theme {
    match appearance {
        Appearance::Light => mermaid_svg::Theme {
            fg: Cow::Borrowed("#1c1c1c"),
            fg_muted: Cow::Borrowed("#666666"),
            bg: Cow::Borrowed("#ffffff"),
            flow_node_fill: Cow::Borrowed("#f5f5f5"),
            flow_node_stroke: Cow::Borrowed("#888888"),
            flow_edge_stroke: Cow::Borrowed("#363636"),
            flow_label_bg: Cow::Borrowed("#ffffff"),
            flow_cluster_fill: Cow::Borrowed("#fafafa"),
            flow_cluster_stroke: Cow::Borrowed("#cccccc"),
            ..mermaid_svg::Theme::neutral()
        },
        Appearance::Dark => mermaid_svg::Theme {
            fg: Cow::Borrowed("#f5f5f5"),
            fg_muted: Cow::Borrowed("#a8a8a8"),
            bg: Cow::Borrowed("#1f1f1f"),
            flow_node_fill: Cow::Borrowed("#2c2c2c"),
            flow_node_stroke: Cow::Borrowed("#777777"),
            flow_edge_stroke: Cow::Borrowed("#c8c8c8"),
            flow_label_bg: Cow::Borrowed("#1f1f1f"),
            flow_cluster_fill: Cow::Borrowed("#252525"),
            flow_cluster_stroke: Cow::Borrowed("#555555"),
            ..mermaid_svg::Theme::dark()
        },
    }
}

pub(crate) fn rasterize_mermaid(
    source: &str,
    appearance: Appearance,
    renderer: &SvgRenderer,
) -> Option<(Arc<RenderImage>, Arc<ParsedSvg>)> {
    let theme = mermaid_theme(appearance);
    let svg = mermaid_svg::render_with(source, &theme).ok()?;
    let parsed = renderer.parse_svg(svg.as_bytes()).ok()?;
    let image = renderer.render_parsed(&parsed, MERMAID_INLINE_SCALE).ok()?;
    Some((image, Arc::new(parsed)))
}

pub(crate) fn render_blocks(
    blocks: &[Block],
    mermaid: &MermaidCache,
    ctx: &BlockRenderContext<'_>,
) -> Vec<AnyElement> {
    blocks
        .iter()
        .enumerate()
        .map(|(idx, block)| {
            div()
                .id(("block-slot", idx))
                .test_support()
                .w_full()
                .child(render_block(idx, block, mermaid, ctx))
                .into_any_element()
        })
        .collect()
}

pub(crate) fn missing_mermaid_jobs(
    blocks: &[Block],
    appearance: Appearance,
    mermaid: &MermaidCache,
) -> Vec<(u64, String)> {
    let mut jobs = Vec::new();
    for block in blocks {
        if let BlockKind::Mermaid { source, .. } = &block.kind {
            let hash = source_hash(source);
            if mermaid.get(hash, appearance).is_none() {
                jobs.push((hash, source.clone()));
            }
        }
    }
    jobs
}

fn render_block(
    idx: usize,
    block: &Block,
    mermaid: &MermaidCache,
    ctx: &BlockRenderContext<'_>,
) -> AnyElement {
    let palette = tokens::palette(ctx.appearance);
    let accent = tokens::bot_accent(ctx.bot_color, ctx.appearance);
    match &block.kind {
        BlockKind::Prose => render_prose(idx, &block.source, palette, accent, ctx),
        BlockKind::Code { lang, text, .. } => {
            render_code_block(idx, lang.as_deref(), text, palette, ctx)
        }
        BlockKind::Table {
            header,
            rows,
            alignments,
        } => render_table_block(idx, &block.source, header, rows, alignments, palette, ctx),
        BlockKind::Mermaid { source, .. } => {
            render_mermaid_block(idx, source, mermaid, palette, ctx)
        }
        BlockKind::DisplayMath { tex, closed } => math::render(tex, *closed, palette),
        BlockKind::Image(image) => render_image_block(image, palette, ctx),
        BlockKind::ImageRow(images) => render_image_row_block(idx, images, palette, ctx),
        BlockKind::LinkCard { url } => render_link_card(idx, url, palette, accent, ctx),
        BlockKind::Media { path, kind } => render_media_block(idx, path, *kind, palette, ctx),
        BlockKind::TaskItem { checked, text } => {
            render_task_item(idx, *checked, text, palette, accent, ctx)
        }
        BlockKind::Callout { kind, body } => render_callout_block(idx, *kind, body, palette, ctx),
    }
}

fn render_prose(
    idx: usize,
    source: &str,
    palette: Palette,
    accent: BotAccent,
    ctx: &BlockRenderContext<'_>,
) -> AnyElement {
    let trimmed = source.trim();
    if trimmed.is_empty() {
        return div().into_any_element();
    }
    if !has_block_markdown(trimmed) {
        let spans = inline_spans(trimmed);
        if has_special_inline_span(&spans) && !ctx.find.matches(trimmed) {
            return render_inline_chips(idx, &spans, palette, accent, ctx);
        }
    }
    ctx.find.markdown(
        ("block-prose", idx),
        trimmed.to_owned(),
        text_view_style(ctx.appearance, ctx.bot_color),
        ctx.on_open_url.clone(),
    )
}

fn has_block_markdown(text: &str) -> bool {
    text.lines().any(|line| {
        let t = line.trim_start();
        t.starts_with('#')
            || t.starts_with('>')
            || t.starts_with("- ")
            || t.starts_with("* ")
            || t.starts_with("+ ")
            || t.starts_with("---")
            || t.starts_with("***")
            || starts_with_ordered_list(t)
    })
}

fn starts_with_ordered_list(line: &str) -> bool {
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    digits > 0 && line[digits..].starts_with(". ")
}

fn has_special_inline_span(spans: &[InlineSpan]) -> bool {
    spans.iter().any(|span| {
        matches!(
            span,
            InlineSpan::Link {
                kind: LinkKind::GitHub { .. } | LinkKind::Citation { .. },
                ..
            } | InlineSpan::Code {
                kind: InlineCodeKind::FilePath(_),
                ..
            }
        )
    })
}

fn render_inline_chips(
    block_idx: usize,
    spans: &[InlineSpan],
    palette: Palette,
    accent: BotAccent,
    ctx: &BlockRenderContext<'_>,
) -> AnyElement {
    let mut children: Vec<AnyElement> = Vec::new();
    for (span_idx, span) in spans.iter().enumerate() {
        match span {
            InlineSpan::Text(text) => push_text_words(&mut children, text, palette),
            InlineSpan::Link {
                label,
                kind,
                trailing_punctuation,
            } => {
                children.push(
                    div()
                        .id(("inline-slot", span_idx))
                        .child(render_link_span(
                            block_idx * 100 + span_idx,
                            label,
                            kind,
                            trailing_punctuation,
                            palette,
                            accent,
                            ctx,
                        ))
                        .into_any_element(),
                );
            }
            InlineSpan::Code { text, kind } => {
                children.push(
                    div()
                        .id(("inline-slot", span_idx))
                        .child(render_code_span(
                            block_idx * 100 + span_idx,
                            text,
                            kind,
                            palette,
                            ctx,
                        ))
                        .into_any_element(),
                );
            }
        }
    }
    div()
        .id(("block-prose-chips", block_idx))
        .test_support()
        .w_full()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_x(px(4.0))
        .gap_y(px(2.0))
        .children(children)
        .into_any_element()
}

fn push_text_words(out: &mut Vec<AnyElement>, text: &str, palette: Palette) {
    for word in text.split_whitespace() {
        out.push(
            div()
                .text_color(rgb(palette.text_primary))
                .child(word.to_owned())
                .into_any_element(),
        );
    }
}

fn render_link_span(
    id_idx: usize,
    label: &str,
    kind: &LinkKind,
    trailing_punctuation: &str,
    palette: Palette,
    accent: BotAccent,
    ctx: &BlockRenderContext<'_>,
) -> AnyElement {
    let open_url = ctx.on_open_url.clone();
    let chip = match kind {
        LinkKind::GitHub {
            owner,
            repo,
            number,
            kind: gh_kind,
        } => {
            let prefix = match gh_kind {
                GitHubKind::Issue => "#",
                GitHubKind::PullRequest => "PR #",
            };
            let url = match gh_kind {
                GitHubKind::Issue => format!("https://github.com/{owner}/{repo}/issues/{number}"),
                GitHubKind::PullRequest => {
                    format!("https://github.com/{owner}/{repo}/pull/{number}")
                }
            };
            let text = format!("{repo} {prefix}{number}");
            div()
                .id("inline-github-chip")
                .test_support()
                .role(Role::Link)
                .aria_label(text.clone())
                .cursor_pointer()
                .rounded_full()
                .px(px(tokens::CHIP_PAD_X))
                .py(px(tokens::CHIP_PAD_Y))
                .bg(rgba(palette.bg_secondary))
                .border(px(tokens::BORDER_HAIRLINE))
                .border_color(rgba(palette.border_secondary))
                .hover(|s| s.bg(rgba(palette.bg_secondary_hover)))
                .text_size(px(tokens::FONT_SIZE_XS))
                .line_height(px(tokens::LINE_HEIGHT_XS))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(accent.link_text))
                .on_click(move |_, window, cx| open_url_or_default(&open_url, &url, window, cx))
                .child(text)
                .into_any_element()
        }
        LinkKind::Citation { number, url } => {
            let url = url.clone();
            let text = number.to_string();
            div()
                .id("inline-citation-chip")
                .test_support()
                .role(Role::Link)
                .aria_label(format!("Citation {number}"))
                .cursor_pointer()
                .rounded_full()
                .min_w(px(18.0))
                .px(px(5.0))
                .py(px(1.0))
                .bg(rgba(palette.bg_secondary))
                .border(px(tokens::BORDER_HAIRLINE))
                .border_color(rgba(palette.border_secondary))
                .hover(|s| s.bg(rgba(palette.bg_secondary_hover)))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(tokens::FONT_SIZE_XS))
                .line_height(px(tokens::LINE_HEIGHT_XS))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(accent.link_text))
                .on_click(move |_, window, cx| open_url_or_default(&open_url, &url, window, cx))
                .child(text)
                .into_any_element()
        }
        LinkKind::External { url } => {
            let url = url.clone();
            div()
                .id(("inline-external-link", id_idx))
                .test_support()
                .role(Role::Link)
                .aria_label(label.to_owned())
                .cursor_pointer()
                .text_color(rgb(accent.link_text))
                .on_click(move |_, window, cx| open_url_or_default(&open_url, &url, window, cx))
                .child(label.to_owned())
                .into_any_element()
        }
    };

    if trailing_punctuation.is_empty() {
        return chip;
    }
    div()
        .flex()
        .flex_row()
        .items_center()
        .child(chip)
        .child(
            div()
                .text_color(rgb(palette.text_primary))
                .child(trailing_punctuation.to_owned()),
        )
        .into_any_element()
}

fn render_code_span(
    id_idx: usize,
    text: &str,
    kind: &InlineCodeKind,
    palette: Palette,
    ctx: &BlockRenderContext<'_>,
) -> AnyElement {
    match kind {
        InlineCodeKind::FilePath(path) => {
            let path = path.clone();
            let open_file = ctx.on_open_file.clone();
            let display = file_basename(&path);
            div()
                .id("inline-file-chip")
                .test_support()
                .role(Role::Button)
                .aria_label(path.clone())
                .cursor_pointer()
                .rounded(px(tokens::RADIUS_SM))
                .px(px(tokens::CHIP_PAD_X))
                .py(px(tokens::CHIP_PAD_Y))
                .bg(rgba(palette.bg_secondary))
                .border(px(tokens::BORDER_HAIRLINE))
                .border_color(rgba(palette.border_secondary))
                .hover(|s| s.bg(rgba(palette.bg_secondary_hover)))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .font_family("Menlo")
                .text_size(px(tokens::FONT_SIZE_XS))
                .line_height(px(tokens::LINE_HEIGHT_XS))
                .text_color(rgb(palette.text_primary))
                .on_click(move |_, window, cx| open_file_or_default(&open_file, &path, window, cx))
                .child(icon(Icon::File, 12.0, 12.0, rgba(palette.icon_secondary)))
                .child(display)
                .into_any_element()
        }
        InlineCodeKind::Code => div()
            .id(("inline-code", id_idx))
            .rounded(px(4.0))
            .px(px(4.0))
            .py(px(1.0))
            .bg(rgba(palette.bg_secondary))
            .font_family("Menlo")
            .text_size(px(tokens::FONT_SIZE_SM))
            .line_height(px(tokens::LINE_HEIGHT_SM))
            .text_color(rgb(palette.text_primary))
            .child(text.to_owned())
            .into_any_element(),
    }
}

fn render_code_block(
    idx: usize,
    lang: Option<&str>,
    text: &str,
    palette: Palette,
    ctx: &BlockRenderContext<'_>,
) -> AnyElement {
    let key = (ctx.row_id, idx);
    let expanded = ctx.expanded_code.contains(&key) || ctx.find.contains(text);
    let copied = ctx.copied_code == Some(key);
    let line_count = text.lines().count();
    let collapsible = line_count > tokens::CODE_COLLAPSE_LINES;
    let language = lang.filter(|s| !s.is_empty()).unwrap_or("text");
    let copy_handler = ctx.on_copy_code.clone();
    let copy_text = text.to_owned();
    let toggle_handler = ctx.on_toggle_code.clone();

    let copy_btn = div()
        .id("block-code-copy")
        .test_support()
        .role(Role::Button)
        .aria_label(if copied { "Copied" } else { "Copy code" })
        .absolute()
        .top(px(tokens::CODE_COPY_INSET))
        .right(px(tokens::CODE_COPY_INSET))
        .size(px(tokens::CODE_COPY_SIZE))
        .rounded(px(tokens::RADIUS_SM))
        .cursor_pointer()
        .bg(rgb(palette.bg_code))
        .hover(|s| s.bg(rgba(palette.bg_hover)))
        .when(!copied, |d| {
            d.opacity(0.0).group_hover(CODE_GROUP, |s| s.opacity(1.0))
        })
        .flex()
        .items_center()
        .justify_center()
        .on_click(move |_, window, cx| copy_handler(key, copy_text.clone(), window, cx))
        .child(icon(
            if copied { Icon::Check } else { Icon::Copy },
            tokens::CODE_COPY_ICON_SIZE,
            tokens::CODE_COPY_ICON_SIZE,
            rgba(palette.icon_secondary),
        ));

    let longest_ticks = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest_ticks.max(2) + 1);
    let code_style = StyleRefinement::default()
        .p_0()
        .border_0()
        .rounded(px(0.0))
        .bg(transparent_black())
        .font_family("Menlo")
        .text_size(px(tokens::FONT_SIZE_SM))
        .line_height(px(tokens::LINE_HEIGHT_SM))
        .whitespace_nowrap();

    let body = div()
        .id(("block-code-body", idx))
        .test_support()
        .w_full()
        .overflow_x_scroll()
        .restrict_scroll_to_axis()
        .when(collapsible && !expanded, |d| {
            d.max_h(px(tokens::CODE_MAX_HEIGHT)).overflow_y_hidden()
        })
        .px(px(tokens::CODE_BLOCK_PAD_X))
        .py(px(tokens::CODE_BLOCK_PAD_Y))
        .flex()
        .child(
            div()
                .id(("block-code-text", idx))
                .test_support()
                .flex_shrink_0()
                .min_w_full()
                .child(ctx.find.markdown(
                    ("block-code-view", idx),
                    format!("{fence}\n{text}\n{fence}"),
                    text_view_style(ctx.appearance, ctx.bot_color).with_code_block(code_style),
                    None,
                )),
        );

    div()
        .id("block-code")
        .test_support()
        .role(Role::Group)
        .aria_label(language.to_owned())
        .group(CODE_GROUP)
        .relative()
        .w_full()
        .rounded(px(tokens::CODE_BLOCK_RADIUS))
        .bg(rgb(palette.bg_code))
        .border(px(tokens::BORDER_HAIRLINE))
        .border_color(rgba(palette.border_secondary))
        .overflow_hidden()
        .flex()
        .flex_col()
        .child(body)
        .when(collapsible, |d| {
            d.child(
                div()
                    .id("block-code-expand")
                    .test_support()
                    .role(Role::Button)
                    .aria_label(if expanded { "Collapse" } else { "Expand" })
                    .cursor_pointer()
                    .w_full()
                    .py(px(5.0))
                    .border_t(px(tokens::BORDER_HAIRLINE))
                    .border_color(rgba(palette.border_tertiary))
                    .hover(|s| s.bg(rgba(palette.bg_hover)))
                    .flex()
                    .justify_center()
                    .text_size(px(tokens::FONT_SIZE_XS))
                    .line_height(px(tokens::LINE_HEIGHT_XS))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgba(palette.text_secondary))
                    .on_click(move |_, window, cx| toggle_handler(key, window, cx))
                    .child(if expanded { "Show less" } else { "Show more" }),
            )
        })
        .child(copy_btn)
        .into_any_element()
}

fn render_table_block(
    idx: usize,
    source: &str,
    header: &[String],
    rows: &[Vec<String>],
    alignments: &[Alignment],
    palette: Palette,
    ctx: &BlockRenderContext<'_>,
) -> AnyElement {
    let style = text_view_style(ctx.appearance, ctx.bot_color);
    let avail = ctx.card_max_w - 2.0 * tokens::BORDER_HAIRLINE;
    let widths = table_column_widths(header, rows, avail, ctx);
    let inner_w: f32 = widths.iter().sum();
    let row_of = |id: ElementId, cells: &[String], is_header: bool| {
        div()
            .id(id)
            .test_support()
            .flex()
            .flex_row()
            .when(!is_header, |d| {
                d.border_t(px(tokens::TABLE_DIVIDER))
                    .border_color(rgba(palette.border_tertiary))
            })
            .children(cells.iter().enumerate().map(|(col, cell)| {
                let align = alignments.get(col).copied().unwrap_or(Alignment::None);
                div()
                    .id(("block-table-cell", col))
                    .test_support()
                    .w(px(widths
                        .get(col)
                        .copied()
                        .unwrap_or(tokens::TABLE_COL_MIN_WIDTH)))
                    .flex_shrink_0()
                    .overflow_hidden()
                    .px(px(tokens::TABLE_CELL_PAD_X))
                    .py(px(tokens::TABLE_CELL_PAD_Y))
                    .flex()
                    .flex_row()
                    .when(align == Alignment::Right, |d| d.justify_end())
                    .when(align == Alignment::Center, |d| d.justify_center())
                    .text_size(px(tokens::FONT_SIZE_SM))
                    .line_height(px(tokens::LINE_HEIGHT_SM))
                    .when(is_header, |d| d.font_weight(FontWeight::MEDIUM))
                    .child(div().min_w_0().child(ctx.find.markdown(
                        ("block-table-text", col),
                        cell.clone(),
                        style.clone(),
                        None,
                    )))
            }))
    };
    div()
        .id("block-table")
        .test_support()
        .role(Role::Group)
        .aria_label("Table")
        .flex()
        .flex_col()
        .w(px(inner_w.min(avail) + 2.0 * tokens::BORDER_HAIRLINE))
        .rounded(px(tokens::TABLE_CARD_RADIUS))
        .bg(rgb(palette.bg_elevated))
        .border(px(tokens::BORDER_HAIRLINE))
        .border_color(rgba(palette.border_secondary))
        .overflow_hidden()
        .child(
            div()
                .id(("block-table-scroll", idx))
                .test_support()
                .w_full()
                .when(inner_w.round() > avail.round(), |d| {
                    d.overflow_x_scroll().restrict_scroll_to_axis()
                })
                .child(
                    div()
                        .id(("block-table-inner", idx))
                        .test_support()
                        .w(px(inner_w))
                        .flex()
                        .flex_col()
                        .child(row_of("block-table-header".into(), header, true))
                        .children(rows.iter().enumerate().map(|(row_idx, cells)| {
                            row_of(("block-table-row", row_idx).into(), cells, false)
                        })),
                ),
        )
        .child(table_actions(idx, source, header, rows, palette, ctx))
        .into_any_element()
}

fn table_actions(
    idx: usize,
    source: &str,
    header: &[String],
    rows: &[Vec<String>],
    palette: Palette,
    ctx: &BlockRenderContext<'_>,
) -> Div {
    let key = (ctx.row_id, idx);
    let copied = ctx.copied_code == Some(key);
    let button = |id: &'static str, label: &'static str, text: String| {
        let copy = ctx.on_copy_code.clone();
        div()
            .id(id)
            .test_support()
            .role(Role::Button)
            .aria_label(format!("Copy table as {label}"))
            .cursor_pointer()
            .rounded(px(tokens::RADIUS_SM))
            .hover(|s| s.bg(rgba(palette.bg_hover)))
            .px(px(6.0))
            .text_size(px(tokens::FONT_SIZE_XS))
            .line_height(px(tokens::TABLE_COPY_SIZE))
            .text_color(rgba(palette.text_secondary))
            .on_click(move |_, window, cx| copy(key, text.clone(), window, cx))
            .child(label)
    };
    div()
        .flex()
        .flex_wrap()
        .justify_end()
        .items_center()
        .border_t(px(tokens::TABLE_DIVIDER))
        .border_color(rgba(palette.border_tertiary))
        .px(px(tokens::TABLE_COPY_INSET))
        .py(px(4.0))
        .child(
            div()
                .id("block-table-copy-icon")
                .test_support()
                .size(px(tokens::TABLE_COPY_SIZE))
                .flex()
                .items_center()
                .justify_center()
                .child(icon(
                    if copied { Icon::Check } else { Icon::Copy },
                    12.0,
                    12.0,
                    rgba(palette.icon_secondary),
                )),
        )
        .child(button("block-table-copy", "Markdown", source.to_owned()))
        .child(button(
            "block-table-copy-tsv",
            "TSV",
            table_tsv(header, rows),
        ))
}

fn table_tsv(header: &[String], rows: &[Vec<String>]) -> String {
    let mut text = String::new();
    for (i, cells) in std::iter::once(header)
        .chain(rows.iter().map(Vec::as_slice))
        .enumerate()
    {
        if i > 0 {
            text.push('\n');
        }
        for (j, cell) in cells.iter().enumerate() {
            if j > 0 {
                text.push('\t');
            }
            text.extend(cell.chars().map(|c| match c {
                '\t' | '\r' | '\n' => ' ',
                _ => c,
            }));
        }
    }
    text
}

fn table_column_widths(
    header: &[String],
    rows: &[Vec<String>],
    avail: f32,
    ctx: &BlockRenderContext<'_>,
) -> Vec<f32> {
    let regular = ctx.text_system.resolve_font(&ctx.font);
    let medium = ctx.text_system.resolve_font(&Font {
        weight: FontWeight::MEDIUM,
        ..ctx.font.clone()
    });
    let size = px(tokens::FONT_SIZE_SM);
    let natural = |font_id: FontId, text: &str| {
        let ink: f32 = text
            .chars()
            .map(|ch| tokens::unzoom(ctx.text_system.layout_width(font_id, size, ch)))
            .sum();
        (ink + 2.0 * tokens::TABLE_CELL_PAD_X)
            .max(tokens::TABLE_COL_MIN_WIDTH)
            .min(avail)
    };
    let wraps = |text: &str| text.trim().contains(char::is_whitespace);
    let mut columns: Vec<(f32, bool)> = header
        .iter()
        .map(|cell| (natural(medium, cell), wraps(cell)))
        .collect();
    for cells in rows {
        for (col, cell) in cells.iter().enumerate() {
            let column = (natural(regular, cell), wraps(cell));
            match columns.get_mut(col) {
                Some((width, wrappable)) => {
                    *width = width.max(column.0);
                    *wrappable |= column.1;
                }
                None => columns.push(column),
            }
        }
    }
    let total: f32 = columns.iter().map(|(width, _)| width).sum();
    let slack: f32 = columns
        .iter()
        .filter(|(_, wrappable)| *wrappable)
        .map(|(width, _)| width - tokens::TABLE_COL_MIN_WIDTH)
        .sum();
    let shrink = if slack > 0.0 {
        ((total - avail) / slack).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let grow = if total > 0.0 && total < avail {
        avail / total
    } else {
        1.0
    };
    columns
        .into_iter()
        .map(|(width, wrappable)| {
            let shrunk = if wrappable {
                width - (width - tokens::TABLE_COL_MIN_WIDTH) * shrink
            } else {
                width
            };
            shrunk * grow
        })
        .collect()
}

fn render_mermaid_block(
    idx: usize,
    source: &str,
    mermaid: &MermaidCache,
    palette: Palette,
    ctx: &BlockRenderContext<'_>,
) -> AnyElement {
    let hash = source_hash(source);
    let Some(MermaidEntry::Ready { image, .. }) = mermaid.get(hash, ctx.appearance) else {
        return render_code_block(idx, Some("mermaid"), source, palette, ctx);
    };
    let on_open = ctx.on_open_mermaid.clone();
    let diagram_source = source.to_owned();
    let img_size = image.size(0);
    let w = (i32::from(img_size.width) as f32 / 2.0).max(120.0);
    let h = (i32::from(img_size.height) as f32 / 2.0).max(60.0);
    let scale = (ctx.max_w / w).min(tokens::MERMAID_MAX_HEIGHT / h).min(1.0);
    let draw_w = (w * scale).round();
    let draw_h = (h * scale).round();

    div()
        .id("block-mermaid")
        .test_support()
        .role(Role::Button)
        .aria_label("Mermaid diagram")
        .cursor_pointer()
        .relative()
        .w_full()
        .rounded(px(tokens::BLOCK_RADIUS))
        .bg(rgb(palette.bg_elevated))
        .border(px(tokens::BORDER_HAIRLINE))
        .border_color(rgba(palette.border_secondary))
        .p(px(tokens::CODE_PAD_Y))
        .flex()
        .justify_center()
        .on_click(move |_, window, cx| on_open(hash, diagram_source.clone(), window, cx))
        .child(
            img(image.clone())
                .w(px(draw_w))
                .h(px(draw_h))
                .object_fit(ObjectFit::Contain),
        )
        .child(
            div()
                .absolute()
                .top(px(6.0))
                .right(px(6.0))
                .w(px(24.0))
                .h(px(24.0))
                .rounded_full()
                .bg(rgba(palette.bg_secondary))
                .flex()
                .items_center()
                .justify_center()
                .child(icon(Icon::Expand, 12.0, 12.0, rgba(palette.icon_secondary))),
        )
        .into_any_element()
}

pub(crate) fn render_mermaid_modal(
    hash: u64,
    appearance: Appearance,
    mermaid: &MermaidCache,
    renderer: &SvgRenderer,
    on_close: CloseModalHandler,
) -> AnyElement {
    let palette = tokens::palette(appearance);
    let close_backdrop = on_close.clone();
    let close_btn = on_close;
    let body = match mermaid.zoom_image(hash, appearance, renderer) {
        Some(image) => {
            let sz = image.size(0);
            let w = (i32::from(sz.width) as f32 / 2.0).min(tokens::MERMAID_MODAL_MAX_W);
            let h = (i32::from(sz.height) as f32 / 2.0).min(tokens::MERMAID_MODAL_MAX_H);
            img(image)
                .w(px(w))
                .h(px(h))
                .object_fit(ObjectFit::Contain)
                .into_any_element()
        }
        None => div()
            .text_color(rgba(palette.text_secondary))
            .child("Diagram unavailable")
            .into_any_element(),
    };

    div()
        .id("mermaid-modal")
        .test_support()
        .role(Role::Dialog)
        .aria_label("Diagram preview")
        .absolute()
        .inset_0()
        .bg(rgba(palette.bg_scrim))
        .flex()
        .items_center()
        .justify_center()
        .p(px(24.0))
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            close_backdrop(window, cx);
        })
        .child(
            div()
                .id("mermaid-modal-card")
                .test_support()
                .relative()
                .rounded(px(tokens::RADIUS_OVERLAY))
                .bg(rgb(palette.bg_elevated))
                .shadow(tokens::modal_shadows(palette))
                .p(px(20.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(body)
                .child(
                    div()
                        .id("mermaid-modal-close")
                        .test_support()
                        .role(Role::Button)
                        .aria_label("Close diagram")
                        .cursor_pointer()
                        .absolute()
                        .top(px(10.0))
                        .right(px(10.0))
                        .w(px(28.0))
                        .h(px(28.0))
                        .rounded_full()
                        .bg(rgba(palette.bg_secondary))
                        .hover(|s| s.bg(rgba(palette.bg_secondary_hover)))
                        .flex()
                        .items_center()
                        .justify_center()
                        .on_click(move |_, window, cx| close_btn(window, cx))
                        .child(icon(Icon::Close, 12.0, 12.0, rgba(palette.icon_primary))),
                ),
        )
        .into_any_element()
}

fn render_callout_block(
    idx: usize,
    kind: CalloutKind,
    body: &str,
    palette: Palette,
    ctx: &BlockRenderContext<'_>,
) -> AnyElement {
    let (title, glyph) = match kind {
        CalloutKind::Note => ("Note", Icon::Info),
        CalloutKind::Tip => ("Tip", Icon::Sparkle),
        CalloutKind::Important => ("Important", Icon::Star),
        CalloutKind::Warning => ("Warning", Icon::Info),
        CalloutKind::Caution => ("Caution", Icon::Info),
    };
    div()
        .id(("block-callout", idx))
        .test_support()
        .role(Role::Group)
        .aria_label(title)
        .w(px(ctx.card_max_w))
        .rounded(px(tokens::TABLE_CARD_RADIUS))
        .bg(rgb(palette.bg_elevated))
        .border(px(tokens::BORDER_HAIRLINE))
        .border_color(rgba(palette.border_secondary))
        .px(px(tokens::TABLE_CELL_PAD_X))
        .py(px(tokens::TABLE_CELL_PAD_Y))
        .flex()
        .flex_col()
        .gap(px(tokens::CALLOUT_TITLE_GAP))
        .child(
            div()
                .id(("block-callout-title", idx))
                .test_support()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(tokens::CALLOUT_ICON_GAP))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(palette.text_primary))
                .child(icon(
                    glyph,
                    tokens::CALLOUT_ICON_SIZE,
                    tokens::CALLOUT_ICON_SIZE,
                    rgba(palette.icon_secondary),
                ))
                .child(title),
        )
        .child(ctx.find.markdown(
            ("block-callout-body", idx),
            body.to_owned(),
            text_view_style(ctx.appearance, ctx.bot_color),
            None,
        ))
        .into_any_element()
}

fn render_image_block(image: &Image, palette: Palette, ctx: &BlockRenderContext<'_>) -> AnyElement {
    let max_w = ctx.max_w.min(tokens::IMAGE_MAX_WIDTH);
    let height = max_w / tokens::IMAGE_UNKNOWN_ASPECT;
    let url = image.url.clone();
    let label = if image.alt.is_empty() {
        file_basename(&image.url)
    } else {
        image.alt.clone()
    };
    let on_url = ctx.on_open_url.clone();
    let on_file = ctx.on_open_file.clone();

    div()
        .id("block-image")
        .test_support()
        .role(Role::Button)
        .aria_label(label.clone())
        .cursor_pointer()
        .w(px(max_w))
        .h(px(height))
        .rounded(px(tokens::BLOCK_RADIUS))
        .bg(rgb(palette.bg_elevated))
        .border(px(tokens::BORDER_HAIRLINE))
        .border_color(rgba(palette.border_secondary))
        .overflow_hidden()
        .on_click(move |_, window, cx| open_media_target(&url, &on_url, &on_file, window, cx))
        .child(image_content(&image.url, &label, max_w, height, palette))
        .into_any_element()
}

fn render_image_row_block(
    idx: usize,
    images: &[Image],
    palette: Palette,
    ctx: &BlockRenderContext<'_>,
) -> AnyElement {
    let visible = images.len().min(tokens::IMAGE_ROW_MAX_VISIBLE);
    let overflow = images.len().saturating_sub(tokens::IMAGE_ROW_MAX_VISIBLE);
    let tile_w = ((ctx.max_w - tokens::IMAGE_ROW_GAP * (visible.saturating_sub(1) as f32))
        / visible.max(1) as f32)
        .max(64.0);

    let tiles = images.iter().take(visible).enumerate().map(|(i, image)| {
        let url = image.url.clone();
        let label = if image.alt.is_empty() {
            file_basename(&image.url)
        } else {
            image.alt.clone()
        };
        let on_url = ctx.on_open_url.clone();
        let on_file = ctx.on_open_file.clone();
        let show_overflow = i + 1 == visible && overflow > 0;

        div()
            .id(("block-image-tile", idx * 10 + i))
            .test_support()
            .role(Role::Button)
            .aria_label(label.clone())
            .cursor_pointer()
            .relative()
            .w(px(tile_w))
            .h(px(tokens::IMAGE_ROW_HEIGHT))
            .rounded(px(tokens::BLOCK_RADIUS))
            .bg(rgb(palette.bg_elevated))
            .border(px(tokens::BORDER_HAIRLINE))
            .border_color(rgba(palette.border_secondary))
            .overflow_hidden()
            .on_click(move |_, window, cx| open_media_target(&url, &on_url, &on_file, window, cx))
            .child(image_content(
                &image.url,
                &label,
                tile_w,
                tokens::IMAGE_ROW_HEIGHT,
                palette,
            ))
            .when(show_overflow, |d| {
                d.child(
                    div()
                        .id("block-image-overflow")
                        .test_support()
                        .absolute()
                        .inset_0()
                        .bg(rgba(palette.bg_scrim))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(tokens::FONT_SIZE_LG))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(palette.text_on_primary))
                        .child(format!("+{overflow}")),
                )
            })
    });

    div()
        .id("block-image-row")
        .test_support()
        .role(Role::Group)
        .aria_label(format!("{} images", images.len()))
        .w_full()
        .flex()
        .flex_row()
        .gap(px(tokens::IMAGE_ROW_GAP))
        .children(tiles)
        .into_any_element()
}

pub(crate) fn gateway_image(target: &str) -> Img {
    let target = target.strip_prefix("file://").unwrap_or(target).to_owned();
    img(move |window: &mut Window, cx: &mut App| {
        let Some(load) = crate::BotWindow::media_loader(window, cx) else {
            return Some(Err(ImageCacheError::Asset("Media unavailable".into())));
        };
        load(&target, window, cx)
    })
}

fn image_content(url: &str, label: &str, width: f32, height: f32, palette: Palette) -> AnyElement {
    let Some(path) = gateway_path(url) else {
        return image_failed(label, palette);
    };
    let fallback_label = label.to_owned();
    gateway_image(path)
        .w(px(width))
        .h(px(height))
        .object_fit(ObjectFit::Contain)
        .with_loading(move || image_loading(palette))
        .with_fallback(move || image_failed(&fallback_label, palette))
        .into_any_element()
}

fn image_loading(palette: Palette) -> AnyElement {
    div()
        .id("block-image-loading")
        .test_support()
        .size_full()
        .bg(rgba(palette.bg_active))
        .with_animation(
            "block-image-pulse",
            Animation::new(tokens::DURATION_IMAGE_PULSE)
                .repeat()
                .with_easing(pulsating_between(0.4, 1.0)),
            |el, delta| el.opacity(delta),
        )
        .into_any_element()
}

fn image_failed(label: &str, palette: Palette) -> AnyElement {
    div()
        .id("block-image-failed")
        .test_support()
        .size_full()
        .px(px(tokens::CODE_PAD_X))
        .bg(rgba(palette.bg_secondary))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .text_size(px(tokens::FONT_SIZE_XS))
        .line_height(px(tokens::LINE_HEIGHT_XS))
        .text_color(rgba(palette.text_tertiary))
        .child(icon(
            Icon::Image,
            tokens::IMAGE_FAILED_ICON_SIZE,
            tokens::IMAGE_FAILED_ICON_SIZE,
            rgba(palette.icon_tertiary),
        ))
        .child(div().max_w_full().truncate().child(label.to_owned()))
        .into_any_element()
}

fn render_link_card(
    idx: usize,
    url: &str,
    palette: Palette,
    accent: BotAccent,
    ctx: &BlockRenderContext<'_>,
) -> AnyElement {
    let domain = extract_domain(url);
    let open_url = ctx.on_open_url.clone();
    let href = url.to_owned();

    div()
        .id("block-link-card")
        .test_support()
        .role(Role::Link)
        .aria_label(domain.clone())
        .cursor_pointer()
        .w_full()
        .max_w(px(ctx.max_w.min(tokens::LINK_CARD_MAX_WIDTH)))
        .rounded(px(tokens::BLOCK_RADIUS))
        .bg(rgb(palette.bg_elevated))
        .border(px(tokens::BORDER_HAIRLINE))
        .border_color(rgba(palette.border_secondary))
        .shadow(tokens::control_shadows(palette))
        .hover(|s| s.bg(rgb(palette.bg_elevated_hover)))
        .px(px(tokens::CODE_PAD_X))
        .py(px(tokens::CODE_PAD_Y))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .on_click(move |_, window, cx| open_url_or_default(&open_url, &href, window, cx))
        .child(
            div()
                .id(("block-link-card-body", idx))
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_size(px(tokens::FONT_SIZE_BASE))
                        .line_height(px(tokens::LINE_HEIGHT_BASE))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(palette.text_primary))
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(domain),
                )
                .child(
                    div()
                        .text_size(px(tokens::FONT_SIZE_XS))
                        .line_height(px(tokens::LINE_HEIGHT_XS))
                        .text_color(rgb(accent.link_text))
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(ctx.find.text(url)),
                ),
        )
        .child(icon(
            Icon::ExternalLink,
            14.0,
            14.0,
            rgba(palette.icon_secondary),
        ))
        .into_any_element()
}

fn render_media_block(
    idx: usize,
    path: &str,
    kind: MediaKind,
    palette: Palette,
    ctx: &BlockRenderContext<'_>,
) -> AnyElement {
    let name = file_basename(path);
    let kind_label = match kind {
        MediaKind::Image => "Image",
        MediaKind::Video => "Video",
        MediaKind::Audio => "Audio",
        MediaKind::File => "File",
    };
    let on_file = ctx.on_open_file.clone();
    let target = path.to_owned();

    div()
        .id("block-media")
        .test_support()
        .role(Role::Button)
        .aria_label(name.clone())
        .cursor_pointer()
        .rounded(px(tokens::RADIUS_ROW))
        .bg(rgb(palette.bg_elevated))
        .border(px(tokens::BORDER_HAIRLINE))
        .border_color(rgba(palette.border_secondary))
        .hover(|s| s.bg(rgb(palette.bg_elevated_hover)))
        .px(px(10.0))
        .py(px(7.0))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .on_click(move |_, window, cx| open_file_or_default(&on_file, &target, window, cx))
        .child(icon(Icon::File, 14.0, 14.0, rgba(palette.icon_secondary)))
        .child(
            div()
                .id(("block-media-name", idx))
                .flex_1()
                .min_w_0()
                .whitespace_nowrap()
                .overflow_hidden()
                .text_ellipsis()
                .text_size(px(tokens::FONT_SIZE_SM))
                .line_height(px(tokens::LINE_HEIGHT_SM))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(palette.text_primary))
                .child(ctx.find.text(&name)),
        )
        .child(
            div()
                .text_size(px(tokens::FONT_SIZE_XS))
                .line_height(px(tokens::LINE_HEIGHT_XS))
                .text_color(rgba(palette.text_tertiary))
                .child(kind_label),
        )
        .into_any_element()
}

fn render_task_item(
    idx: usize,
    checked: bool,
    text: &str,
    palette: Palette,
    accent: BotAccent,
    ctx: &BlockRenderContext<'_>,
) -> AnyElement {
    div()
        .id("block-task-item")
        .test_support()
        .role(Role::CheckBox)
        .aria_label(text.to_owned())
        .w_full()
        .flex()
        .flex_row()
        .items_start()
        .gap(px(8.0))
        .child(
            div()
                .id(("block-task-box", idx))
                .mt(px(3.0))
                .w(px(tokens::TASK_CHECKBOX_SIZE))
                .h(px(tokens::TASK_CHECKBOX_SIZE))
                .flex_shrink_0()
                .rounded(px(tokens::TASK_CHECKBOX_RADIUS))
                .border(px(tokens::BORDER_CONTROL))
                .when(checked, |d| {
                    d.bg(rgb(accent.cta_bg))
                        .border_color(rgb(accent.cta_bg))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(Icon::Check, 11.0, 11.0, rgb(palette.text_on_primary)))
                })
                .when(!checked, |d| d.border_color(rgba(palette.border_primary))),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(tokens::FONT_SIZE_LG))
                .line_height(px(tokens::LINE_HEIGHT_LG))
                .child(ctx.find.markdown(
                    ("block-task-text", idx),
                    text.to_owned(),
                    text_view_style(ctx.appearance, ctx.bot_color).with_foreground(if checked {
                        rgba(palette.text_secondary).into()
                    } else {
                        rgb(palette.text_primary).into()
                    }),
                    None,
                )),
        )
        .into_any_element()
}

pub(crate) fn render_user_attachments(
    attachments: &[Attachment],
    palette: Palette,
    on_open_file: Option<OpenFileHandler>,
) -> AnyElement {
    let items = attachments.iter().enumerate().map(|(idx, att)| {
        let on_file = on_open_file.clone();
        let path = att.path.clone();
        if att.mime.starts_with("image/") {
            let fallback_name = att.name.clone();
            div()
                .id(("user-attachment-image", idx))
                .test_support()
                .role(Role::Button)
                .aria_label(att.name.clone())
                .cursor_pointer()
                .w(px(tokens::ATTACHMENT_THUMB_W))
                .h(px(tokens::ATTACHMENT_THUMB_H))
                .rounded(px(tokens::BLOCK_RADIUS))
                .bg(rgb(palette.bg_elevated))
                .border(px(tokens::BORDER_HAIRLINE))
                .border_color(rgba(palette.border_secondary))
                .overflow_hidden()
                .on_click(move |_, window, cx| open_file_or_default(&on_file, &path, window, cx))
                .child(
                    gateway_image(&att.path)
                        .size_full()
                        .rounded(px(tokens::BLOCK_RADIUS))
                        .object_fit(ObjectFit::Cover)
                        .with_fallback(move || image_failed(&fallback_name, palette)),
                )
                .into_any_element()
        } else {
            div()
                .id(("user-attachment-file", idx))
                .test_support()
                .role(Role::Button)
                .aria_label(att.name.clone())
                .cursor_pointer()
                .rounded(px(tokens::RADIUS_ROW))
                .bg(rgb(palette.bg_elevated))
                .border(px(tokens::BORDER_HAIRLINE))
                .border_color(rgba(palette.border_secondary))
                .hover(|s| s.bg(rgb(palette.bg_elevated_hover)))
                .px(px(10.0))
                .py(px(6.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .text_size(px(tokens::FONT_SIZE_XS))
                .line_height(px(tokens::LINE_HEIGHT_XS))
                .text_color(rgb(palette.text_primary))
                .on_click(move |_, window, cx| open_file_or_default(&on_file, &path, window, cx))
                .child(icon(Icon::File, 12.0, 12.0, rgba(palette.icon_secondary)))
                .child(att.name.clone())
                .into_any_element()
        }
    });

    div()
        .id("user-attachments")
        .test_support()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_end()
        .justify_end()
        .gap(px(6.0))
        .children(items)
        .into_any_element()
}

pub(crate) fn text_view_style(appearance: Appearance, bot_color: Color) -> TextViewStyle {
    let palette = tokens::palette(appearance);
    let accent = tokens::bot_accent(bot_color, appearance);
    let mut table = StyleRefinement::default().bg(transparent_black());
    table.overflow.x = Some(Overflow::Scroll);
    TextViewStyle::default()
        .with_foreground(rgb(palette.text_primary).into())
        .with_muted_foreground(rgba(palette.text_secondary).into())
        .with_link(rgb(accent.link_text).into())
        .with_selection(rgba(palette.accent_selection).into())
        .with_code_background(rgba(palette.bg_secondary).into())
        .with_inline_code(HighlightStyle::default())
        .with_table(table)
        .with_dark(appearance == Appearance::Dark)
        .with_border(rgba(palette.border_secondary).into())
        .with_paragraph_gap(rems(tokens::MARKDOWN_PARAGRAPH_GAP_REMS))
        .with_heading(|level| {
            let smallest = tokens::MARKDOWN_HEADINGS.len();
            let (size, line_height) =
                tokens::MARKDOWN_HEADINGS[usize::from(level).clamp(1, smallest) - 1];
            StyleRefinement::default()
                .text_size(px(size))
                .line_height(px(line_height))
                .font_weight(FontWeight::SEMIBOLD)
        })
}

fn open_url_or_default(
    handler: &Option<OpenUrlHandler>,
    url: &str,
    window: &mut Window,
    cx: &mut App,
) {
    if let Some(handler) = handler {
        handler(url, window, cx);
    }
}

fn open_file_or_default(
    handler: &Option<OpenFileHandler>,
    path: &str,
    window: &mut Window,
    cx: &mut App,
) {
    if let Some(handler) = handler {
        handler(path, window, cx);
    }
}

fn open_media_target(
    target: &str,
    on_url: &Option<OpenUrlHandler>,
    on_file: &Option<OpenFileHandler>,
    window: &mut Window,
    cx: &mut App,
) {
    if let Some(path) = gateway_path(target) {
        open_file_or_default(on_file, path, window, cx);
    } else if target.starts_with("https://") || target.starts_with("http://") {
        open_url_or_default(on_url, target, window, cx);
    }
}

fn gateway_path(url: &str) -> Option<&str> {
    let path = url.strip_prefix("file://").unwrap_or(url);
    (!path.contains("://")).then_some(path)
}

fn extract_domain(url: &str) -> String {
    let without_scheme = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url);
    let host = without_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or(without_scheme);
    host.strip_prefix("www.").unwrap_or(host).to_owned()
}

fn file_basename(path: &str) -> String {
    let clean = path.split(['?', '#']).next().unwrap_or(path);
    clean
        .rsplit(['/', '\\'])
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(path)
        .to_owned()
}
