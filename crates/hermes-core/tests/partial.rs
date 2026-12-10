use hermes_core::close_open_markdown;

const SAMPLE: &str = "Intro with **bold lead:** and `code`.\n\n- **Fri Dec 11:** call `dex`\n- plain 2 * 3 and snake_case\n\n```rust\nlet a = \"**not bold**\";\n```\n\nDone with **emphasis** here.";

fn balanced(text: &str) -> bool {
    let fences = text
        .lines()
        .filter(|line| line.trim_start().starts_with("```"))
        .count();
    if fences % 2 == 1 {
        return false;
    }
    let mut in_fence = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        let outside_code: String = line.split('`').step_by(2).collect();
        if line.matches('`').count() % 2 == 1 || outside_code.matches("**").count() % 2 == 1 {
            return false;
        }
    }
    true
}

#[test]
fn every_prefix_of_a_stream_renders_without_open_markers() {
    for (end, _) in SAMPLE.char_indices().chain([(SAMPLE.len(), ' ')]) {
        let prefix = &SAMPLE[..end];
        let closed = close_open_markdown(prefix);
        assert!(balanced(&closed), "prefix {prefix:?} closed as {closed:?}");
        assert!(closed.starts_with(prefix), "{prefix:?} is kept as written");
    }
}

#[test]
fn finished_text_is_returned_untouched() {
    assert_eq!(close_open_markdown(SAMPLE), SAMPLE);
    assert_eq!(close_open_markdown("2 * 3 = 6"), "2 * 3 = 6");
}

#[test]
fn open_bold_code_and_fence_are_closed() {
    assert_eq!(close_open_markdown("a **b"), "a **b**");
    assert_eq!(close_open_markdown("run `ls"), "run `ls`");
    assert_eq!(close_open_markdown("use **`foo"), "use **`foo`**");
    assert_eq!(close_open_markdown("```sh\nls"), "```sh\nls\n```");
}
