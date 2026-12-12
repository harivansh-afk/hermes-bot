use markdown::mdast::{AlignKind, ListItem, Node, Paragraph, Table};
use markdown::{Constructs, ParseOptions, to_mdast};
use url::Url;

mod artifacts;
pub use artifacts::{Artifact, artifacts};

const IMAGE_EXTS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "bmp", "ico", "svg", "avif", "heic", "heif", "tif", "tiff",
];
const VIDEO_EXTS: &[&str] = &["mp4", "mov", "webm", "mkv", "avi", "m4v", "ogv"];
const AUDIO_EXTS: &[&str] = &[
    "mp3", "wav", "ogg", "oga", "m4a", "flac", "aac", "opus", "aiff", "aif", "wma",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alignment {
    None,
    Left,
    Right,
    Center,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    pub alt: String,
    pub url: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    Image,
    Video,
    Audio,
    File,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlockKind {
    Prose,
    Code {
        lang: Option<String>,
        text: String,
        closed: bool,
    },
    Table {
        header: Vec<String>,
        rows: Vec<Vec<String>>,
        alignments: Vec<Alignment>,
    },
    Mermaid {
        source: String,
        closed: bool,
    },
    DisplayMath {
        tex: String,
        closed: bool,
    },
    Image(Image),
    ImageRow(Vec<Image>),
    LinkCard {
        url: String,
    },
    Media {
        path: String,
        kind: MediaKind,
    },
    TaskItem {
        checked: bool,
        text: String,
    },
    Callout {
        kind: CalloutKind,
        body: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalloutKind {
    Note,
    Tip,
    Important,
    Warning,
    Caution,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub kind: BlockKind,
    pub source: String,
    pub closed: bool,
}

#[derive(Clone, Copy)]
struct Line<'a> {
    start: usize,
    end: usize,
    content: &'a str,
    has_newline: bool,
}

enum Segment {
    Fence {
        start: usize,
        end: usize,
        lang: Option<String>,
        body: String,
        closed: bool,
        header_done: bool,
    },
    DisplayMath {
        start: usize,
        end: usize,
        tex: String,
        closed: bool,
    },
    Media {
        start: usize,
        end: usize,
        path: String,
        kind: MediaKind,
        closed: bool,
    },
    Markdown {
        start: usize,
        end: usize,
    },
}

struct FenceOpen {
    indent: usize,
    marker: char,
    len: usize,
    lang: Option<String>,
}

struct RawItem {
    start: usize,
    kind: BlockKind,
    closed: bool,
}

pub fn currency_prose(mut source: String) -> String {
    if source.matches('$').nth(1).is_none() {
        return source;
    }
    if let Ok(root) = to_mdast(&source, &ParseOptions::gfm()) {
        escape_prices(&root, &mut source);
    }
    source
}

fn escape_prices(node: &Node, source: &mut String) {
    if let Node::Text(_) = node
        && let Some((start, end)) = node_span(node)
    {
        for i in (start..end).rev() {
            let bytes = source.as_bytes();
            if bytes[i] == b'$'
                && bytes.get(i + 1).is_some_and(u8::is_ascii_digit)
                && !source[..i].ends_with(['\\', '$'])
            {
                source.insert(i, '\\');
            }
        }
    }
    for child in node.children().into_iter().flatten().rev() {
        escape_prices(child, source);
    }
}

pub fn split(text: &str, streaming: bool) -> Vec<Block> {
    if text.is_empty() {
        return Vec::new();
    }
    let lines = collect_lines(text);
    let segments = scan_segments(&lines, streaming);
    let mut blocks: Vec<Block> = Vec::new();
    let mut pending_leading = String::new();

    for (idx, segment) in segments.iter().enumerate() {
        let has_next = idx + 1 < segments.len();
        match segment {
            Segment::Fence {
                start,
                end,
                lang,
                body,
                closed,
                header_done,
            } => {
                let block = build_fence_block(
                    &text[*start..*end],
                    lang.clone(),
                    body.clone(),
                    *closed,
                    *header_done,
                    streaming,
                    has_next,
                );
                push_block(&mut blocks, &mut pending_leading, block);
            }
            Segment::DisplayMath {
                start,
                end,
                tex,
                closed,
            } => {
                let block = Block {
                    kind: BlockKind::DisplayMath {
                        tex: tex.clone(),
                        closed: *closed,
                    },
                    source: text[*start..*end].to_owned(),
                    closed: *closed || has_next,
                };
                push_block(&mut blocks, &mut pending_leading, block);
            }
            Segment::Media {
                start,
                end,
                path,
                kind,
                closed,
            } => {
                let block = Block {
                    kind: BlockKind::Media {
                        path: path.clone(),
                        kind: *kind,
                    },
                    source: text[*start..*end].to_owned(),
                    closed: *closed || has_next,
                };
                push_block(&mut blocks, &mut pending_leading, block);
            }
            Segment::Markdown { start, end } => {
                let slice = &text[*start..*end];
                if slice.trim().is_empty() {
                    attach_whitespace(&mut blocks, &mut pending_leading, slice);
                } else {
                    let streaming_tail = streaming && !has_next;
                    for block in parse_markdown_segment(slice, streaming_tail) {
                        push_block(&mut blocks, &mut pending_leading, block);
                    }
                }
            }
        }
    }

    if !pending_leading.is_empty() {
        blocks.push(Block {
            kind: BlockKind::Prose,
            source: pending_leading,
            closed: !streaming,
        });
    }
    if streaming
        && let Some(last) = blocks.last_mut()
        && matches!(last.kind, BlockKind::Prose)
    {
        last.closed = false;
    }
    blocks
}

fn collect_lines(text: &str) -> Vec<Line<'_>> {
    let mut lines = Vec::new();
    let mut start = 0;
    for (idx, byte) in text.bytes().enumerate() {
        if byte == b'\n' {
            let end = idx + 1;
            let raw = &text[start..end];
            let content = raw.strip_suffix('\n').unwrap_or(raw);
            let content = content.strip_suffix('\r').unwrap_or(content);
            lines.push(Line {
                start,
                end,
                content,
                has_newline: true,
            });
            start = end;
        }
    }
    if start < text.len() {
        let raw = &text[start..];
        let content = raw.strip_suffix('\r').unwrap_or(raw);
        lines.push(Line {
            start,
            end: text.len(),
            content,
            has_newline: false,
        });
    }
    lines
}

fn scan_segments(lines: &[Line<'_>], streaming: bool) -> Vec<Segment> {
    let mut segments = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if let Some(open) = parse_fence_open(lines[i].content) {
            let (seg, next_i) = consume_fence(lines, i, open, streaming);
            segments.push(seg);
            i = next_i;
        } else if let Some((seg, next_i)) = try_consume_math(lines, i, streaming) {
            segments.push(seg);
            i = next_i;
        } else if let Some(seg) = try_parse_media(lines[i], streaming) {
            segments.push(seg);
            i += 1;
        } else {
            push_markdown_line(&mut segments, lines[i]);
            i += 1;
        }
    }
    segments
}

fn push_markdown_line(segments: &mut Vec<Segment>, line: Line<'_>) {
    if let Some(Segment::Markdown { end, .. }) = segments.last_mut() {
        *end = line.end;
        return;
    }
    segments.push(Segment::Markdown {
        start: line.start,
        end: line.end,
    });
}

fn parse_fence_open(line: &str) -> Option<FenceOpen> {
    let indent = leading_spaces(line);
    if indent > 3 {
        return None;
    }
    let rest = &line[indent..];
    let marker = rest.chars().next()?;
    if marker != '`' && marker != '~' {
        return None;
    }
    let len = rest.bytes().take_while(|&b| b == marker as u8).count();
    if len < 3 {
        return None;
    }
    let info = &rest[len..];
    if marker == '`' && info.contains('`') {
        return None;
    }
    let lang = info.split_whitespace().next().map(str::to_owned);
    Some(FenceOpen {
        indent,
        marker,
        len,
        lang,
    })
}

fn is_fence_close(line: &str, marker: char, min_len: usize) -> bool {
    let indent = leading_spaces(line);
    if indent > 3 {
        return false;
    }
    let rest = &line[indent..];
    let count = rest.bytes().take_while(|&b| b == marker as u8).count();
    count >= min_len && rest[count..].bytes().all(|b| b == b' ' || b == b'\t')
}

fn consume_fence(
    lines: &[Line<'_>],
    start_idx: usize,
    open: FenceOpen,
    streaming: bool,
) -> (Segment, usize) {
    let start = lines[start_idx].start;
    let header_done = lines[start_idx].has_newline;
    let mut body_lines = Vec::new();
    let mut idx = start_idx + 1;
    let mut closed = false;
    let mut end = lines[start_idx].end;

    while idx < lines.len() {
        end = lines[idx].end;
        if is_fence_close(lines[idx].content, open.marker, open.len) {
            closed = !streaming || lines[idx].has_newline;
            idx += 1;
            break;
        }
        body_lines.push(strip_indent(lines[idx].content, open.indent));
        idx += 1;
    }

    (
        Segment::Fence {
            start,
            end,
            lang: open.lang,
            body: body_lines.join("\n"),
            closed,
            header_done,
        },
        idx,
    )
}

fn try_consume_math(
    lines: &[Line<'_>],
    start_idx: usize,
    streaming: bool,
) -> Option<(Segment, usize)> {
    let line = lines[start_idx];
    let indent = leading_spaces(line.content);
    if indent > 3 {
        return None;
    }
    let rest = &line.content[indent..];
    if let Some(after) = rest.strip_prefix("$$") {
        return consume_delimited_math(lines, start_idx, after, "$$", streaming);
    }
    if let Some(after) = rest.strip_prefix("\\[") {
        return consume_delimited_math(lines, start_idx, after, "\\]", streaming);
    }
    None
}

fn consume_delimited_math(
    lines: &[Line<'_>],
    start_idx: usize,
    after_open: &str,
    close_delim: &str,
    streaming: bool,
) -> Option<(Segment, usize)> {
    let first = lines[start_idx];
    if let Some(pos) = after_open.find(close_delim) {
        if !after_open[pos + close_delim.len()..].trim().is_empty() {
            return None;
        }
        let closed = !streaming || first.has_newline;
        return Some((
            Segment::DisplayMath {
                start: first.start,
                end: first.end,
                tex: after_open[..pos].trim().to_owned(),
                closed,
            },
            start_idx + 1,
        ));
    }

    let mut body = Vec::new();
    if !after_open.trim().is_empty() {
        body.push(after_open.trim());
    }
    let mut idx = start_idx + 1;
    let mut end = first.end;
    let mut closed = false;

    while idx < lines.len() {
        end = lines[idx].end;
        let trimmed = lines[idx].content.trim();
        if let Some(before_close) = trimmed.strip_suffix(close_delim) {
            if !before_close.trim().is_empty() {
                body.push(before_close.trim());
            }
            closed = !streaming || lines[idx].has_newline;
            idx += 1;
            break;
        }
        body.push(lines[idx].content);
        idx += 1;
    }

    Some((
        Segment::DisplayMath {
            start: first.start,
            end,
            tex: body.join("\n"),
            closed,
        },
        idx,
    ))
}

fn try_parse_media(line: Line<'_>, streaming: bool) -> Option<Segment> {
    let trimmed = line.content.trim_start();
    let path = artifacts::unquote(trimmed.strip_prefix("MEDIA:")?.trim());
    if path.is_empty() {
        return None;
    }
    Some(Segment::Media {
        start: line.start,
        end: line.end,
        path: path.to_owned(),
        kind: classify_media_kind(path),
        closed: !streaming || line.has_newline,
    })
}

fn classify_media_kind(path: &str) -> MediaKind {
    let clean = path.split(['?', '#']).next().unwrap_or(path);
    let file_name = clean.rsplit(['/', '\\']).next().unwrap_or(clean);
    let Some((_, ext)) = file_name.rsplit_once('.') else {
        return MediaKind::File;
    };
    let lower = ext.to_ascii_lowercase();
    if IMAGE_EXTS.contains(&lower.as_str()) {
        MediaKind::Image
    } else if VIDEO_EXTS.contains(&lower.as_str()) {
        MediaKind::Video
    } else if AUDIO_EXTS.contains(&lower.as_str()) {
        MediaKind::Audio
    } else {
        MediaKind::File
    }
}

fn build_fence_block(
    source: &str,
    lang: Option<String>,
    body: String,
    closed: bool,
    header_done: bool,
    streaming: bool,
    has_next: bool,
) -> Block {
    let kind = match lang.as_deref() {
        Some(l) if l.eq_ignore_ascii_case("mermaid") && !streaming && closed => {
            BlockKind::Mermaid {
                source: body,
                closed: true,
            }
        }
        Some(l) if l.eq_ignore_ascii_case("math") && header_done => {
            BlockKind::DisplayMath { tex: body, closed }
        }
        _ => BlockKind::Code {
            lang,
            text: body,
            closed,
        },
    };
    Block {
        kind,
        source: source.to_owned(),
        closed: closed || has_next,
    }
}

fn parse_markdown_segment(seg: &str, streaming_tail: bool) -> Vec<Block> {
    let options = ParseOptions {
        constructs: Constructs {
            code_indented: false,
            math_text: true,
            ..Constructs::gfm()
        },
        gfm_strikethrough_single_tilde: false,
        math_text_single_dollar: false,
        ..ParseOptions::default()
    };
    let Ok(Node::Root(root)) = to_mdast(seg, &options) else {
        return vec![Block {
            kind: BlockKind::Prose,
            source: seg.to_owned(),
            closed: !streaming_tail,
        }];
    };

    let items = collect_raw_items(seg, &root.children, streaming_tail);
    materialize_items(seg, items, streaming_tail)
}

fn collect_raw_items(seg: &str, children: &[Node], streaming_tail: bool) -> Vec<RawItem> {
    let mut items = Vec::new();
    let len = children.len();
    let mut idx = 0;

    while idx < len {
        let is_last = idx + 1 == len;
        match &children[idx] {
            Node::Table(table) => {
                let (item, absorbed_next) =
                    build_table_item(seg, table, children.get(idx + 1), is_last, streaming_tail);
                items.push(item);
                idx += if absorbed_next { 2 } else { 1 };
            }
            Node::List(list) if list_has_task_item(&list.children) => {
                collect_list_items(seg, &list.children, is_last, streaming_tail, &mut items);
                idx += 1;
            }
            Node::Paragraph(para) => {
                items.push(build_paragraph_item(seg, para, is_last, streaming_tail));
                idx += 1;
            }
            Node::Blockquote(_)
                if let Some((start, end)) = node_span(&children[idx])
                    && let Some((kind, body)) = parse_callout(&seg[start..end]) =>
            {
                let closed = !streaming_tail || !is_last || has_blank_line(&seg[end..]);
                items.push(RawItem {
                    start,
                    kind: BlockKind::Callout { kind, body },
                    closed,
                });
                idx += 1;
            }
            other => {
                if let Some((start, end)) = node_span(other) {
                    let closed = !streaming_tail || !is_last || has_blank_line(&seg[end..]);
                    items.push(RawItem {
                        start,
                        kind: BlockKind::Prose,
                        closed,
                    });
                }
                idx += 1;
            }
        }
    }
    items
}

fn build_table_item(
    seg: &str,
    table: &Table,
    next_node: Option<&Node>,
    is_last: bool,
    streaming_tail: bool,
) -> (RawItem, bool) {
    let (start, mut end) = table
        .position
        .as_ref()
        .map_or((0, seg.len()), |p| (p.start.offset, p.end.offset));
    let raw = &seg[start..end];
    let ends_with_newline =
        raw.ends_with('\n') || seg[end..].starts_with('\n') || seg[end..].starts_with("\r\n");

    if streaming_tail && is_last {
        let line_count = raw.lines().count();
        if line_count <= 2 && !ends_with_newline {
            return (
                RawItem {
                    start,
                    kind: BlockKind::Prose,
                    closed: false,
                },
                false,
            );
        }
    }

    let drop_last_row = streaming_tail && is_last && raw.lines().count() >= 3 && !ends_with_newline;
    let mut absorbed_next = false;
    if streaming_tail
        && let Some(next) = next_node
        && is_pending_table_line(seg, end, next)
    {
        if let Some((_, next_end)) = node_span(next) {
            end = next_end;
        }
        absorbed_next = true;
    }

    let (header, rows) = extract_table_rows(table, drop_last_row);
    let alignments = table.align.iter().map(map_alignment).collect();
    let closed = !streaming_tail || (!is_last && !absorbed_next) || has_blank_line(&seg[end..]);

    (
        RawItem {
            start,
            kind: BlockKind::Table {
                header,
                rows,
                alignments,
            },
            closed,
        },
        absorbed_next,
    )
}

fn is_pending_table_line(seg: &str, table_end: usize, next: &Node) -> bool {
    let Node::Paragraph(para) = next else {
        return false;
    };
    let Some(pos) = &para.position else {
        return false;
    };
    if pos.end.offset != seg.len() || has_blank_line(&seg[table_end..pos.start.offset]) {
        return false;
    }
    let text = &seg[pos.start.offset..pos.end.offset];
    if text.contains('\n') {
        return false;
    }
    let trimmed = text.trim_start();
    !trimmed.starts_with('#')
        && !trimmed.starts_with('>')
        && !trimmed.starts_with("- ")
        && !trimmed.starts_with("* ")
        && !trimmed.starts_with("+ ")
        && !trimmed.starts_with("```")
        && !trimmed.starts_with("~~~")
}

fn extract_table_rows(table: &Table, drop_last_row: bool) -> (Vec<String>, Vec<Vec<String>>) {
    let mut header = Vec::new();
    let mut rows = Vec::new();
    let total = table.children.len();
    for (idx, row_node) in table.children.iter().enumerate() {
        if drop_last_row && idx + 1 == total && idx > 0 {
            continue;
        }
        let Node::TableRow(row) = row_node else {
            continue;
        };
        let cells: Vec<String> = row.children.iter().map(extract_cell_text).collect();
        if idx == 0 {
            header = cells;
        } else {
            rows.push(cells);
        }
    }
    (header, rows)
}

fn extract_cell_text(cell: &Node) -> String {
    let mut out = String::new();
    collect_inline_text(cell, &mut out);
    out.trim().to_owned()
}

fn list_has_task_item(items: &[Node]) -> bool {
    items
        .iter()
        .any(|node| matches!(node, Node::ListItem(item) if item.checked.is_some()))
}

fn collect_list_items(
    seg: &str,
    items: &[Node],
    list_is_last: bool,
    streaming_tail: bool,
    out: &mut Vec<RawItem>,
) {
    let len = items.len();
    for (idx, node) in items.iter().enumerate() {
        let Node::ListItem(item) = node else {
            continue;
        };
        let Some((start, end)) = node_span(node) else {
            continue;
        };
        let item_is_last = list_is_last && idx + 1 == len;
        let closed = !streaming_tail || !item_is_last || has_blank_line(&seg[end..]);
        let kind = match item.checked {
            Some(checked) => BlockKind::TaskItem {
                checked,
                text: extract_task_text(seg, item),
            },
            None => BlockKind::Prose,
        };
        out.push(RawItem {
            start,
            kind,
            closed,
        });
    }
}

fn extract_task_text(seg: &str, item: &ListItem) -> String {
    let first = item.children.first().and_then(node_span);
    let last = item.children.last().and_then(node_span);
    if let (Some((start, _)), Some((_, end))) = (first, last)
        && start <= end
        && end <= seg.len()
    {
        return seg[start..end].trim().to_owned();
    }
    let mut out = String::new();
    for child in &item.children {
        collect_inline_text(child, &mut out);
    }
    out.trim().to_owned()
}

fn build_paragraph_item(
    seg: &str,
    para: &Paragraph,
    is_last: bool,
    streaming_tail: bool,
) -> RawItem {
    let (start, end) = para
        .position
        .as_ref()
        .map_or((0, seg.len()), |p| (p.start.offset, p.end.offset));
    let closed = !streaming_tail || !is_last || has_blank_line(&seg[end..]);
    if !closed {
        return RawItem {
            start,
            kind: BlockKind::Prose,
            closed: false,
        };
    }

    if let Some(images) = extract_pure_images(para) {
        let kind = if images.len() == 1 {
            BlockKind::Image(images.into_iter().next().unwrap_or(Image {
                alt: String::new(),
                url: String::new(),
            }))
        } else {
            BlockKind::ImageRow(images)
        };
        return RawItem {
            start,
            kind,
            closed: true,
        };
    }

    if let Some(url) = extract_bare_url(&seg[start..end]) {
        return RawItem {
            start,
            kind: BlockKind::LinkCard { url },
            closed: true,
        };
    }

    RawItem {
        start,
        kind: BlockKind::Prose,
        closed: true,
    }
}

fn extract_pure_images(para: &Paragraph) -> Option<Vec<Image>> {
    let mut images = Vec::new();
    for child in &para.children {
        match child {
            Node::Image(img) => images.push(Image {
                alt: img.alt.clone(),
                url: img.url.clone(),
            }),
            Node::Text(t) if t.value.trim().is_empty() => {}
            Node::Break(_) => {}
            _ => return None,
        }
    }
    (!images.is_empty()).then_some(images)
}

fn extract_bare_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains(char::is_whitespace) {
        return None;
    }
    let parsed = Url::parse(trimmed).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return None;
    }
    Some(trimmed.to_owned())
}

fn materialize_items(seg: &str, items: Vec<RawItem>, streaming_tail: bool) -> Vec<Block> {
    if items.is_empty() {
        return vec![Block {
            kind: BlockKind::Prose,
            source: seg.to_owned(),
            closed: !streaming_tail,
        }];
    }

    let starts: Vec<usize> = items.iter().map(|item| item.start).collect();
    let mut blocks: Vec<Block> = Vec::new();
    let mut cursor = 0;

    for (idx, item) in items.into_iter().enumerate() {
        let slice_start = cursor;
        let next_start = starts.get(idx + 1).copied().unwrap_or(seg.len());
        let slice_end = next_start.max(slice_start).min(seg.len());
        cursor = slice_end;

        let block = Block {
            kind: item.kind,
            source: seg[slice_start..slice_end].to_owned(),
            closed: item.closed,
        };
        if matches!(block.kind, BlockKind::Prose)
            && let Some(prev) = blocks.last_mut()
            && matches!(prev.kind, BlockKind::Prose)
        {
            prev.source.push_str(&block.source);
            prev.closed &= block.closed;
        } else {
            blocks.push(block);
        }
    }

    blocks
}

fn push_block(blocks: &mut Vec<Block>, pending_leading: &mut String, mut block: Block) {
    if !pending_leading.is_empty() {
        let mut combined = std::mem::take(pending_leading);
        combined.push_str(&block.source);
        block.source = combined;
    }
    if matches!(block.kind, BlockKind::Prose)
        && let Some(prev) = blocks.last_mut()
        && matches!(prev.kind, BlockKind::Prose)
    {
        prev.source.push_str(&block.source);
        prev.closed &= block.closed;
        return;
    }
    blocks.push(block);
}

fn attach_whitespace(blocks: &mut [Block], pending_leading: &mut String, ws: &str) {
    if let Some(last) = blocks.last_mut() {
        last.source.push_str(ws);
    } else {
        pending_leading.push_str(ws);
    }
}

fn has_blank_line(slice: &str) -> bool {
    let mut newlines = 0;
    for byte in slice.bytes() {
        match byte {
            b'\n' => {
                newlines += 1;
                if newlines >= 2 {
                    return true;
                }
            }
            b' ' | b'\t' | b'\r' => {}
            _ => return false,
        }
    }
    false
}

fn map_alignment(kind: &AlignKind) -> Alignment {
    match kind {
        AlignKind::None => Alignment::None,
        AlignKind::Left => Alignment::Left,
        AlignKind::Right => Alignment::Right,
        AlignKind::Center => Alignment::Center,
    }
}

fn parse_callout(quote: &str) -> Option<(CalloutKind, String)> {
    let mut lines = quote.lines().map(|line| {
        let rest = line.trim_start().strip_prefix('>').unwrap_or(line);
        rest.strip_prefix(' ').unwrap_or(rest)
    });
    let first = lines.next()?.trim_start();
    let close = first.find(']')?;
    let marker = first.strip_prefix("[!")?.get(..close - 2)?;
    let kind = match marker.to_ascii_uppercase().as_str() {
        "NOTE" => CalloutKind::Note,
        "TIP" => CalloutKind::Tip,
        "IMPORTANT" => CalloutKind::Important,
        "WARNING" => CalloutKind::Warning,
        "CAUTION" => CalloutKind::Caution,
        _ => return None,
    };
    let lead = first[close + 1..].trim();
    let body = std::iter::once(lead)
        .filter(|text| !text.is_empty())
        .chain(lines)
        .collect::<Vec<_>>()
        .join("\n");
    Some((kind, body.trim().to_owned()))
}

fn node_span(node: &Node) -> Option<(usize, usize)> {
    let pos = node.position()?;
    Some((pos.start.offset, pos.end.offset))
}

fn collect_inline_text(node: &Node, out: &mut String) {
    match node {
        Node::Text(text) => out.push_str(&text.value),
        Node::InlineCode(code) => out.push_str(&code.value),
        Node::InlineMath(math) => out.push_str(&math.value),
        Node::Code(code) => out.push_str(&code.value),
        Node::Image(image) => out.push_str(&image.alt),
        Node::Break(_) => out.push(' '),
        _ => {
            for child in node.children().into_iter().flatten() {
                collect_inline_text(child, out);
            }
        }
    }
}

fn leading_spaces(line: &str) -> usize {
    line.bytes().take_while(|&b| b == b' ').count()
}

fn strip_indent(line: &str, max_spaces: usize) -> &str {
    let strip = leading_spaces(line).min(max_spaces);
    &line[strip..]
}
