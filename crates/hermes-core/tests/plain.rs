use hermes_core::plain_text;

const CASES: [(&str, &str); 14] = [
    ("", ""),
    ("plain words", "plain words"),
    (
        "- **Fri Dec 11, 1pm:** Dex x Builders\n- **Mon Dec 14:** Factory",
        "Fri Dec 11, 1pm: Dex x Builders",
    ),
    ("## This week\n\nBody text", "This week"),
    ("\n\n1. First item\n2. Second item", "First item"),
    ("> quoted *text* here", "quoted text here"),
    (
        "Run `cargo test` and read [the docs](https://example.com).",
        "Run cargo test and read the docs.",
    ),
    ("line one\nline two", "line one line two"),
    ("hard  \nbreak", "hard break"),
    ("**Should I set up the rou", "Should I set up the rou"),
    ("Run `cargo te", "Run cargo te"),
    ("It ends with **", "It ends with"),
    (
        "2 * 3 uses snake_case and a_b",
        "2 * 3 uses snake_case and a_b",
    ),
    ("~~gone~~ and ![a diagram](x.png)", "gone and a diagram"),
];

#[test]
fn the_first_block_reads_as_one_line_without_markdown_markers() {
    for (markdown, plain) in CASES {
        assert_eq!(plain_text(markdown), plain, "{markdown:?}");
    }
}
