use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::{
    base::{
        RangeHighlight, TextView, TextViewState, TextViewStyle,
        text::editor_host::{BlockNode, parse_markdown},
    },
    *,
};
use hermes_blocks::{BlockKind, currency_prose, split};
use hermes_core::{RowId, close_open_markdown};

use super::{OpenUrlHandler, open_url_or_default, source_hash};

pub(crate) struct Selection {
    pub(crate) row: RowId,
    ordinal: usize,
    pub(crate) query: SharedString,
    pending: Rc<Cell<bool>>,
}

impl Selection {
    pub(crate) fn new(row: RowId, ordinal: usize, query: &str) -> Self {
        Self {
            row,
            ordinal,
            query: query.trim().to_lowercase().into(),
            pending: Rc::new(Cell::new(true)),
        }
    }
}

#[derive(Default)]
pub(crate) struct Marks {
    query: SharedString,
    active: Cell<Option<usize>>,
    pending: Option<Rc<Cell<bool>>>,
}

impl Marks {
    pub(crate) fn new(selection: Option<&Selection>, row: RowId) -> Self {
        let Some(selection) = selection else {
            return Self::default();
        };
        Self {
            query: selection.query.clone(),
            active: Cell::new((selection.row == row).then_some(selection.ordinal)),
            pending: Some(selection.pending.clone()),
        }
    }

    fn take(&self, count: usize) -> Option<usize> {
        let ordinal = self.active.get()?;
        self.active.set(ordinal.checked_sub(count));
        (ordinal < count).then_some(ordinal)
    }

    pub(crate) fn text(&self, text: &str) -> AnyElement {
        let styled = StyledText::new(text.to_owned());
        if self.query.is_empty() {
            return styled.into_any_element();
        }
        let ranges = ranges(text, &self.query);
        let active = self.take(ranges.len());
        let start = active.map(|i| ranges[i].start);
        let styled = styled.with_highlights(ranges.into_iter().enumerate().map(|(i, range)| {
            let style = HighlightStyle {
                background_color: Some(background(active == Some(i))),
                ..Default::default()
            };
            (range, style)
        }));
        let (Some(start), Some(pending)) = (start, self.pending.clone()) else {
            return styled.into_any_element();
        };
        let layout = styled.layout().clone();
        div()
            .child(styled)
            .on_children_prepainted(move |_, window, _| {
                if pending.get()
                    && let Some(point) = layout.position_for_index(start)
                {
                    pending.set(false);
                    window.request_autoscroll(Bounds::new(
                        point,
                        size(layout.line_height(), layout.line_height()),
                    ));
                }
            })
            .into_any_element()
    }

    pub(super) fn matches(&self, source: &str) -> bool {
        !self.query.is_empty() && self.contains(&markdown_text(source))
    }

    pub(super) fn contains(&self, text: &str) -> bool {
        !self.query.is_empty() && text.to_lowercase().contains(&*self.query)
    }

    pub(super) fn markdown(
        &self,
        id: (&'static str, usize),
        source: String,
        style: TextViewStyle,
        link: Option<OpenUrlHandler>,
    ) -> AnyElement {
        let source = currency_prose(source);
        let count = if self.query.is_empty() {
            0
        } else {
            rendered_text(&source)
                .to_lowercase()
                .matches(&*self.query)
                .count()
        };
        if count == 0 {
            return view(TextView::markdown(id, source), style, link).into_any_element();
        }
        MarkedMarkdown {
            source,
            style,
            link,
            query: self.query.clone(),
            active: self.take(count),
        }
        .into_any_element()
    }
}

fn view(text: TextView, style: TextViewStyle, link: Option<OpenUrlHandler>) -> TextView {
    let text = text.style(style);
    if link.is_none() {
        return text;
    }
    text.on_link_click(move |url, _, window, cx| {
        open_url_or_default(&link, url.as_ref(), window, cx);
    })
}

#[derive(IntoElement)]
struct MarkedMarkdown {
    source: String,
    style: TextViewStyle,
    link: Option<OpenUrlHandler>,
    query: SharedString,
    active: Option<usize>,
}

impl RenderOnce for MarkedMarkdown {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let key = SharedString::from(format!(
            "find-{}-{}-{:?}",
            source_hash(&self.source),
            source_hash(&self.query),
            self.active
        ));
        let state = window.use_keyed_state(key, cx, |_, cx| {
            let mut state = TextViewState::markdown(&self.source, cx);
            if state.rendered_text().is_empty() {
                let mut pending = Some(self.query);
                cx.observe_self(move |state, cx| {
                    if !state.rendered_text().is_empty()
                        && let Some(query) = pending.take()
                    {
                        paint(state, &query, self.active, cx);
                    }
                })
                .detach();
            } else {
                paint(&mut state, &self.query, self.active, cx);
            }
            state
        });
        view(TextView::new(&state), self.style, self.link)
    }
}

fn paint(
    state: &mut TextViewState,
    query: &str,
    active: Option<usize>,
    cx: &mut Context<TextViewState>,
) {
    let ranges = ranges(state.rendered_text().as_str(), query);
    let highlights = ranges
        .iter()
        .enumerate()
        .map(|(i, range)| RangeHighlight::new(range.clone(), background(active == Some(i))));
    let _ = state.set_range_highlights(highlights, cx);
    if let Some(range) = active.and_then(|index| ranges.get(index)) {
        let _ = state.reveal_range(range.clone(), cx);
    }
}

fn background(active: bool) -> Hsla {
    rgba(if active { 0xff9900aa } else { 0xffdb004d }).into()
}

fn ranges(text: &str, query: &str) -> Vec<Range<usize>> {
    let folded = text.to_lowercase();
    let mut matches = folded.match_indices(query);
    let mut hit = matches.next();
    let mut ranges = Vec::new();
    let mut offset = 0;
    let mut start = 0;
    for (index, ch) in text.char_indices() {
        let Some((at, matched)) = hit else { break };
        if offset <= at {
            start = index;
        }
        offset += ch.to_lowercase().map(char::len_utf8).sum::<usize>();
        if offset >= at + matched.len() {
            ranges.push(start..index + ch.len_utf8());
            hit = matches.next();
        }
    }
    ranges
}

pub(crate) fn message_text(text: &str, streaming: bool) -> String {
    let shown = if streaming {
        close_open_markdown(text)
    } else {
        text.into()
    };
    let mut parts = Vec::new();
    for block in split(&shown, streaming) {
        match block.kind {
            BlockKind::Prose => parts.push(markdown_text(block.source.trim())),
            BlockKind::Code { text, .. } => parts.push(text),
            BlockKind::Callout { body, .. } | BlockKind::TaskItem { text: body, .. } => {
                parts.push(markdown_text(&body))
            }
            BlockKind::Table { header, rows, .. } => {
                parts.extend(
                    header
                        .into_iter()
                        .chain(rows.into_iter().flatten())
                        .map(|cell| markdown_text(&cell)),
                );
            }
            BlockKind::LinkCard { url } => parts.push(url),
            BlockKind::Media { path, .. } => parts.push(super::file_basename(&path)),
            BlockKind::Image(_)
            | BlockKind::ImageRow(_)
            | BlockKind::Mermaid { .. }
            | BlockKind::DisplayMath { .. } => {}
        }
    }
    parts.join("\n")
}

fn markdown_text(source: &str) -> String {
    rendered_text(&currency_prose(source.into()))
}

fn rendered_text(source: &str) -> String {
    let Ok(nodes) = parse_markdown(source, Default::default()) else {
        return source.to_owned();
    };
    let mut text = String::new();
    append_nodes(&nodes, &mut text);
    text
}

fn append_nodes(nodes: &[BlockNode], text: &mut String) {
    for node in nodes {
        match node {
            BlockNode::Paragraph(p) | BlockNode::Heading { children: p, .. } => {
                if !text.is_empty() {
                    text.push('\n');
                }
                for child in p.children() {
                    text.push_str(child.text());
                }
            }
            BlockNode::Root { children, .. }
            | BlockNode::Blockquote { children, .. }
            | BlockNode::Surface { children, .. }
            | BlockNode::List { children, .. }
            | BlockNode::ListItem { children, .. } => append_nodes(children, text),
            BlockNode::CodeBlock(code) => text.push_str(&code.code()),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{BlockNode, currency_prose, markdown_text, parse_markdown, ranges};

    #[test]
    fn prices_do_not_consume_the_end_of_bold_text() {
        let source = "**Total: $147.42** (free shipping, $7.42 tax).";
        assert_eq!(
            markdown_text(source),
            "Total: $147.42 (free shipping, $7.42 tax)."
        );
        let nodes = parse_markdown(&currency_prose(source.into()), Default::default()).unwrap();
        let BlockNode::Paragraph(p) = &nodes[0] else {
            panic!("expected paragraph")
        };
        let bold: String = p
            .children()
            .iter()
            .flat_map(|child| {
                child
                    .mark_runs()
                    .iter()
                    .filter(|(_, mark)| mark.bold)
                    .map(|(range, _)| &child.text()[range.clone()])
            })
            .collect();
        assert_eq!(bold, "Total: $147.42");
        assert_eq!(markdown_text("`$1` and $2.00"), "$1 and $2.00");
    }

    #[test]
    fn maps_expanding_lowercase_and_emoji_back_to_original_bytes() {
        let text = "İ 👋 CaFÉ / café";
        let hits = ranges(text, "café");
        assert_eq!(&text[hits[0].clone()], "CaFÉ");
        assert_eq!(&text[hits[1].clone()], "café");
        assert_eq!(&text[ranges(text, "i")[0].clone()], "İ");
    }
}
