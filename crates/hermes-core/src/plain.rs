use markdown::mdast::Node;
use markdown::{ParseOptions, to_mdast};

const UNCLOSED_OPENERS: [&str; 6] = ["**", "__", "~~", "`", "*", "_"];

pub fn plain_text(source: &str) -> String {
    let root =
        to_mdast(source, &ParseOptions::gfm()).expect("markdown without MDX has no syntax errors");
    first_block(&root).unwrap_or_default()
}

fn first_block(node: &Node) -> Option<String> {
    match node {
        Node::Root(_)
        | Node::Blockquote(_)
        | Node::List(_)
        | Node::ListItem(_)
        | Node::FootnoteDefinition(_)
        | Node::Table(_)
        | Node::TableRow(_) => node.children()?.iter().find_map(first_block),
        _ => {
            let mut text = String::new();
            push_inline(node, &mut text);
            let line = text
                .split_whitespace()
                .filter_map(without_unclosed_opener)
                .collect::<Vec<_>>()
                .join(" ");
            (!line.is_empty()).then_some(line)
        }
    }
}

fn push_inline(node: &Node, out: &mut String) {
    match node {
        Node::Text(text) => out.push_str(&text.value),
        Node::InlineCode(code) => out.push_str(&code.value),
        Node::Code(code) => out.push_str(&code.value),
        Node::Image(image) => out.push_str(&image.alt),
        Node::Break(_) => out.push(' '),
        _ => {
            for child in node.children().into_iter().flatten() {
                push_inline(child, out);
            }
        }
    }
}

fn without_unclosed_opener(word: &str) -> Option<&str> {
    let rest = UNCLOSED_OPENERS
        .iter()
        .find_map(|opener| word.strip_prefix(opener));
    match rest {
        Some("") if !matches!(word, "*" | "_") => None,
        Some("") | None => Some(word),
        Some(rest) => Some(rest),
    }
}
