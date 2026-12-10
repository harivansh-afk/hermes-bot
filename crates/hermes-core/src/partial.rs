use std::borrow::Cow;

const FENCE: &str = "```";
const BOLD: &str = "**";
const CODE: char = '`';

pub fn close_open_markdown(text: &str) -> Cow<'_, str> {
    let fenced = text
        .lines()
        .filter(|line| line.trim_start().starts_with(FENCE))
        .count()
        % 2
        == 1;
    if fenced {
        return Cow::Owned(format!("{text}\n{FENCE}"));
    }
    let last_line = text.rsplit('\n').next().unwrap_or_default();
    let (in_code, in_bold) = open_spans(last_line);
    if !in_code && !in_bold {
        return Cow::Borrowed(text);
    }
    let mut closed = text.to_owned();
    if in_code {
        closed.push(CODE);
    }
    if in_bold {
        closed.push_str(BOLD);
    }
    Cow::Owned(closed)
}

fn open_spans(line: &str) -> (bool, bool) {
    let mut in_code = false;
    let mut in_bold = false;
    let mut rest = line;
    while let Some(first) = rest.chars().next() {
        if first == CODE {
            in_code = !in_code;
            rest = &rest[first.len_utf8()..];
        } else if !in_code && rest.starts_with(BOLD) {
            in_bold = !in_bold;
            rest = &rest[BOLD.len()..];
        } else {
            rest = &rest[first.len_utf8()..];
        }
    }
    (in_code, in_bold)
}
