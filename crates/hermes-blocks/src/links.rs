use markdown::mdast::Node;
use markdown::{Constructs, ParseOptions, to_mdast};
use url::Url;

const FILE_PATH_PREFIXES: [&str; 5] = ["/tmp/", "/home/", "/workspace/", "/root/", "~/"];
const EXCLUDED_PATH_SEGMENTS: [&str; 4] =
    ["/sand-data/", "/agent-data/", "/.grokbot/", "/.cursor/sand"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitHubKind {
    Issue,
    PullRequest,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkKind {
    GitHub {
        owner: String,
        repo: String,
        number: u64,
        kind: GitHubKind,
    },
    Citation {
        number: u32,
        url: String,
    },
    External {
        url: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InlineCodeKind {
    FilePath(String),
    Code,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InlineSpan {
    Text(String),
    Link {
        label: String,
        kind: LinkKind,
        trailing_punctuation: String,
    },
    Code {
        text: String,
        kind: InlineCodeKind,
    },
}

pub fn classify_link(href: &str, label: &str) -> LinkKind {
    if let Some(github) = parse_github_link(href) {
        return github;
    }
    if let Some(number) = parse_citation_number(label)
        && !href.trim().is_empty()
    {
        return LinkKind::Citation {
            number,
            url: href.to_owned(),
        };
    }
    LinkKind::External {
        url: href.to_owned(),
    }
}

pub fn classify_inline_code(code: &str) -> InlineCodeKind {
    let trimmed = code.trim();
    if trimmed.is_empty()
        || trimmed.contains(['\n', '\r'])
        || EXCLUDED_PATH_SEGMENTS
            .iter()
            .any(|seg| trimmed.contains(seg))
    {
        return InlineCodeKind::Code;
    }
    if let Some(rest) = trimmed.strip_prefix("file:") {
        let path = rest.strip_prefix("//").unwrap_or(rest);
        if !path.is_empty() && !path.starts_with(char::is_whitespace) {
            return InlineCodeKind::FilePath(path.to_owned());
        }
        return InlineCodeKind::Code;
    }
    for prefix in FILE_PATH_PREFIXES {
        if let Some(rest) = trimmed.strip_prefix(prefix)
            && !rest.is_empty()
        {
            return InlineCodeKind::FilePath(trimmed.to_owned());
        }
    }
    InlineCodeKind::Code
}

pub fn bind_trailing_punctuation(following: &str) -> (&str, &str) {
    let split_at = following
        .char_indices()
        .find(|&(_, ch)| !is_trailing_punctuation(ch))
        .map_or(following.len(), |(idx, _)| idx);
    following.split_at(split_at)
}

pub fn inline_spans(text: &str) -> Vec<InlineSpan> {
    let options = ParseOptions {
        constructs: Constructs::gfm(),
        gfm_strikethrough_single_tilde: false,
        ..ParseOptions::default()
    };
    let Ok(root) = to_mdast(text, &options) else {
        return vec![InlineSpan::Text(text.to_owned())];
    };
    let mut out = Vec::new();
    collect_inline(&root, &mut out);
    out
}

fn parse_github_link(href: &str) -> Option<LinkKind> {
    let url = Url::parse(href).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    if !matches!(url.host_str(), Some("github.com" | "www.github.com")) {
        return None;
    }
    let segments: Vec<&str> = url.path_segments()?.filter(|s| !s.is_empty()).collect();
    let [owner, repo, kind_seg, num_seg, rest @ ..] = segments.as_slice() else {
        return None;
    };
    let kind = match (*kind_seg, rest) {
        ("issues", []) => GitHubKind::Issue,
        ("pull", [] | ["files" | "commits" | "checks"]) => GitHubKind::PullRequest,
        _ => return None,
    };
    let number = num_seg.parse::<u64>().ok().filter(|&n| n > 0)?;
    Some(LinkKind::GitHub {
        owner: (*owner).to_owned(),
        repo: (*repo).to_owned(),
        number,
        kind,
    })
}

fn parse_citation_number(label: &str) -> Option<u32> {
    let trimmed = label.trim();
    if trimmed.is_empty() || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    trimmed.parse::<u32>().ok().filter(|&n| n > 0)
}

fn is_trailing_punctuation(ch: char) -> bool {
    matches!(
        ch,
        '.' | ',' | ':' | ';' | '!' | '?' | '…' | ')' | ']' | '}' | '"' | '\'' | '”' | '’'
    )
}

fn collect_inline(node: &Node, out: &mut Vec<InlineSpan>) {
    match node {
        Node::Text(text) => push_text(out, &text.value),
        Node::Link(link) => {
            let mut label = String::new();
            plain_label(node, &mut label);
            let kind = classify_link(&link.url, &label);
            out.push(InlineSpan::Link {
                label,
                kind,
                trailing_punctuation: String::new(),
            });
        }
        Node::InlineCode(code) => {
            let kind = classify_inline_code(&code.value);
            out.push(InlineSpan::Code {
                text: code.value.clone(),
                kind,
            });
        }
        Node::Break(_) => push_text(out, "\n"),
        _ => {
            for child in node.children().into_iter().flatten() {
                collect_inline(child, out);
            }
        }
    }
}

fn push_text(out: &mut Vec<InlineSpan>, text: &str) {
    let remainder = if let Some(InlineSpan::Link {
        trailing_punctuation,
        ..
    }) = out.last_mut()
    {
        let (punct, rest) = bind_trailing_punctuation(text);
        trailing_punctuation.push_str(punct);
        rest
    } else {
        text
    };
    if remainder.is_empty() {
        return;
    }
    if let Some(InlineSpan::Text(existing)) = out.last_mut() {
        existing.push_str(remainder);
        return;
    }
    out.push(InlineSpan::Text(remainder.to_owned()));
}

fn plain_label(node: &Node, out: &mut String) {
    match node {
        Node::Text(text) => out.push_str(&text.value),
        Node::InlineCode(code) => out.push_str(&code.value),
        _ => {
            for child in node.children().into_iter().flatten() {
                plain_label(child, out);
            }
        }
    }
}
