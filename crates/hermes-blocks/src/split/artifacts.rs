use markdown::{ParseOptions, mdast::Node, to_mdast};

use super::{MediaKind, Segment, classify_media_kind, collect_lines, scan_segments};

pub struct Artifact {
    pub path: String,
    pub label: String,
    pub is_image: bool,
}

pub fn artifacts(text: &str) -> Vec<Artifact> {
    let mut files = Vec::new();
    if !text.contains("MEDIA:") && !text.contains("](") && !text.contains('`') {
        return files;
    }
    for segment in scan_segments(&collect_lines(text), false) {
        match segment {
            Segment::Media { path, .. } => push(&mut files, &path, None),
            Segment::Markdown { start, end } => {
                let source = &text[start..end];
                if let Ok(node) = to_mdast(source, &ParseOptions::gfm()) {
                    collect(&node, &mut files);
                }
            }
            _ => {}
        }
    }
    files
}

fn collect(node: &Node, files: &mut Vec<Artifact>) {
    match node {
        Node::Image(image) => push(files, &image.url, Some(&image.alt)),
        Node::Link(link) if file_link(&link.url) => push(files, &link.url, None),
        Node::InlineCode(code) => {
            if let Some(path) = code_path(&code.value) {
                push(files, path, None);
            }
        }
        Node::Text(text) => {
            for path in text.value.split("MEDIA:").skip(1).filter_map(inline_path) {
                push(files, path, None);
            }
        }
        _ => {}
    }
    for child in node.children().into_iter().flatten() {
        collect(child, files);
    }
}

fn code_path(code: &str) -> Option<&str> {
    if let Some(path) = code.strip_prefix("MEDIA:") {
        return Some(unquote(path.trim()));
    }
    let name = code.rsplit(['/', '\\']).next()?;
    (file_link(code) && name.contains('.')).then_some(code)
}

fn inline_path(part: &str) -> Option<&str> {
    let part = part.trim_start();
    match part.chars().next()? {
        q @ ('"' | '\'' | '`') => part[1..].split_once(q).map(|(path, _)| path),
        _ => part
            .split_whitespace()
            .next()
            .map(|s| s.trim_end_matches(['.', ',', ';', ')'])),
    }
}

fn file_link(url: &str) -> bool {
    url.starts_with('/')
        || url.starts_with("~/")
        || url.starts_with("file:///")
        || url.starts_with("./")
        || matches!(
            url.as_bytes(),
            [b'A'..=b'Z' | b'a'..=b'z', b':', b'/' | b'\\', ..]
        )
}

pub(super) fn unquote(raw: &str) -> &str {
    match raw.chars().next() {
        Some(q @ ('"' | '\'' | '`')) => raw[1..].strip_suffix(q).unwrap_or(raw),
        _ => raw,
    }
}

fn push(files: &mut Vec<Artifact>, raw: &str, alt: Option<&str>) {
    if raw.starts_with("file://") && !raw.starts_with("file:///") {
        return;
    }
    let path = raw.strip_prefix("file://").unwrap_or(raw);
    if path.is_empty() || matches!(path.as_bytes(), [b'/' | b'\\', b'/' | b'\\', ..]) {
        return;
    }
    files.push(Artifact {
        path: path.to_owned(),
        label: alt.unwrap_or_default().trim().to_owned(),
        is_image: alt.is_some() || classify_media_kind(path) == MediaKind::Image,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_include_deliveries_and_workspace_links_but_not_code_examples() {
        let text = concat!(
            "MEDIA:\"/tmp/my file.csv\"\n",
            "Download [notes](<~/My Notes.md>) or [chart](file:///workspace/plot.png)\n",
            "See MEDIA:/tmp/slides.pdf. [docs](https://example.com/docs.pdf)\n",
            "Saved to `/workspace/out.json`. `MEDIA:/tmp/video.mp4`\n",
            "```text\nMEDIA:/tmp/example.md\n```\n",
        );
        let files = artifacts(text);
        assert_eq!(
            files
                .iter()
                .map(|file| file.path.as_str())
                .collect::<Vec<_>>(),
            [
                "/tmp/my file.csv",
                "~/My Notes.md",
                "/workspace/plot.png",
                "/tmp/slides.pdf",
                "/workspace/out.json",
                "/tmp/video.mp4"
            ]
        );
        assert!(files[2].is_image);
    }
}
