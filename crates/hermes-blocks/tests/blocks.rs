use std::mem::discriminant;

use hermes_blocks::{
    AgentComm, AgentCommGroup, Alignment, Block, BlockKind, BubbleChrome, CORNER_ROUND,
    CORNER_TIGHT, CalloutKind, CollapsedRow, CommDirection, Corners, GAP_BREAK, GAP_GROUPED,
    GitHubKind, Image, InlineCodeKind, InlineSpan, LinkKind, MediaKind, RoutineAction,
    RoutineChange, RowKind, Sender, SystemEntry, bind_trailing_punctuation, classify_inline_code,
    classify_link, collapse_system_rows, emoji_only, group_bubbles, inline_spans, separator_before,
    split,
};

const MULTIPLIER: u64 = 6_364_136_223_846_793_005;
const INCREMENT: u64 = 1_442_695_040_888_963_407;

struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(MULTIPLIER).wrapping_add(INCREMENT);
        self.0 >> 33
    }

    fn below(&mut self, bound: usize) -> usize {
        (self.next() as usize) % bound
    }
}

fn joined_sources(blocks: &[Block]) -> String {
    blocks.iter().map(|b| b.source.as_str()).collect()
}

fn assert_streaming_invariants(text: &str) {
    let mut prev_closed_kinds: Vec<std::mem::Discriminant<BlockKind>> = Vec::new();
    let boundaries: Vec<usize> = text
        .char_indices()
        .map(|(i, _)| i)
        .chain(std::iter::once(text.len()))
        .collect();

    for end in boundaries {
        let prefix = &text[..end];
        let blocks = split(prefix, true);
        assert_eq!(
            joined_sources(&blocks),
            prefix,
            "sources did not reproduce prefix {prefix:?}"
        );

        assert!(
            blocks.len() >= prev_closed_kinds.len(),
            "closed block vanished at prefix {prefix:?}: prev_closed={}, now={:?}",
            prev_closed_kinds.len(),
            blocks
        );
        for (idx, prev_kind) in prev_closed_kinds.iter().enumerate() {
            assert_eq!(
                discriminant(&blocks[idx].kind),
                *prev_kind,
                "closed block {idx} changed kind at prefix {prefix:?}: now={:?}",
                blocks[idx]
            );
        }

        let mut next_closed = Vec::new();
        for block in &blocks {
            if block.closed {
                next_closed.push(discriminant(&block.kind));
            } else {
                break;
            }
        }
        assert!(
            next_closed.len() >= prev_closed_kinds.len(),
            "closed prefix shrank at prefix {prefix:?}"
        );
        prev_closed_kinds = next_closed;
    }

    let final_blocks = split(text, false);
    assert_eq!(joined_sources(&final_blocks), text);
}

#[test]
fn split_prose_and_code_fences() {
    let input = "Intro paragraph.\n\n```rust\nfn main() {}\n```\n\nOutro.";
    let blocks = split(input, false);
    assert_eq!(joined_sources(&blocks), input);
    assert_eq!(blocks.len(), 3);
    assert_eq!(blocks[0].kind, BlockKind::Prose);
    assert_eq!(
        blocks[1].kind,
        BlockKind::Code {
            lang: Some("rust".to_owned()),
            text: "fn main() {}".to_owned(),
            closed: true,
        }
    );
    assert_eq!(blocks[2].kind, BlockKind::Prose);
}

#[test]
fn split_unclosed_code_and_tilde_fences() {
    let unclosed = "```python\nprint(1)";
    let blocks = split(unclosed, true);
    assert_eq!(joined_sources(&blocks), unclosed);
    assert_eq!(
        blocks[0].kind,
        BlockKind::Code {
            lang: Some("python".to_owned()),
            text: "print(1)".to_owned(),
            closed: false,
        }
    );

    let tilde = "~~~\nhello\n~~~";
    let blocks = split(tilde, false);
    assert_eq!(
        blocks[0].kind,
        BlockKind::Code {
            lang: None,
            text: "hello".to_owned(),
            closed: true,
        }
    );
}

#[test]
fn split_mermaid_settled_vs_streaming_and_unclosed() {
    let full = "```mermaid\ngraph TD\n  A --> B\n```";
    let settled = split(full, false);
    assert_eq!(joined_sources(&settled), full);
    assert_eq!(
        settled[0].kind,
        BlockKind::Mermaid {
            source: "graph TD\n  A --> B".to_owned(),
            closed: true,
        }
    );

    let streaming = split(full, true);
    assert!(matches!(
        &streaming[0].kind,
        BlockKind::Code {
            lang: Some(lang),
            text,
            ..
        } if lang == "mermaid" && text == "graph TD\n  A --> B"
    ));

    let closed_while_streaming = "```mermaid\ngraph TD\n  A --> B\n```\nNext";
    let streaming_closed = split(closed_while_streaming, true);
    assert_eq!(
        streaming_closed[0].kind,
        BlockKind::Code {
            lang: Some("mermaid".to_owned()),
            text: "graph TD\n  A --> B".to_owned(),
            closed: true,
        }
    );

    let unclosed = "```mermaid\ngraph TD\n  A --> B";
    let settled_unclosed = split(unclosed, false);
    assert_eq!(
        settled_unclosed[0].kind,
        BlockKind::Code {
            lang: Some("mermaid".to_owned()),
            text: "graph TD\n  A --> B".to_owned(),
            closed: false,
        }
    );
}

#[test]
fn empty_table_cells_do_not_include_their_delimiters() {
    let source = "| Item | | Size | Price |\n|---|---|---|---|\n| Total |  |  | $147.42 |\n| A \\| B || M ||";
    let blocks = split(source, false);
    let BlockKind::Table { header, rows, .. } = &blocks[0].kind else {
        panic!("missing table")
    };
    assert_eq!(header[1], "");
    assert_eq!(rows[0], ["Total", "", "", "$147.42"]);
    assert_eq!(rows[1], ["A | B", "", "M", ""]);
    assert_eq!(joined_sources(&blocks), source);
}

#[test]
fn split_tables_and_streaming_rows() {
    let table = "| Name | Score | Notes |\n| :--- | ---: | :---: |\n| Alice | 98 | ok |\n| Bob | 85 | fine |";
    let blocks = split(table, false);
    assert_eq!(joined_sources(&blocks), table);
    assert_eq!(blocks.len(), 1);
    assert_eq!(
        blocks[0].kind,
        BlockKind::Table {
            header: vec!["Name".to_owned(), "Score".to_owned(), "Notes".to_owned()],
            rows: vec![
                vec!["Alice".to_owned(), "98".to_owned(), "ok".to_owned()],
                vec!["Bob".to_owned(), "85".to_owned(), "fine".to_owned()],
            ],
            alignments: vec![Alignment::Left, Alignment::Right, Alignment::Center],
        }
    );

    let half_delim = "| Name | Score |\n| --- |";
    let blocks = split(half_delim, true);
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].kind, BlockKind::Prose);

    let half_row = "| Name | Score |\n| --- | ---: |\n| Alice | 98 |\n| Bob";
    let blocks = split(half_row, true);
    assert_eq!(joined_sources(&blocks), half_row);
    assert_eq!(blocks.len(), 1);
    assert_eq!(
        blocks[0].kind,
        BlockKind::Table {
            header: vec!["Name".to_owned(), "Score".to_owned()],
            rows: vec![vec!["Alice".to_owned(), "98".to_owned()]],
            alignments: vec![Alignment::None, Alignment::Right],
        }
    );
}

#[test]
fn split_display_math_variants() {
    let block_dollar = "$$\n\\int_0^1 x^2 dx\n$$";
    let blocks = split(block_dollar, false);
    assert_eq!(joined_sources(&blocks), block_dollar);
    assert_eq!(
        blocks[0].kind,
        BlockKind::DisplayMath {
            tex: "\\int_0^1 x^2 dx".to_owned(),
            closed: true,
        }
    );

    let single_dollar_line = "$$E = mc^2$$";
    let blocks = split(single_dollar_line, false);
    assert_eq!(
        blocks[0].kind,
        BlockKind::DisplayMath {
            tex: "E = mc^2".to_owned(),
            closed: true,
        }
    );

    let bracket_math = "\\[\na^2 + b^2 = c^2\n\\]";
    let blocks = split(bracket_math, false);
    assert_eq!(
        blocks[0].kind,
        BlockKind::DisplayMath {
            tex: "a^2 + b^2 = c^2".to_owned(),
            closed: true,
        }
    );

    let fenced_math = "```math\n\\sum_{i=1}^n i\n```";
    let blocks = split(fenced_math, false);
    assert_eq!(
        blocks[0].kind,
        BlockKind::DisplayMath {
            tex: "\\sum_{i=1}^n i".to_owned(),
            closed: true,
        }
    );

    let inline_single = "The cost is $5 and $10.";
    let blocks = split(inline_single, false);
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].kind, BlockKind::Prose);
}

#[test]
fn split_images_and_image_rows() {
    let one = "![cat](https://example.com/cat.png)";
    let blocks = split(one, false);
    assert_eq!(joined_sources(&blocks), one);
    assert_eq!(
        blocks[0].kind,
        BlockKind::Image(Image {
            alt: "cat".to_owned(),
            url: "https://example.com/cat.png".to_owned(),
        })
    );

    let two = "![a](https://example.com/a.png) ![b](https://example.com/b.png)";
    let blocks = split(two, false);
    assert_eq!(joined_sources(&blocks), two);
    assert_eq!(
        blocks[0].kind,
        BlockKind::ImageRow(vec![
            Image {
                alt: "a".to_owned(),
                url: "https://example.com/a.png".to_owned(),
            },
            Image {
                alt: "b".to_owned(),
                url: "https://example.com/b.png".to_owned(),
            },
        ])
    );

    let mixed = "Look: ![cat](https://example.com/cat.png)";
    let blocks = split(mixed, false);
    assert_eq!(blocks[0].kind, BlockKind::Prose);
}

#[test]
fn split_bare_url_link_card() {
    let bare = "https://example.com/post?id=42";
    let blocks = split(bare, false);
    assert_eq!(joined_sources(&blocks), bare);
    assert_eq!(
        blocks[0].kind,
        BlockKind::LinkCard {
            url: bare.to_owned(),
        }
    );

    let with_text = "Read https://example.com/post";
    let blocks = split(with_text, false);
    assert_eq!(blocks[0].kind, BlockKind::Prose);

    let streaming_open = split(bare, true);
    assert_eq!(streaming_open[0].kind, BlockKind::Prose);

    let streaming_closed = split("https://example.com/post\n\nMore text", true);
    assert_eq!(
        streaming_closed[0].kind,
        BlockKind::LinkCard {
            url: "https://example.com/post".to_owned(),
        }
    );
    assert_eq!(streaming_closed[1].kind, BlockKind::Prose);
}

#[test]
fn split_media_lines_by_extension() {
    let input = concat!(
        "Here are files:\n",
        "MEDIA:/tmp/photo.PNG\n",
        "MEDIA:/tmp/clip.mp4\n",
        "MEDIA:/tmp/voice.ogg\n",
        "MEDIA:/tmp/report.pdf\n",
        "```\n",
        "MEDIA:/tmp/inside_code.png\n",
        "```",
    );
    let blocks = split(input, false);
    assert_eq!(joined_sources(&blocks), input);
    assert_eq!(blocks.len(), 6);
    assert_eq!(blocks[0].kind, BlockKind::Prose);
    assert_eq!(
        blocks[1].kind,
        BlockKind::Media {
            path: "/tmp/photo.PNG".to_owned(),
            kind: MediaKind::Image,
        }
    );
    assert_eq!(
        blocks[2].kind,
        BlockKind::Media {
            path: "/tmp/clip.mp4".to_owned(),
            kind: MediaKind::Video,
        }
    );
    assert_eq!(
        blocks[3].kind,
        BlockKind::Media {
            path: "/tmp/voice.ogg".to_owned(),
            kind: MediaKind::Audio,
        }
    );
    assert_eq!(
        blocks[4].kind,
        BlockKind::Media {
            path: "/tmp/report.pdf".to_owned(),
            kind: MediaKind::File,
        }
    );
    assert!(matches!(blocks[5].kind, BlockKind::Code { .. }));
}

#[test]
fn split_task_list_items() {
    let input = "- [x] Ship parser\n- [ ] Wire UI\n- Plain item";
    let blocks = split(input, false);
    assert_eq!(joined_sources(&blocks), input);
    assert_eq!(blocks.len(), 3);
    assert_eq!(
        blocks[0].kind,
        BlockKind::TaskItem {
            checked: true,
            text: "Ship parser".to_owned(),
        }
    );
    assert_eq!(
        blocks[1].kind,
        BlockKind::TaskItem {
            checked: false,
            text: "Wire UI".to_owned(),
        }
    );
    assert_eq!(blocks[2].kind, BlockKind::Prose);
}

#[test]
fn classify_links_inline_code_and_punctuation() {
    assert_eq!(
        classify_link("https://github.com/rust-lang/rust/pull/12345", "PR"),
        LinkKind::GitHub {
            owner: "rust-lang".to_owned(),
            repo: "rust".to_owned(),
            number: 12345,
            kind: GitHubKind::PullRequest,
        }
    );
    assert_eq!(
        classify_link(
            "https://github.com/org/repo/issues/99#issuecomment-1",
            "#99"
        ),
        LinkKind::GitHub {
            owner: "org".to_owned(),
            repo: "repo".to_owned(),
            number: 99,
            kind: GitHubKind::Issue,
        }
    );
    assert_eq!(
        classify_link("https://example.com/source", "3"),
        LinkKind::Citation {
            number: 3,
            url: "https://example.com/source".to_owned(),
        }
    );
    assert_eq!(
        classify_link("https://example.com/docs", "Docs"),
        LinkKind::External {
            url: "https://example.com/docs".to_owned(),
        }
    );

    assert_eq!(
        classify_inline_code("/tmp/out.png"),
        InlineCodeKind::FilePath("/tmp/out.png".to_owned())
    );
    assert_eq!(
        classify_inline_code("/home/rathi/notes.md"),
        InlineCodeKind::FilePath("/home/rathi/notes.md".to_owned())
    );
    assert_eq!(
        classify_inline_code("~/Git/hermes-bot/Cargo.toml"),
        InlineCodeKind::FilePath("~/Git/hermes-bot/Cargo.toml".to_owned())
    );
    assert_eq!(
        classify_inline_code("file:///tmp/report.pdf"),
        InlineCodeKind::FilePath("/tmp/report.pdf".to_owned())
    );
    assert_eq!(
        classify_inline_code("/sand-data/secret.json"),
        InlineCodeKind::Code
    );
    assert_eq!(classify_inline_code("cargo test"), InlineCodeKind::Code);

    assert_eq!(bind_trailing_punctuation("., next"), (".,", " next"));
    assert_eq!(bind_trailing_punctuation(")? "), (")?", " "));
    assert_eq!(bind_trailing_punctuation(" hello"), ("", " hello"));

    let spans = inline_spans(
        "See [PR](https://github.com/a/b/pull/7), [1](https://x.com/doc). Open `/tmp/a.txt`!",
    );
    assert_eq!(
        spans,
        vec![
            InlineSpan::Text("See ".to_owned()),
            InlineSpan::Link {
                label: "PR".to_owned(),
                kind: LinkKind::GitHub {
                    owner: "a".to_owned(),
                    repo: "b".to_owned(),
                    number: 7,
                    kind: GitHubKind::PullRequest,
                },
                trailing_punctuation: ",".to_owned(),
            },
            InlineSpan::Text(" ".to_owned()),
            InlineSpan::Link {
                label: "1".to_owned(),
                kind: LinkKind::Citation {
                    number: 1,
                    url: "https://x.com/doc".to_owned(),
                },
                trailing_punctuation: ".".to_owned(),
            },
            InlineSpan::Text(" Open ".to_owned()),
            InlineSpan::Code {
                text: "/tmp/a.txt".to_owned(),
                kind: InlineCodeKind::FilePath("/tmp/a.txt".to_owned()),
            },
            InlineSpan::Text("!".to_owned()),
        ]
    );
}

#[test]
fn emoji_only_detects_single_rgi_emoji() {
    for yes in [
        "😀",
        "  🔥  ",
        "❤️",
        "👍🏽",
        "👨‍👩‍👧‍👦",
        "👩‍💻",
        "🏳️‍🌈",
        "🇺🇸",
        "1️⃣",
        "#️⃣",
        "🏴󠁧󠁢󠁥󠁮󠁧󠁿",
        "✨",
        "❤️‍🔥",
    ] {
        assert!(emoji_only(yes), "expected true for {yes:?}");
    }

    for no in [
        "",
        "   ",
        "a",
        "1",
        "#",
        "*",
        "©",
        "😀😀",
        "😀 🔥",
        "hi 🔥",
        "🔥!",
        "🇺🇸🇯🇵",
        "🇺",
        "❤\u{FE0E}",
        "\u{200D}",
        "\u{FE0F}",
    ] {
        assert!(!emoji_only(no), "expected false for {no:?}");
    }
}

#[test]
fn bubble_grouping_corners_and_gaps() {
    let seq = [
        (Sender::User, RowKind::Bubble),
        (Sender::User, RowKind::Bubble),
        (Sender::User, RowKind::Bubble),
        (Sender::Assistant, RowKind::Bubble),
        (Sender::Assistant, RowKind::Bubble),
        (Sender::Assistant, RowKind::Card),
        (Sender::Assistant, RowKind::Bubble),
        (Sender::System, RowKind::System),
        (Sender::Assistant, RowKind::Bubble),
    ];
    let chrome = group_bubbles(&seq);
    assert_eq!(
        chrome,
        vec![
            BubbleChrome {
                corners: Corners {
                    top_left: CORNER_ROUND,
                    top_right: CORNER_ROUND,
                    bottom_left: CORNER_ROUND,
                    bottom_right: CORNER_TIGHT,
                },
                gap_above: 0,
            },
            BubbleChrome {
                corners: Corners {
                    top_left: CORNER_ROUND,
                    top_right: CORNER_TIGHT,
                    bottom_left: CORNER_ROUND,
                    bottom_right: CORNER_TIGHT,
                },
                gap_above: GAP_GROUPED,
            },
            BubbleChrome {
                corners: Corners {
                    top_left: CORNER_ROUND,
                    top_right: CORNER_TIGHT,
                    bottom_left: CORNER_ROUND,
                    bottom_right: CORNER_ROUND,
                },
                gap_above: GAP_GROUPED,
            },
            BubbleChrome {
                corners: Corners {
                    top_left: CORNER_ROUND,
                    top_right: CORNER_ROUND,
                    bottom_left: CORNER_TIGHT,
                    bottom_right: CORNER_ROUND,
                },
                gap_above: GAP_BREAK,
            },
            BubbleChrome {
                corners: Corners {
                    top_left: CORNER_TIGHT,
                    top_right: CORNER_ROUND,
                    bottom_left: CORNER_ROUND,
                    bottom_right: CORNER_ROUND,
                },
                gap_above: GAP_GROUPED,
            },
            BubbleChrome {
                corners: Corners {
                    top_left: CORNER_ROUND,
                    top_right: CORNER_ROUND,
                    bottom_left: CORNER_ROUND,
                    bottom_right: CORNER_ROUND,
                },
                gap_above: GAP_GROUPED,
            },
            BubbleChrome {
                corners: Corners {
                    top_left: CORNER_ROUND,
                    top_right: CORNER_ROUND,
                    bottom_left: CORNER_ROUND,
                    bottom_right: CORNER_ROUND,
                },
                gap_above: GAP_GROUPED,
            },
            BubbleChrome {
                corners: Corners {
                    top_left: CORNER_ROUND,
                    top_right: CORNER_ROUND,
                    bottom_left: CORNER_ROUND,
                    bottom_right: CORNER_ROUND,
                },
                gap_above: GAP_BREAK,
            },
            BubbleChrome {
                corners: Corners {
                    top_left: CORNER_ROUND,
                    top_right: CORNER_ROUND,
                    bottom_left: CORNER_ROUND,
                    bottom_right: CORNER_ROUND,
                },
                gap_above: GAP_BREAK,
            },
        ]
    );
}

#[test]
fn date_separators_rules_and_formats() {
    let dec11_2026_1000 = 1_796_983_200;
    let dec11_2026_0941 = dec11_2026_1000 - 19 * 60;
    let dec10_2026_0941 = dec11_2026_0941 - 86_400;
    let dec08_2026_0941 = dec11_2026_0941 - 3 * 86_400;
    let dec08_2025_0941 = dec08_2026_0941 - 365 * 86_400;

    assert_eq!(
        separator_before(None, dec11_2026_0941, dec11_2026_1000, 0),
        Some("9:41 AM".to_owned())
    );
    assert_eq!(
        separator_before(
            Some(dec11_2026_0941),
            dec11_2026_0941 + 14 * 60 + 59,
            dec11_2026_1000,
            0
        ),
        None
    );
    assert_eq!(
        separator_before(
            Some(dec11_2026_0941),
            dec11_2026_0941 + 15 * 60,
            dec11_2026_1000,
            0
        ),
        Some("9:56 AM".to_owned())
    );
    assert_eq!(
        separator_before(None, dec10_2026_0941, dec11_2026_1000, 0),
        Some("Yesterday 9:41 AM".to_owned())
    );
    assert_eq!(
        separator_before(None, dec08_2026_0941, dec11_2026_1000, 0),
        Some("Tue, Dec 8 9:41 AM".to_owned())
    );
    assert_eq!(
        separator_before(None, dec08_2025_0941, dec11_2026_1000, 0),
        Some("Dec 8, 2025 9:41 AM".to_owned())
    );

    let dec11_utc_0455 = dec11_2026_1000 - 5 * 3600 - 5 * 60;
    let dec11_utc_0505 = dec11_utc_0455 + 10 * 60;
    assert_eq!(
        separator_before(
            Some(dec11_utc_0455),
            dec11_utc_0505,
            dec11_2026_1000,
            -5 * 3600
        ),
        Some("12:05 AM".to_owned())
    );
}

#[test]
fn collapse_agent_comms_and_routine_changes() {
    let entries = vec![
        SystemEntry::AgentComm(AgentComm {
            peer: "alpha".to_owned(),
            direction: CommDirection::Outbound,
        }),
        SystemEntry::AgentComm(AgentComm {
            peer: "beta".to_owned(),
            direction: CommDirection::Inbound,
        }),
        SystemEntry::AgentComm(AgentComm {
            peer: "alpha".to_owned(),
            direction: CommDirection::Outbound,
        }),
        SystemEntry::Other(0usize),
        SystemEntry::RoutineChange(RoutineChange {
            routine_id: "r1".to_owned(),
            name: "Digest".to_owned(),
            action: RoutineAction::Created,
        }),
        SystemEntry::RoutineChange(RoutineChange {
            routine_id: "r1".to_owned(),
            name: "Daily Digest".to_owned(),
            action: RoutineAction::Updated,
        }),
        SystemEntry::RoutineChange(RoutineChange {
            routine_id: "r2".to_owned(),
            name: "Cleanup".to_owned(),
            action: RoutineAction::Created,
        }),
        SystemEntry::RoutineChange(RoutineChange {
            routine_id: "r2".to_owned(),
            name: "Cleanup".to_owned(),
            action: RoutineAction::Deleted,
        }),
        SystemEntry::RoutineChange(RoutineChange {
            routine_id: "r3".to_owned(),
            name: "Monitor".to_owned(),
            action: RoutineAction::Enabled,
        }),
        SystemEntry::RoutineChange(RoutineChange {
            routine_id: "r3".to_owned(),
            name: "Monitor".to_owned(),
            action: RoutineAction::Disabled,
        }),
    ];

    let collapsed = collapse_system_rows(entries);
    assert_eq!(
        collapsed,
        vec![
            CollapsedRow::AgentCommGroup(AgentCommGroup {
                peers: vec!["alpha".to_owned(), "beta".to_owned()],
                inbound_only: false,
                count: 3,
            }),
            CollapsedRow::Other(0usize),
            CollapsedRow::RoutineChangeGroup(vec![
                RoutineChange {
                    routine_id: "r1".to_owned(),
                    name: "Daily Digest".to_owned(),
                    action: RoutineAction::Created,
                },
                RoutineChange {
                    routine_id: "r2".to_owned(),
                    name: "Cleanup".to_owned(),
                    action: RoutineAction::Deleted,
                },
                RoutineChange {
                    routine_id: "r3".to_owned(),
                    name: "Monitor".to_owned(),
                    action: RoutineAction::Disabled,
                },
            ]),
        ]
    );
}

#[test]
fn streaming_table_and_fence_never_flicker() {
    let table = "| Name | Score |\n| --- | ---: |\n| Alice | 98 |\nBob | 85\n";
    let delim_end = "| Name | Score |\n| --- | ---: |\n".len();
    for end in 1..=table.len() {
        let blocks = split(&table[..end], true);
        assert_eq!(joined_sources(&blocks), &table[..end]);
        assert_eq!(blocks.len(), 1, "split at prefix {:?}", &table[..end]);
        if end < delim_end {
            assert_eq!(blocks[0].kind, BlockKind::Prose);
        } else {
            assert!(matches!(blocks[0].kind, BlockKind::Table { .. }));
        }
    }

    let fence = "```rust\nfn main() {\n    println!(\"ok\");\n}\n```\n";
    for end in 3..=fence.len() {
        let blocks = split(&fence[..end], true);
        assert_eq!(joined_sources(&blocks), &fence[..end]);
        assert_eq!(blocks.len(), 1);
        assert!(matches!(blocks[0].kind, BlockKind::Code { .. }));
    }
}

#[test]
fn date_separators_leap_year_and_year_boundary() {
    let jan1_2026_0010 = 1_767_226_200;
    let dec31_2025_2350 = jan1_2026_0010 - 20 * 60;
    assert_eq!(
        separator_before(None, dec31_2025_2350, jan1_2026_0010, 0),
        Some("Yesterday 11:50 PM".to_owned())
    );

    let feb29_2024_1200 = 1_709_208_000;
    assert_eq!(
        separator_before(None, feb29_2024_1200, jan1_2026_0010, 0),
        Some("Feb 29, 2024 12:00 PM".to_owned())
    );
    assert_eq!(
        separator_before(None, feb29_2024_1200, feb29_2024_1200 + 5 * 86_400, 0),
        Some("Thu, Feb 29 12:00 PM".to_owned())
    );
}

#[test]
fn link_and_emoji_edge_cases() {
    assert_eq!(
        classify_link("https://github.com/org/repo/pull/42/files", "diff"),
        LinkKind::GitHub {
            owner: "org".to_owned(),
            repo: "repo".to_owned(),
            number: 42,
            kind: GitHubKind::PullRequest,
        }
    );
    assert_eq!(
        classify_link("https://github.com/org/repo/issues/new", "new"),
        LinkKind::External {
            url: "https://github.com/org/repo/issues/new".to_owned(),
        }
    );
    assert_eq!(
        classify_link("https://example.com", "0"),
        LinkKind::External {
            url: "https://example.com".to_owned(),
        }
    );
    assert_eq!(classify_inline_code("file:"), InlineCodeKind::Code);
    assert_eq!(classify_inline_code("/tmp/a\n/tmp/b"), InlineCodeKind::Code);
    assert!(emoji_only("©️"));
    assert!(emoji_only("🩷"));
    assert!(!emoji_only("😀\u{200D}"));
    assert!(!emoji_only("\u{200D}😀"));
    assert!(!emoji_only("😀\u{200D}\u{200D}😀"));
}

#[test]
fn streaming_property_corpus_and_fuzz() {
    let corpus = [
        "",
        "Hello world",
        "Intro\n\n```rust\nfn f() {\n  println!(\"hi\");\n}\n```\n\nDone",
        "```mermaid\ngraph LR\n  A --> B\n```\n\nAfter mermaid",
        "| Col A | Col B |\n| :--- | ---: |\n| 1 | 2 |\n| 3 | 4 |\n\nAfter table",
        "| A | B |\n| - | - |\nfoo | bar\nnot a row\n",
        "$$\n\\frac{a}{b}\n$$\n\n$$x^2$$\n\n\\[\ny = mx + b\n\\]\n\nEnd",
        "$$x$$ and prose\n\n$$\nMEDIA:/tmp/not_media.png\n$$\n",
        "![a](https://example.com/1.png)\n\n![b](https://example.com/2.png) ![c](https://example.com/3.png)\n\nhttps://example.com/card\n\nDone",
        "Before\nMEDIA:/tmp/shot.png\nMEDIA:/tmp/vid.mp4\nAfter",
        "- [x] one\n- [ ] two\n- regular\n\n- [x] three\n",
        "- [x] task\n  ---\n\n- [X] upper\n\n  continuation\n",
        "```\ncode\n```x\nmore",
        "Line 1\r\n\r\n```js\r\nconst x = 1;\r\n```\r\n\r\nMEDIA:/tmp/a.mp3\r\n",
        "Unicode 😀\n\n```rust\nlet s = \"日本語\";\n```\n\n| 日本 | 値 |\n| --- | --- |\n| 一 | 1 |\n",
    ];
    for sample in corpus {
        assert_streaming_invariants(sample);
    }

    let tokens = [
        "hello ",
        "world",
        "\n",
        "\n\n",
        "\r\n",
        "```",
        "```rust\n",
        "```mermaid\n",
        "```math\n",
        "~~~\n",
        "| a | b |\n",
        "| --- | ---: |\n",
        "| 1 | 2 |\n",
        "foo | bar\n",
        "$$\n",
        "$$x+1$$\n",
        "\\[\n",
        "\\]\n",
        "MEDIA:/tmp/a.png\n",
        "MEDIA:/tmp/b.mp4\n",
        "![alt](https://x.com/i.png)",
        "https://example.com/path",
        "- [x] task\n",
        "- [ ] todo\n",
        "- bullet\n",
        "---",
        "  ",
        "😀",
    ];

    let mut rng = Random(42);
    for _ in 0..200 {
        let len = 1 + rng.below(14);
        let mut doc = String::new();
        for _ in 0..len {
            doc.push_str(tokens[rng.below(tokens.len())]);
        }
        assert_streaming_invariants(&doc);
    }
}

#[test]
fn split_github_callouts() {
    let kinds = [
        ("NOTE", CalloutKind::Note),
        ("TIP", CalloutKind::Tip),
        ("IMPORTANT", CalloutKind::Important),
        ("WARNING", CalloutKind::Warning),
        ("caution", CalloutKind::Caution),
    ];
    for (marker, expected) in kinds {
        let text = format!("Before.\n\n> [!{marker}]\n> First line.\n> Second **line**.\n\nAfter.");
        let blocks = split(&text, false);
        assert_eq!(joined_sources(&blocks), text);
        let callout = blocks
            .iter()
            .find_map(|block| match &block.kind {
                BlockKind::Callout { kind, body } => Some((*kind, body.clone())),
                _ => None,
            })
            .unwrap_or_else(|| panic!("{marker} parses as a callout"));
        assert_eq!(
            callout,
            (expected, "First line.\nSecond **line**.".to_owned())
        );
        assert!(!callout.1.contains("[!"));
    }
    let plain = split("> just a quote", false);
    assert!(matches!(plain[0].kind, BlockKind::Prose));
    let unknown = split("> [!SHOUT]\n> loud", false);
    assert!(matches!(unknown[0].kind, BlockKind::Prose));
}
