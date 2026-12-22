//! Pure-Rust Markdown parser unit and regression tests.

use anvil_client::{
    MdBlock, MdContext, MdLinkTarget, MdListItem, MdSpan, parse_inlines, parse_markdown,
};

fn blob_target(repo: &str, git_ref: &str, path: &str, line: Option<u64>) -> MdLinkTarget {
    MdLinkTarget::Blob {
        repo: repo.to_owned(),
        git_ref: git_ref.to_owned(),
        path: path.to_owned(),
        line,
    }
}

#[test]
fn markdown_parses_blocks_and_autolinks() {
    let ctx = MdContext {
        repo: Some("demo".into()),
        git_ref: Some("main".into()),
        base_dir: "docs".into(),
        commits_enabled: true,
        ..MdContext::default()
    };
    let doc = "# Heading\n\nSee #42 and commit abcdef1234 plus [rel](guide.md).\n\n- [x] done\n\n```rust\nfn main() {}\n```\n";
    let blocks = parse_markdown(doc, &ctx);
    assert!(matches!(
        blocks.first(),
        Some(MdBlock::Heading { level: 1, .. })
    ));
    let Some(MdBlock::Paragraph(spans)) = blocks.get(1) else {
        assert!(matches!(blocks.get(1), Some(MdBlock::Paragraph(_))));
        return;
    };
    assert!(spans.iter().any(|s| matches!(
        s,
        MdSpan::Link {
            target: MdLinkTarget::Issue { number: 42, .. },
            ..
        }
    )));
    assert!(spans.iter().any(|s| matches!(
        s,
        MdSpan::Link {
            target: MdLinkTarget::Commit { .. },
            ..
        }
    )));
    assert!(spans.iter().any(|s| matches!(
        s,
        MdSpan::Link {
            target: MdLinkTarget::Blob { git_ref, path, .. },
            ..
        } if git_ref == "main" && path == "docs/guide.md"
    )));
    assert!(
        blocks
            .iter()
            .any(|b| matches!(b, MdBlock::CodeBlock { lang, .. } if lang == "rust"))
    );
}

#[test]
fn markdown_rejects_unsafe_schemes() {
    let ctx = MdContext::default();
    let doc = "See [safe](https://example.com) and [xss](javascript:alert(1)).";
    let blocks = parse_markdown(doc, &ctx);
    let Some(MdBlock::Paragraph(spans)) = blocks.first() else {
        assert!(matches!(blocks.first(), Some(MdBlock::Paragraph(_))));
        return;
    };
    assert!(spans.iter().any(|s| matches!(
        s,
        MdSpan::Link {
            target: MdLinkTarget::External(u),
            ..
        } if u == "https://example.com"
    )));
    assert!(!spans.iter().any(|s| matches!(
        s,
        MdSpan::Link {
            target: MdLinkTarget::External(u),
            ..
        } if u.starts_with("javascript:")
    )));
}

fn assert_bug_50_link_bracket_boundaries(ctx: &MdContext) {
    // 1. Greedy `[...](...)` matching must not span unescaped `]` / `[` boundaries.
    assert_eq!(
        parse_markdown("[tag] see [docs](https://example.com)", ctx),
        vec![MdBlock::Paragraph(vec![
            MdSpan::Text("[tag] see ".into()),
            MdSpan::Link {
                label: "docs".into(),
                target: MdLinkTarget::External("https://example.com".into()),
            },
        ])]
    );

    for prefix in [
        "[tag] see ",
        "[outer ",
        "[a][b] ",
        "[a]",
        "[日本語] [tag2] ",
    ] {
        let doc = format!("{prefix}[docs](https://example.com)");
        assert_eq!(
            parse_markdown(&doc, ctx),
            vec![MdBlock::Paragraph(vec![
                MdSpan::Text(prefix.into()),
                MdSpan::Link {
                    label: "docs".into(),
                    target: MdLinkTarget::External("https://example.com".into()),
                },
            ])],
            "prefix {prefix:?} must not be swallowed into link label"
        );
    }

    // Escaped brackets inside a label stay valid; an escaped closing bracket does not close a link.
    assert_eq!(
        parse_markdown("[a \\[b\\]](https://example.com)", ctx),
        vec![MdBlock::Paragraph(vec![MdSpan::Link {
            label: "a \\[b\\]".into(),
            target: MdLinkTarget::External("https://example.com".into()),
        }])]
    );
    assert_eq!(
        parse_markdown("[a \\\\](https://example.com)", ctx),
        vec![MdBlock::Paragraph(vec![MdSpan::Link {
            label: "a \\\\".into(),
            target: MdLinkTarget::External("https://example.com".into()),
        }])]
    );
    assert_eq!(
        parse_markdown("[a \\](https://example.com)", ctx),
        vec![MdBlock::Paragraph(vec![MdSpan::Text(
            "[a \\](https://example.com)".into()
        )])]
    );
}

fn assert_bug_50_balanced_link_labels(ctx: &MdContext) {
    for (doc, expected_label) in [
        ("[API [v2]](https://example.com)", "API [v2]"),
        ("[a [b] [c]](https://example.com)", "a [b] [c]"),
        ("[[v2]](https://example.com)", "[v2]"),
        ("[a [b [c]]](https://example.com)", "a [b [c]]"),
    ] {
        assert_eq!(
            parse_markdown(doc, ctx),
            vec![MdBlock::Paragraph(vec![MdSpan::Link {
                label: expected_label.into(),
                target: MdLinkTarget::External("https://example.com".into()),
            }])],
            "balanced bracket label should parse as link: {doc:?}"
        );
    }

    assert_eq!(
        parse_markdown("[tag] see [API [v2]](https://example.com)", ctx),
        vec![MdBlock::Paragraph(vec![
            MdSpan::Text("[tag] see ".into()),
            MdSpan::Link {
                label: "API [v2]".into(),
                target: MdLinkTarget::External("https://example.com".into()),
            },
        ])]
    );
    assert!(!md_has_any_link("[a\nb](https://example.com)", ctx));
    assert!(!md_has_any_link("[a\\\nb](https://example.com)", ctx));
}

fn assert_bug_50_list_followed_by_rule(ctx: &MdContext) {
    assert_eq!(
        parse_markdown("- -\n- - -", ctx),
        vec![
            MdBlock::List {
                ordered: false,
                items: vec![MdListItem {
                    checked: None,
                    spans: vec![MdSpan::Text("-".into())],
                }],
            },
            MdBlock::Rule,
        ]
    );
    assert_eq!(
        parse_markdown("* *\n* * *", ctx),
        vec![
            MdBlock::List {
                ordered: false,
                items: vec![MdListItem {
                    checked: None,
                    spans: vec![MdSpan::Text("*".into())],
                }],
            },
            MdBlock::Rule,
        ]
    );
    assert_eq!(
        parse_markdown("- item\n- - -\n- next", ctx),
        vec![
            MdBlock::List {
                ordered: false,
                items: vec![MdListItem {
                    checked: None,
                    spans: vec![MdSpan::Text("item".into())],
                }],
            },
            MdBlock::Rule,
            MdBlock::List {
                ordered: false,
                items: vec![MdListItem {
                    checked: None,
                    spans: vec![MdSpan::Text("next".into())],
                }],
            },
        ]
    );
}

fn assert_bug_50_horizontal_rule_markers(ctx: &MdContext) {
    // 2. Horizontal rules require >= 3 marker occurrences, not >= 3 total bytes.
    assert_eq!(
        parse_markdown("- -", ctx),
        vec![MdBlock::List {
            ordered: false,
            items: vec![MdListItem {
                checked: None,
                spans: vec![MdSpan::Text("-".into())],
            }],
        }]
    );
    assert_eq!(
        parse_markdown("* *", ctx),
        vec![MdBlock::List {
            ordered: false,
            items: vec![MdListItem {
                checked: None,
                spans: vec![MdSpan::Text("*".into())],
            }],
        }]
    );
    assert_eq!(
        parse_markdown("_ _", ctx),
        vec![MdBlock::Paragraph(vec![MdSpan::Text("_ _".into())])]
    );
    assert_ne!(parse_markdown("- * -", ctx), vec![MdBlock::Rule]);

    for marker in ['-', '*', '_'] {
        for sep in ["", " ", "  ", "\t"] {
            for count in 1..=6 {
                let line = std::iter::repeat_n(marker.to_string(), count)
                    .collect::<Vec<_>>()
                    .join(sep);
                let blocks = parse_markdown(&line, ctx);
                let is_rule_block = blocks == vec![MdBlock::Rule];
                assert_eq!(
                    is_rule_block,
                    count >= 3,
                    "line {line:?} (count={count}) rule classification mismatch: {blocks:?}"
                );
            }
        }
    }
    assert_bug_50_list_followed_by_rule(ctx);
}

fn md_has_any_link(doc: &str, ctx: &MdContext) -> bool {
    parse_markdown(doc, ctx).into_iter().any(|block| {
        let spans = match block {
            MdBlock::Paragraph(s) | MdBlock::Blockquote(s) | MdBlock::Heading { spans: s, .. } => s,
            MdBlock::List { items, .. } => items.into_iter().flat_map(|i| i.spans).collect(),
            MdBlock::Table { headers, rows } => headers
                .into_iter()
                .chain(rows.into_iter().flatten())
                .flatten()
                .collect(),
            MdBlock::CodeBlock { .. } | MdBlock::Rule => Vec::new(),
        };
        spans.iter().any(|s| matches!(s, MdSpan::Link { .. }))
    })
}

fn assert_bug_50_unsafe_url_chars(ctx: &MdContext) {
    let mut unsafe_chars: Vec<char> = (0x00u8..=0x20u8)
        .chain(0x7fu8..=0x9fu8)
        .map(char::from)
        .collect();
    unsafe_chars.extend([
        '\\', '\u{00a0}', '\u{2000}', '\u{3000}', '\u{2028}', '\u{2029}',
    ]);

    for ch in unsafe_chars {
        for url in [
            format!("https://example.com/a{ch}b"),
            format!("http://example.com/a{ch}b"),
            format!("mailto:user@example.com?s=a{ch}b"),
            format!("guide{ch}name.md"),
        ] {
            let doc = format!("[bad]({url})");
            assert!(
                !md_has_any_link(&doc, ctx),
                "URL with unsafe char U+{:04X} must be rejected: {doc:?}",
                u32::from(ch)
            );
        }
        if ch != ' ' && ch != '\t' {
            for doc in [
                format!("[bad]({ch}https://example.com)"),
                format!("[bad](https://example.com{ch})"),
            ] {
                assert!(
                    !parse_inlines(&doc, ctx)
                        .iter()
                        .any(|s| matches!(s, MdSpan::Link { .. })),
                    "unsafe char U+{:04X} must not be trimmed away in parse_inlines: {doc:?}",
                    u32::from(ch)
                );
                assert!(
                    !md_has_any_link(&doc, ctx),
                    "unsafe char U+{:04X} must not be trimmed away: {doc:?}",
                    u32::from(ch)
                );
            }
        }
    }
}

fn assert_bug_50_safe_url_validation(ctx: &MdContext) {
    // 3. URLs containing control chars, whitespace, backslashes, or exceeding 2048 bytes are rejected.
    for counterexample in [
        "[bad](https://example.com/a b)",
        "[bad](https://example.com/a\\b)",
        "[bad](https://example.com/a\u{0000}b)",
        "[bad](\nhttps://example.com)",
        "[bad](https://example.com\n)",
        "[bad](https://example.com\r\n)",
        "[bad](\r\nhttps://example.com)",
        "> [bad](\n> https://example.com)",
        "> [bad](https://example.com\r\n> )",
    ] {
        assert!(
            !md_has_any_link(counterexample, ctx),
            "counterexample must stay unlinked: {counterexample:?}"
        );
    }

    assert_bug_50_unsafe_url_chars(ctx);

    let oversized = format!("[too-long](https://example.com/{})", "a".repeat(2048));
    assert!(!md_has_any_link(&oversized, ctx));

    // Safe URLs (including surrounding ASCII spaces/tabs inside parens) remain clickable.
    assert_eq!(
        parse_markdown("[ok]( https://example.com/path?q=1#frag )", ctx),
        vec![MdBlock::Paragraph(vec![MdSpan::Link {
            label: "ok".into(),
            target: MdLinkTarget::External("https://example.com/path?q=1#frag".into()),
        }])]
    );
    assert_eq!(
        parse_markdown("[mail](mailto:dev@example.com)", ctx),
        vec![MdBlock::Paragraph(vec![MdSpan::Link {
            label: "mail".into(),
            target: MdLinkTarget::External("mailto:dev@example.com".into()),
        }])]
    );
    assert_eq!(
        parse_markdown("[rel](guide.md#L12)", ctx),
        vec![MdBlock::Paragraph(vec![MdSpan::Link {
            label: "rel".into(),
            target: blob_target("demo", "main", "docs/guide.md", Some(12)),
        }])]
    );
}

fn assert_bug_50_link_edge_cases(ctx: &MdContext) {
    assert_eq!(
        parse_markdown(
            "[unclosed [a](https://example.com\\) [ok](https://example.com)",
            ctx
        ),
        vec![MdBlock::Paragraph(vec![
            MdSpan::Text("[unclosed [a](https://example.com\\) ".into()),
            MdSpan::Link {
                label: "ok".into(),
                target: MdLinkTarget::External("https://example.com".into()),
            },
        ])]
    );
    assert_eq!(
        parse_markdown(
            "[outer [inner](https://example.com)](javascript:alert(1))",
            ctx
        ),
        vec![MdBlock::Paragraph(vec![
            MdSpan::Text("[outer ".into()),
            MdSpan::Link {
                label: "inner".into(),
                target: MdLinkTarget::External("https://example.com".into()),
            },
            MdSpan::Text("](javascript:alert(1))".into()),
        ])]
    );
    assert_eq!(
        parse_markdown("[outer [inner](https://a.example)](https://b.example)", ctx),
        vec![MdBlock::Paragraph(vec![MdSpan::Link {
            label: "outer [inner](https://a.example)".into(),
            target: MdLinkTarget::External("https://b.example".into()),
        }])]
    );
    assert_eq!(
        parse_markdown("[](HTTPS://EXAMPLE.COM)", ctx),
        vec![MdBlock::Paragraph(vec![MdSpan::Link {
            label: "HTTPS://EXAMPLE.COM".into(),
            target: MdLinkTarget::External("HTTPS://EXAMPLE.COM".into()),
        }])]
    );
}

fn assert_bug_50_code_span_link_labels(ctx: &MdContext) {
    for (doc, expected_label) in [
        ("[use `[` here](https://example.com)", "use `[` here"),
        ("[use `]` here](https://example.com)", "use `]` here"),
        (
            "[use `[` and `]` here](https://example.com)",
            "use `[` and `]` here",
        ),
        (
            "[use `` `]` `` here](https://example.com)",
            "use `` `]` `` here",
        ),
        ("[use ``]`` here](https://example.com)", "use ``]`` here"),
        (
            "[use `](https://evil.com)` here](https://example.com)",
            "use `](https://evil.com)` here",
        ),
        ("[use `\\` here](https://example.com)", "use `\\` here"),
        ("[a `unclosed](https://example.com)", "a `unclosed"),
        ("[a `` b](https://example.com)", "a `` b"),
        ("[a \\` [b]](https://example.com)", "a \\` [b]"),
    ] {
        assert_eq!(
            parse_markdown(doc, ctx),
            vec![MdBlock::Paragraph(vec![MdSpan::Link {
                label: expected_label.into(),
                target: MdLinkTarget::External("https://example.com".into()),
            }])],
            "code span inside link label must not break link parsing: {doc:?}"
        );
    }
    assert_eq!(
        parse_markdown("`[a` [use `]` here](https://example.com)", ctx),
        vec![MdBlock::Paragraph(vec![
            MdSpan::Code("[a".into()),
            MdSpan::Text(" ".into()),
            MdSpan::Link {
                label: "use `]` here".into(),
                target: MdLinkTarget::External("https://example.com".into()),
            },
        ])]
    );
    assert_eq!(
        parse_markdown(
            "[a](https://example.com/a`b) [use `]` here](https://ok.org)",
            ctx
        ),
        vec![MdBlock::Paragraph(vec![
            MdSpan::Link {
                label: "a".into(),
                target: MdLinkTarget::External("https://example.com/a`b".into()),
            },
            MdSpan::Text(" ".into()),
            MdSpan::Link {
                label: "use `]` here".into(),
                target: MdLinkTarget::External("https://ok.org".into()),
            },
        ])]
    );
    assert!(!md_has_any_link("[a `b\nc` d](https://example.com)", ctx));
}

fn assert_single_ok_link(doc: &str, ctx: &MdContext, default_ctx: &MdContext) {
    let label = doc
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix("](https://ok.org)"))
        .unwrap_or("");
    assert!(!label.is_empty(), "bad fixture: {doc:?}");
    let expected = vec![MdBlock::Paragraph(vec![MdSpan::Link {
        label: label.into(),
        target: MdLinkTarget::External("https://ok.org".into()),
    }])];
    assert_eq!(parse_markdown(doc, ctx), expected, "case: {doc:?}");
    assert_eq!(parse_markdown(doc, default_ctx), expected, "case: {doc:?}");
}

fn assert_bug_50_escaped_backtick_code_spans(ctx: &MdContext) {
    let default_ctx = MdContext::default();
    for doc in [
        "[use \\``](https://wrong.example)` here](https://ok.org)",
        "[use \\``] (abc)` here](https://ok.org)",
        "[use \\` `](https://wrong.example)` here](https://ok.org)",
        "[use \\```](https://wrong.example)`` here](https://ok.org)",
        "[use \\\\``](https://wrong.example)`` here](https://ok.org)",
        "[use \\\\\\``](https://wrong.example)` here](https://ok.org)",
        "[use `](https://wrong.example)\\` here](https://ok.org)",
        "[use ``](https://wrong.example) \\`` here](https://ok.org)",
        "[use \\``](https://wrong.example)\\` here](https://ok.org)",
        "[use `](https://wrong.example)\\`` ` here](https://ok.org)",
    ] {
        assert_single_ok_link(doc, ctx, &default_ctx);
    }
    assert_eq!(
        parse_markdown(
            "[use \\``](https://wrong.example)\n` here](https://ok.org)",
            ctx
        ),
        vec![MdBlock::Paragraph(vec![
            MdSpan::Link {
                label: "use \\``".into(),
                target: MdLinkTarget::External("https://wrong.example".into()),
            },
            MdSpan::Text("\n` here](https://ok.org)".into()),
        ])]
    );
    assert_eq!(
        parse_markdown("[use \\``](https://ok.org)\\`` tail", ctx),
        vec![MdBlock::Paragraph(vec![
            MdSpan::Link {
                label: "use \\``".into(),
                target: MdLinkTarget::External("https://ok.org".into()),
            },
            MdSpan::Text("\\`` tail".into()),
        ])]
    );
    assert_eq!(
        parse_markdown("[use `](https://evil.com/a[b)` here](https://ok.org)", ctx),
        vec![MdBlock::Paragraph(vec![MdSpan::Link {
            label: "use `](https://evil.com/a[b)` here".into(),
            target: MdLinkTarget::External("https://ok.org".into()),
        }])]
    );
}

const BUG_50_CODE_SPAN_BALANCED_BRACKET_CASES: &[&str] = &[
    "[use `](https://evil.com)` [v2]](https://ok.org)",
    "[use `](https://evil.com)` [a [b]] [c]](https://ok.org)",
    "[use `](https://evil.com)` \\[v2\\]](https://ok.org)",
    "[use `](https://evil.com)` and `]` here](https://ok.org)",
    "[use `](https://evil.com)` and `[` here](https://ok.org)",
    "[use `](https://evil.com)` and `[` and `]` here](https://ok.org)",
    "[use `](https://evil.com)` and `[[` here](https://ok.org)",
    "[use `](https://evil.com)` and `][` here](https://ok.org)",
    "[use `](https://evil.com)` and `` `[` `` here](https://ok.org)",
    "[use `](https://evil.com)` [a `[` b]](https://ok.org)",
    "[use `](https://evil.com)` [` [`]](https://ok.org)",
    "[use `](https://evil.com)`と`[`ここ](https://ok.org)",
    "[use ``](https://evil.com)`` and ``[` `` here](https://ok.org)",
    "[use \\``](https://evil.com)` and \\``[` here](https://ok.org)",
    "[use `](https://evil.com) [v2]` here](https://ok.org)",
    "[use `](https://evil.com) [v2]` and `[` here](https://ok.org)",
    "[use `][` here](https://ok.org)",
    "[use `] [` here](https://ok.org)",
    "[use ``][`` here](https://ok.org)",
    "[use \\``][` here](https://ok.org)",
    "[use `][` and `[` here](https://ok.org)",
    "[use `](https://evil.com)` and `](https://evil2.com)` [v2]](https://ok.org)",
    "[use `](https://evil.com)` [inner](https://x/])](https://ok.org)",
    "[use `[x]](https://evil.com)` [v2]](https://ok.org)",
    "[use ``](https://evil.com)`` [v2]](https://ok.org)",
    "[use \\``](https://evil.com)` [v2]](https://ok.org)",
    "[日本語 `](https://evil.com)` [注釈]](https://ok.org)",
];

fn assert_bug_50_code_span_balanced_bracket_labels(ctx: &MdContext) {
    let default_ctx = MdContext::default();
    for &doc in BUG_50_CODE_SPAN_BALANCED_BRACKET_CASES {
        assert_single_ok_link(doc, ctx, &default_ctx);
    }
    for (doc, label) in [
        ("[use `](evil.md)` [v2]](ok.md)", "use `](evil.md)` [v2]"),
        (
            "[use `](evil.md)` and `[` here](ok.md)",
            "use `](evil.md)` and `[` here",
        ),
        ("[use `][` here](ok.md)", "use `][` here"),
    ] {
        assert_eq!(
            parse_markdown(doc, ctx),
            vec![MdBlock::Paragraph(vec![MdSpan::Link {
                label: label.into(),
                target: blob_target("demo", "main", "docs/ok.md", None),
            }])],
            "case: {doc:?}"
        );
    }
    assert_bug_50_code_span_inline_bracket_neighbors(ctx);
}

fn assert_bug_50_code_span_inline_bracket_neighbors(ctx: &MdContext) {
    for (doc, label) in [
        (
            "[outer [use `](https://evil.com)` [v2]](https://ok.org)](javascript:alert(1))",
            "use `](https://evil.com)` [v2]",
        ),
        (
            "[outer [use `](https://evil.com)` and `[` here](https://ok.org)](javascript:alert(1))",
            "use `](https://evil.com)` and `[` here",
        ),
        (
            "[outer [use `][` here](https://ok.org)](javascript:alert(1))",
            "use `][` here",
        ),
    ] {
        assert_eq!(
            parse_markdown(doc, ctx),
            vec![MdBlock::Paragraph(vec![
                MdSpan::Text("[outer ".into()),
                MdSpan::Link {
                    label: label.into(),
                    target: MdLinkTarget::External("https://ok.org".into()),
                },
                MdSpan::Text("](javascript:alert(1))".into()),
            ])],
            "case: {doc:?}"
        );
    }
    assert_bug_50_code_span_malformed_outer_destinations(ctx);
    assert_bug_50_code_span_literal_backtick_guards(ctx);
}

fn assert_bug_50_code_span_malformed_outer_destinations(ctx: &MdContext) {
    let default_ctx = MdContext::default();
    for (doc, tail) in [
        (
            "[use `](https://evil.com)` here](https://ok.org/a(b)",
            " here](https://ok.org/a(b)",
        ),
        (
            "[use `](https://evil.com)` here](https://ok.org/a\nb)",
            " here](https://ok.org/a\nb)",
        ),
        (
            "[use `](https://evil.com)` here](https://ok.org",
            " here](https://ok.org",
        ),
        (
            "[use `](https://evil.com)` here](https://ok.org/a b)",
            " here](https://ok.org/a b)",
        ),
        (
            "[use `](https://evil.com)` here](javascript:alert(1))",
            " here](javascript:alert(1))",
        ),
        ("[use `](https://evil.com)` here]", " here]"),
        ("[use `](https://evil.com)` here", " here"),
        (
            "[use `](https://evil.com)` here\n](https://ok.org)",
            " here\n](https://ok.org)",
        ),
    ] {
        let expected = vec![MdBlock::Paragraph(vec![
            MdSpan::Text("[use ".into()),
            MdSpan::Code("](https://evil.com)".into()),
            MdSpan::Text(tail.into()),
        ])];
        assert_eq!(parse_markdown(doc, ctx), expected, "case: {doc:?}");
        assert_eq!(parse_markdown(doc, &default_ctx), expected, "case: {doc:?}");
    }
    for doc in [
        "[use `](https://evil.com)` and `[` here](javascript:alert(1))",
        "[use `](https://evil.com)` and `[` here](https://ok.org/a(b)",
        "[use `](https://evil.com)` and `[` here](https://ok.org/a\nb)",
        "[use `](https://evil.com) `here](https://ok.org/a(b)",
        "[use `](https://evil.com) `here](javascript:alert(1))",
        "[use `](evil.md)` here](https://ok.org/a(b)",
        "[use `](evil.md)` here](https://ok.org/a\nb)",
        "[use ``](https://evil.com)`` here](https://ok.org/a(b)",
        "[use ``](https://evil.com)`` here](https://ok.org/a\nb)",
    ] {
        assert!(
            !md_has_any_link(doc, ctx),
            "inline-code destination must not become clickable under malformed outer link: {doc:?}"
        );
    }
    assert_bug_50_code_span_malformed_outer_neighbors(ctx);
    assert_bug_50_code_span_suffix_fallbacks(ctx);
    assert_bug_50_greedy_bracket_boundary_guards(ctx);
}

fn assert_bug_50_code_span_suffix_fallbacks(ctx: &MdContext) {
    let default_ctx = MdContext::default();
    for (doc, code, tail) in [
        (
            "[use `](https://evil.com)` here",
            "](https://evil.com)",
            " here",
        ),
        (
            "[use `](https://evil.com) suffix` here",
            "](https://evil.com) suffix",
            " here",
        ),
        (
            "[use `](https://evil.com) ` here",
            "](https://evil.com) ",
            " here",
        ),
        (
            "[use `](https://evil.com) [v2]` here",
            "](https://evil.com) [v2]",
            " here",
        ),
        (
            "[use `](https://evil.com) suffix` here\n](https://ok.org)",
            "](https://evil.com) suffix",
            " here\n](https://ok.org)",
        ),
    ] {
        let expected = vec![MdBlock::Paragraph(vec![
            MdSpan::Text("[use ".into()),
            MdSpan::Code(code.into()),
            MdSpan::Text(tail.into()),
        ])];
        assert_eq!(parse_markdown(doc, ctx), expected, "case: {doc:?}");
        assert_eq!(parse_markdown(doc, &default_ctx), expected, "case: {doc:?}");
    }
    assert_bug_50_code_span_suffix_neighbors(ctx);
}

fn assert_bug_50_code_span_suffix_neighbors(ctx: &MdContext) {
    let docs_link = MdSpan::Link {
        label: "docs".into(),
        target: MdLinkTarget::External("https://ok.org".into()),
    };
    for (doc, code) in [
        (
            "[use `](https://evil.com)` here [docs](https://ok.org)",
            "](https://evil.com)",
        ),
        (
            "[use `](https://evil.com) suffix` here [docs](https://ok.org)",
            "](https://evil.com) suffix",
        ),
    ] {
        assert_eq!(
            parse_markdown(doc, ctx),
            vec![MdBlock::Paragraph(vec![
                MdSpan::Text("[use ".into()),
                MdSpan::Code(code.into()),
                MdSpan::Text(" here ".into()),
                docs_link.clone(),
            ])],
            "case: {doc:?}"
        );
    }
    assert_eq!(
        parse_markdown("[use `](https://evil.com) suffix` here `code`", ctx),
        vec![MdBlock::Paragraph(vec![
            MdSpan::Text("[use ".into()),
            MdSpan::Code("](https://evil.com) suffix".into()),
            MdSpan::Text(" here ".into()),
            MdSpan::Code("code".into()),
        ])]
    );
    assert_eq!(
        parse_markdown(
            "[use `](https://evil.com) suffix` here](https://ok.org)",
            ctx
        ),
        vec![MdBlock::Paragraph(vec![MdSpan::Link {
            label: "use `](https://evil.com) suffix` here".into(),
            target: MdLinkTarget::External("https://ok.org".into()),
        }])]
    );
    for doc in [
        "[use `](evil.md) suffix` here",
        "[use ``](https://evil.com) suffix`` here",
    ] {
        assert!(!md_has_any_link(doc, ctx), "case: {doc:?}");
    }
    assert_bug_50_code_span_punctuation_neighbors(ctx);
}

fn assert_bug_50_code_span_punctuation_neighbors(ctx: &MdContext) {
    let default_ctx = MdContext::default();
    for (doc, code, mid, tail) in [
        (
            "[use `](https://evil.com) suffix`. See `example`.",
            "](https://evil.com) suffix",
            ". See ",
            Some("."),
        ),
        (
            "[use `](https://evil.com)`. See `example`.",
            "](https://evil.com)",
            ". See ",
            Some("."),
        ),
        (
            "[use `](https://evil.com)`! `example`",
            "](https://evil.com)",
            "! ",
            None,
        ),
        (
            "[use `](https://evil.com)`. See `example`.](javascript:x)",
            "](https://evil.com)",
            ". See ",
            Some(".](javascript:x)"),
        ),
    ] {
        let mut spans = vec![
            MdSpan::Text("[use ".into()),
            MdSpan::Code(code.into()),
            MdSpan::Text(mid.into()),
            MdSpan::Code("example".into()),
        ];
        if let Some(t) = tail {
            spans.push(MdSpan::Text(t.into()));
        }
        let expected = vec![MdBlock::Paragraph(spans)];
        assert_eq!(parse_markdown(doc, ctx), expected, "case: {doc:?}");
        assert_eq!(parse_markdown(doc, &default_ctx), expected, "case: {doc:?}");
    }
    assert_bug_50_code_span_punctuation_links(ctx);
}

fn assert_bug_50_code_span_punctuation_links(ctx: &MdContext) {
    assert_eq!(
        parse_markdown(
            "[use `](https://evil.com) suffix`. See `example`.](https://ok.org)",
            ctx
        ),
        vec![MdBlock::Paragraph(vec![MdSpan::Link {
            label: "use `](https://evil.com) suffix`. See `example`.".into(),
            target: MdLinkTarget::External("https://ok.org".into()),
        }])]
    );
    assert_eq!(
        parse_markdown(
            "[use `](https://evil.com) suffix` here. [Press `](https://two.example)",
            ctx
        ),
        vec![MdBlock::Paragraph(vec![
            MdSpan::Text("[use ".into()),
            MdSpan::Code("](https://evil.com) suffix".into()),
            MdSpan::Text(" here. ".into()),
            MdSpan::Link {
                label: "Press `".into(),
                target: MdLinkTarget::External("https://two.example".into()),
            },
        ])]
    );
    for doc in [
        "[use `](evil.md) suffix`. See `example`.",
        "[use `](https://evil.com) suffix`. See `a` and `b`.",
    ] {
        assert!(!md_has_any_link(doc, ctx), "case: {doc:?}");
    }
}

fn assert_bug_50_greedy_bracket_boundary_guards(ctx: &MdContext) {
    let default_ctx = MdContext::default();
    let expected = vec![MdBlock::Paragraph(vec![
        MdSpan::Text("[tag ".into()),
        MdSpan::Code("] see [Press ".into()),
        MdSpan::Text("](https://ok.org)".into()),
    ])];
    let repro = "[tag `] see [Press `](https://ok.org)";
    assert_eq!(parse_markdown(repro, ctx), expected);
    assert_eq!(parse_markdown(repro, &default_ctx), expected);

    assert_eq!(
        parse_markdown(
            "[tag `] see [Press `](https://ok.org) [docs](https://two.example)",
            ctx
        ),
        vec![MdBlock::Paragraph(vec![
            MdSpan::Text("[tag ".into()),
            MdSpan::Code("] see [Press ".into()),
            MdSpan::Text("](https://ok.org) ".into()),
            MdSpan::Link {
                label: "docs".into(),
                target: MdLinkTarget::External("https://two.example".into()),
            },
        ])]
    );
    for doc in [
        "[tag `] [Press `](https://ok.org)",
        "[tag `][Press `](https://ok.org)",
        "[tag `](unclosed [Press `](https://ok.org)",
        "[tag `](javascript:a [Press `](https://ok.org))",
        "[tag `] see [Press ` [x]](https://ok.org)",
        "[tag `] see [use `code` here](https://ok.org)",
        "[tag `] see `code` [Press `](https://ok.org)",
        "[tag `] see [Press `](ok.md)",
    ] {
        assert!(
            !md_has_any_link(doc, ctx),
            "literal backticks must not greedily bridge bracket boundary: {doc:?}"
        );
    }
}

fn assert_bug_50_code_span_malformed_outer_neighbors(ctx: &MdContext) {
    let docs_link = MdSpan::Link {
        label: "docs".into(),
        target: MdLinkTarget::External("https://ok.org".into()),
    };
    for (doc, prefix, mid) in [
        (
            "[use `](https://evil.com)` here](https://ok.org/a(b) [docs](https://ok.org)",
            "[use ",
            " here](https://ok.org/a(b) ",
        ),
        (
            "[use `](https://evil.com)` here](https://ok.org/a\nb) [docs](https://ok.org)",
            "[use ",
            " here](https://ok.org/a\nb) ",
        ),
        (
            "[example `](https://evil.com)` here] is text [docs](https://ok.org)",
            "[example ",
            " here] is text ",
        ),
    ] {
        assert_eq!(
            parse_markdown(doc, ctx),
            vec![MdBlock::Paragraph(vec![
                MdSpan::Text(prefix.into()),
                MdSpan::Code("](https://evil.com)".into()),
                MdSpan::Text(mid.into()),
                docs_link.clone(),
            ])],
            "case: {doc:?}"
        );
    }
    assert_eq!(
        parse_markdown("[use `](https://evil.com)` here](https://ok.org/a(b))", ctx),
        vec![MdBlock::Paragraph(vec![MdSpan::Link {
            label: "use `](https://evil.com)` here".into(),
            target: MdLinkTarget::External("https://ok.org/a(b)".into()),
        }])]
    );
    assert_bug_50_code_span_literal_backtick_neighbors(ctx, docs_link);
}

fn assert_bug_50_code_span_literal_backtick_neighbors(ctx: &MdContext, docs_link: MdSpan) {
    let one = MdSpan::Link {
        label: "Press `".into(),
        target: MdLinkTarget::External("https://one.example".into()),
    };
    assert_eq!(
        parse_markdown(
            "[Press `](https://one.example) (`]`) [docs](https://ok.org)",
            ctx
        ),
        vec![MdBlock::Paragraph(vec![
            one.clone(),
            MdSpan::Text(" (".into()),
            MdSpan::Code("]".into()),
            MdSpan::Text(") ".into()),
            docs_link,
        ])]
    );
    assert_eq!(
        parse_markdown("[Press `](https://one.example)`code`", ctx),
        vec![MdBlock::Paragraph(vec![
            one.clone(),
            MdSpan::Code("code".into()),
        ])]
    );
    assert_eq!(
        parse_markdown("[Press `](https://one.example) `](javascript:x)`", ctx),
        vec![MdBlock::Paragraph(vec![
            one,
            MdSpan::Text(" ".into()),
            MdSpan::Code("](javascript:x)".into()),
        ])]
    );
}

fn assert_bug_50_code_span_literal_backtick_guards(ctx: &MdContext) {
    let one = MdSpan::Link {
        label: "Press `".into(),
        target: MdLinkTarget::External("https://one.example".into()),
    };
    let two = MdSpan::Link {
        label: "Press `".into(),
        target: MdLinkTarget::External("https://two.example".into()),
    };
    assert_eq!(
        parse_markdown(
            "[Press `](https://one.example) `code`[Press `](https://two.example)",
            ctx
        ),
        vec![MdBlock::Paragraph(vec![
            one.clone(),
            MdSpan::Text(" ".into()),
            MdSpan::Code("code".into()),
            two.clone(),
        ])]
    );
    assert_eq!(
        parse_markdown(
            "[Press `](https://one.example) `a` `b` [Press `](https://two.example)",
            ctx
        ),
        vec![MdBlock::Paragraph(vec![
            one.clone(),
            MdSpan::Text(" ".into()),
            MdSpan::Code("a".into()),
            MdSpan::Text(" ".into()),
            MdSpan::Code("b".into()),
            MdSpan::Text(" ".into()),
            two.clone(),
        ])]
    );
    assert_eq!(
        parse_markdown(
            "[Press `](https://one.example) [mid](https://mid.example/a`b)",
            ctx
        ),
        vec![MdBlock::Paragraph(vec![
            one.clone(),
            MdSpan::Text(" ".into()),
            MdSpan::Link {
                label: "mid".into(),
                target: MdLinkTarget::External("https://mid.example/a`b".into()),
            },
        ])]
    );
    assert_bug_50_spaced_code_span_link_boundaries(ctx, &one, &two);
}

fn assert_bug_50_spaced_code_span_link_boundaries(ctx: &MdContext, one: &MdSpan, two: &MdSpan) {
    let default_ctx = MdContext::default();
    for (doc, code) in [
        (
            "[Press `](https://one.example) ` code ` [Press `](https://two.example)",
            " code ",
        ),
        (
            "[Press `](https://one.example) `code ` [Press `](https://two.example)",
            "code ",
        ),
        (
            "[Press `](https://one.example) ` code` [Press `](https://two.example)",
            " code",
        ),
        (
            "[Press `](https://one.example) ` ` [Press `](https://two.example)",
            " ",
        ),
    ] {
        let expected = vec![MdBlock::Paragraph(vec![
            one.clone(),
            MdSpan::Text(" ".into()),
            MdSpan::Code(code.into()),
            MdSpan::Text(" ".into()),
            two.clone(),
        ])];
        assert_eq!(parse_markdown(doc, ctx), expected, "case: {doc:?}");
        assert_eq!(parse_markdown(doc, &default_ctx), expected, "case: {doc:?}");
    }
    assert_bug_50_spaced_code_span_link_variants(ctx, one, two);
}

fn assert_bug_50_spaced_code_span_link_variants(ctx: &MdContext, one: &MdSpan, two: &MdSpan) {
    assert_eq!(
        parse_markdown(
            "[Press `](https://one.example)`code` [Press `](https://two.example)",
            ctx
        ),
        vec![MdBlock::Paragraph(vec![
            one.clone(),
            MdSpan::Code("code".into()),
            MdSpan::Text(" ".into()),
            two.clone(),
        ])]
    );
    assert_eq!(
        parse_markdown(
            "[Press `](https://one.example) ` code ` [docs](https://two.example)",
            ctx
        ),
        vec![MdBlock::Paragraph(vec![
            one.clone(),
            MdSpan::Text(" ".into()),
            MdSpan::Code(" code ".into()),
            MdSpan::Text(" ".into()),
            MdSpan::Link {
                label: "docs".into(),
                target: MdLinkTarget::External("https://two.example".into()),
            },
        ])]
    );
    assert_eq!(
        parse_markdown(
            "[Press `](https://one.example) ` code ` [`](https://two.example)",
            ctx
        ),
        vec![MdBlock::Paragraph(vec![
            one.clone(),
            MdSpan::Text(" ".into()),
            MdSpan::Code(" code ".into()),
            MdSpan::Text(" ".into()),
            MdSpan::Link {
                label: "`".into(),
                target: MdLinkTarget::External("https://two.example".into()),
            },
        ])]
    );
    assert!(!md_has_any_link(
        "[tag `] see ` code ` [Press `](https://ok.org)",
        ctx
    ));
}

const BUG_50_LITERAL_BACKTICK_LINK_BOUNDARY_CASES: &[(&str, &str, Option<&str>, &str)] = &[
    (
        "[Press `](https://one.example) [Press `](https://two.example)",
        "Press `",
        Some(" "),
        "Press `",
    ),
    (
        "[Press ` [x]](https://one.example) [Press `](https://two.example)",
        "Press ` [x]",
        Some(" "),
        "Press `",
    ),
    (
        "[Press ` [x]](https://one.example)[Press `](https://two.example)",
        "Press ` [x]",
        None,
        "Press `",
    ),
    (
        "[Press ` [a [b]]](https://one.example) [Press ` [y]](https://two.example)",
        "Press ` [a [b]]",
        Some(" "),
        "Press ` [y]",
    ),
    (
        "[Press ` \\[x\\]](https://one.example) [Press `](https://two.example)",
        "Press ` \\[x\\]",
        Some(" "),
        "Press `",
    ),
    (
        "[Press ` [inner](https://x/])](https://one.example) [Press `](https://two.example)",
        "Press ` [inner](https://x/])",
        Some(" "),
        "Press `",
    ),
    (
        "[Press `` [x]](https://one.example) [Press ``](https://two.example)",
        "Press `` [x]",
        Some(" "),
        "Press ``",
    ),
    (
        "[use \\`` [x]](https://one.example) [Press `](https://two.example)",
        "use \\`` [x]",
        Some(" "),
        "Press `",
    ),
    (
        "[日本語 ` [注釈]](https://one.example) [日本語 `](https://two.example)",
        "日本語 ` [注釈]",
        Some(" "),
        "日本語 `",
    ),
    (
        "[Press `](https://one.example)[Press `](https://two.example)",
        "Press `",
        None,
        "Press `",
    ),
    (
        "[`](https://one.example)[`](https://two.example)",
        "`",
        None,
        "`",
    ),
    (
        "[Press ``](https://one.example) [Press ``](https://two.example)",
        "Press ``",
        Some(" "),
        "Press ``",
    ),
    (
        "[use \\``](https://one.example) [Press `](https://two.example)",
        "use \\``",
        Some(" "),
        "Press `",
    ),
    (
        "[use \\\\``](https://one.example) [use \\\\``](https://two.example)",
        "use \\\\``",
        Some(" "),
        "use \\\\``",
    ),
    (
        "[日本語 `](https://one.example) [日本語 `](https://two.example)",
        "日本語 `",
        Some(" "),
        "日本語 `",
    ),
    (
        "[Press `](https://one.example) [use `]` here](https://two.example)",
        "Press `",
        Some(" "),
        "use `]` here",
    ),
];

fn assert_bug_50_literal_backtick_link_boundaries(ctx: &MdContext) {
    let default_ctx = MdContext::default();
    for &(doc, first_label, sep, second_label) in BUG_50_LITERAL_BACKTICK_LINK_BOUNDARY_CASES {
        let mut spans = vec![MdSpan::Link {
            label: first_label.into(),
            target: MdLinkTarget::External("https://one.example".into()),
        }];
        if let Some(mid) = sep {
            spans.push(MdSpan::Text(mid.into()));
        }
        spans.push(MdSpan::Link {
            label: second_label.into(),
            target: MdLinkTarget::External("https://two.example".into()),
        });
        let expected = vec![MdBlock::Paragraph(spans)];
        assert_eq!(parse_markdown(doc, ctx), expected, "case: {doc:?}");
        assert_eq!(parse_markdown(doc, &default_ctx), expected, "case: {doc:?}");
    }
    assert_bug_50_literal_backtick_neighbors(ctx);
}

fn assert_bug_50_literal_backtick_neighbors(ctx: &MdContext) {
    let one = MdSpan::Link {
        label: "Press `".into(),
        target: MdLinkTarget::External("https://one.example".into()),
    };
    let two_docs = MdSpan::Link {
        label: "docs".into(),
        target: MdLinkTarget::External("https://two.example".into()),
    };
    let two_press = MdSpan::Link {
        label: "Press `".into(),
        target: MdLinkTarget::External("https://two.example".into()),
    };
    assert_eq!(
        parse_markdown(
            "[Press `](https://one.example)\n[docs](https://two.example) `code`",
            ctx
        ),
        vec![MdBlock::Paragraph(vec![
            one.clone(),
            MdSpan::Text("\n".into()),
            two_docs.clone(),
            MdSpan::Text(" ".into()),
            MdSpan::Code("code".into()),
        ])]
    );
    assert_eq!(
        parse_markdown("[Press `](https://one.example) `code`", ctx),
        vec![MdBlock::Paragraph(vec![
            one.clone(),
            MdSpan::Text(" ".into()),
            MdSpan::Code("code".into()),
        ])]
    );
    assert_eq!(
        parse_markdown(
            "[Press `](https://one.example) text `code` [Press `](https://two.example)",
            ctx
        ),
        vec![MdBlock::Paragraph(vec![
            one.clone(),
            MdSpan::Text(" text ".into()),
            MdSpan::Code("code".into()),
            MdSpan::Text(" ".into()),
            two_press,
        ])]
    );
    assert_eq!(
        parse_markdown(
            "[Press `](https://one.example) `]` [docs](https://two.example)",
            ctx
        ),
        vec![MdBlock::Paragraph(vec![
            one,
            MdSpan::Text(" ".into()),
            MdSpan::Code("]".into()),
            MdSpan::Text(" ".into()),
            two_docs,
        ])]
    );
    assert_bug_50_literal_backtick_nested_and_routes(ctx);
}

fn assert_bug_50_literal_backtick_nested_and_routes(ctx: &MdContext) {
    assert_eq!(
        parse_markdown("[Press `](one.md) [Press `](two.md)", ctx),
        vec![MdBlock::Paragraph(vec![
            MdSpan::Link {
                label: "Press `".into(),
                target: blob_target("demo", "main", "docs/one.md", None),
            },
            MdSpan::Text(" ".into()),
            MdSpan::Link {
                label: "Press `".into(),
                target: blob_target("demo", "main", "docs/two.md", None),
            },
        ])]
    );
    assert_eq!(
        parse_markdown("[a `b](https://one.example/c`d)", ctx),
        vec![MdBlock::Paragraph(vec![MdSpan::Link {
            label: "a `b".into(),
            target: MdLinkTarget::External("https://one.example/c`d".into()),
        }])]
    );
    assert_eq!(
        parse_markdown(
            "[outer [Press `](https://one.example) [Press `](https://two.example)](javascript:alert(1))",
            ctx
        ),
        vec![MdBlock::Paragraph(vec![
            MdSpan::Text("[outer ".into()),
            MdSpan::Link {
                label: "Press `".into(),
                target: MdLinkTarget::External("https://one.example".into()),
            },
            MdSpan::Text(" ".into()),
            MdSpan::Link {
                label: "Press `".into(),
                target: MdLinkTarget::External("https://two.example".into()),
            },
            MdSpan::Text("](javascript:alert(1))".into()),
        ])]
    );
    assert_eq!(
        parse_markdown(
            "[outer [Press `](https://one.example) [Press `](https://two.example)](https://three.example)",
            ctx
        ),
        vec![MdBlock::Paragraph(vec![MdSpan::Link {
            label: "outer [Press `](https://one.example) [Press `](https://two.example)".into(),
            target: MdLinkTarget::External("https://three.example".into()),
        }])]
    );
    assert!(!md_has_any_link(
        "[Press `](javascript:alert(1)) [Press `](https://two.example)",
        ctx
    ));
    assert_bug_50_balanced_bracket_backtick_neighbors(ctx);
}

fn assert_bug_50_balanced_bracket_backtick_neighbors(ctx: &MdContext) {
    let one = MdSpan::Link {
        label: "Press ` [x]".into(),
        target: MdLinkTarget::External("https://one.example".into()),
    };
    let two = MdSpan::Link {
        label: "Press `".into(),
        target: MdLinkTarget::External("https://two.example".into()),
    };
    assert_eq!(
        parse_markdown("[Press ` [x]](one.md) [Press `](two.md)", ctx),
        vec![MdBlock::Paragraph(vec![
            MdSpan::Link {
                label: "Press ` [x]".into(),
                target: blob_target("demo", "main", "docs/one.md", None),
            },
            MdSpan::Text(" ".into()),
            MdSpan::Link {
                label: "Press `".into(),
                target: blob_target("demo", "main", "docs/two.md", None),
            },
        ])]
    );
    assert_eq!(
        parse_markdown("[Press ` [x]](https://one.example) `code`", ctx),
        vec![MdBlock::Paragraph(vec![
            one.clone(),
            MdSpan::Text(" ".into()),
            MdSpan::Code("code".into()),
        ])]
    );
    assert_eq!(
        parse_markdown(
            "[Press ` [x]](https://one.example) text `code` [Press `](https://two.example)",
            ctx
        ),
        vec![MdBlock::Paragraph(vec![
            one.clone(),
            MdSpan::Text(" text ".into()),
            MdSpan::Code("code".into()),
            MdSpan::Text(" ".into()),
            two.clone(),
        ])]
    );
    assert_eq!(
        parse_markdown(
            "[Press ` [x]](https://one.example) `]` [docs](https://two.example)",
            ctx
        ),
        vec![MdBlock::Paragraph(vec![
            one.clone(),
            MdSpan::Text(" ".into()),
            MdSpan::Code("]".into()),
            MdSpan::Text(" ".into()),
            MdSpan::Link {
                label: "docs".into(),
                target: MdLinkTarget::External("https://two.example".into()),
            },
        ])]
    );
    assert_bug_50_balanced_bracket_backtick_nested(ctx, one, two);
}

fn assert_bug_50_balanced_bracket_backtick_nested(ctx: &MdContext, one: MdSpan, two: MdSpan) {
    assert_eq!(
        parse_markdown("[a `b [x]](https://one.example/c`d)", ctx),
        vec![MdBlock::Paragraph(vec![MdSpan::Link {
            label: "a `b [x]".into(),
            target: MdLinkTarget::External("https://one.example/c`d".into()),
        }])]
    );
    assert_eq!(
        parse_markdown(
            "[outer [Press ` [x]](https://one.example) [Press `](https://two.example)](javascript:alert(1))",
            ctx
        ),
        vec![MdBlock::Paragraph(vec![
            MdSpan::Text("[outer ".into()),
            one,
            MdSpan::Text(" ".into()),
            two,
            MdSpan::Text("](javascript:alert(1))".into()),
        ])]
    );
    assert_eq!(
        parse_markdown(
            "[outer [Press ` [x]](https://one.example) [Press `](https://two.example)](https://three.example)",
            ctx
        ),
        vec![MdBlock::Paragraph(vec![MdSpan::Link {
            label: "outer [Press ` [x]](https://one.example) [Press `](https://two.example)".into(),
            target: MdLinkTarget::External("https://three.example".into()),
        }])]
    );
    assert!(!md_has_any_link(
        "[Press ` [x]](javascript:alert(1)) [Press `](https://two.example)",
        ctx
    ));
}

fn assert_bug_50_balanced_paren_urls(ctx: &MdContext) {
    // Balanced-paren destinations must be validated in full rather than truncated at the first `)`.
    let oversized = format!("[bad](https://example.com/a(b)c{})", "a".repeat(2048));
    for counterexample in [
        "[bad](https://example.com/a(b)c\\d)",
        "[bad](https://example.com/a(b) c)",
        "[bad](https://example.com/a(b)c\u{0000}d)",
        "[bad](https://example.com/a(b)",
        "[bad](https://example.com/a((b)c)",
        oversized.as_str(),
    ] {
        assert!(
            !md_has_any_link(counterexample, ctx),
            "invalid balanced-paren destination must stay unlinked: {counterexample:?}"
        );
    }
    for (doc, label, url) in [
        (
            "[wiki](https://en.wikipedia.org/wiki/Rust_(programming_language))",
            "wiki",
            "https://en.wikipedia.org/wiki/Rust_(programming_language)",
        ),
        (
            "[nested](https://example.com/a(b(c)d)e)",
            "nested",
            "https://example.com/a(b(c)d)e",
        ),
        (
            "[spaced]( https://en.wikipedia.org/wiki/Rust_(programming_language) )",
            "spaced",
            "https://en.wikipedia.org/wiki/Rust_(programming_language)",
        ),
    ] {
        assert_eq!(
            parse_markdown(doc, ctx),
            vec![MdBlock::Paragraph(vec![MdSpan::Link {
                label: label.into(),
                target: MdLinkTarget::External(url.into()),
            }])]
        );
    }
    assert_bug_50_balanced_paren_url_neighbors(ctx);
}

fn assert_bug_50_balanced_paren_url_neighbors(ctx: &MdContext) {
    assert_eq!(
        parse_markdown(
            "(see [wiki](https://en.wikipedia.org/wiki/Rust_(programming_language)))",
            ctx
        ),
        vec![MdBlock::Paragraph(vec![
            MdSpan::Text("(see ".into()),
            MdSpan::Link {
                label: "wiki".into(),
                target: MdLinkTarget::External(
                    "https://en.wikipedia.org/wiki/Rust_(programming_language)".into()
                ),
            },
            MdSpan::Text(")".into()),
        ])]
    );
    for (doc, prefix) in [
        (
            "[bad](https://example.com/a(b)c\\d) [ok](https://ok.org)",
            "[bad](https://example.com/a(b)c\\d) ",
        ),
        (
            "[bad](https://example.com/a(b) [ok](https://ok.org)",
            "[bad](https://example.com/a(b) ",
        ),
    ] {
        assert_eq!(
            parse_markdown(doc, ctx),
            vec![MdBlock::Paragraph(vec![
                MdSpan::Text(prefix.into()),
                MdSpan::Link {
                    label: "ok".into(),
                    target: MdLinkTarget::External("https://ok.org".into()),
                },
            ])]
        );
    }
    assert_eq!(
        parse_markdown("[rel](file_(1).md#L10)", ctx),
        vec![MdBlock::Paragraph(vec![MdSpan::Link {
            label: "rel".into(),
            target: blob_target("demo", "main", "docs/file_(1).md", Some(10)),
        }])]
    );
}

fn assert_bug_50_url_backtick_neighbors(ctx: &MdContext) {
    let default_ctx = MdContext::default();
    let expected_prefix_case = vec![MdBlock::Paragraph(vec![
        MdSpan::Text("[prefix ".into()),
        MdSpan::Link {
            label: "a".into(),
            target: MdLinkTarget::External("https://example.com/a`b".into()),
        },
        MdSpan::Text(" ".into()),
        MdSpan::Link {
            label: "docs".into(),
            target: MdLinkTarget::External("https://ok.org".into()),
        },
        MdSpan::Text(" ".into()),
        MdSpan::Code("code".into()),
    ])];
    let repro = "[prefix [a](https://example.com/a`b) [docs](https://ok.org) `code`";
    assert_eq!(parse_markdown(repro, ctx), expected_prefix_case);
    assert_eq!(parse_markdown(repro, &default_ctx), expected_prefix_case);

    for (doc, first_url) in [
        (
            "[a](https://x/[`b) [docs](https://ok.org) `code`",
            "https://x/[`b",
        ),
        (
            "[a](https://example.com/([b](javascript:x`y))) [docs](https://ok.org) `code`",
            "https://example.com/([b](javascript:x`y))",
        ),
    ] {
        assert_eq!(
            parse_markdown(doc, ctx),
            vec![MdBlock::Paragraph(vec![
                MdSpan::Link {
                    label: "a".into(),
                    target: MdLinkTarget::External(first_url.into()),
                },
                MdSpan::Text(" ".into()),
                MdSpan::Link {
                    label: "docs".into(),
                    target: MdLinkTarget::External("https://ok.org".into()),
                },
                MdSpan::Text(" ".into()),
                MdSpan::Code("code".into()),
            ])],
            "backtick inside valid URL must not suppress later link: {doc:?}"
        );
    }
    assert_bug_50_url_bracket_and_scheme_neighbors(ctx);
}

fn assert_bug_50_url_bracket_and_scheme_neighbors(ctx: &MdContext) {
    assert_eq!(
        parse_markdown("[a](https://x/[b) \\[docs](https://ok.org)", ctx),
        vec![MdBlock::Paragraph(vec![
            MdSpan::Link {
                label: "a".into(),
                target: MdLinkTarget::External("https://x/[b".into()),
            },
            MdSpan::Text(" \\".into()),
            MdSpan::Link {
                label: "docs".into(),
                target: MdLinkTarget::External("https://ok.org".into()),
            },
        ])]
    );
    assert_eq!(
        parse_markdown("[prefix [a](file`1.md) [docs](https://ok.org) `code`", ctx),
        vec![MdBlock::Paragraph(vec![
            MdSpan::Text("[prefix ".into()),
            MdSpan::Link {
                label: "a".into(),
                target: blob_target("demo", "main", "docs/file`1.md", None),
            },
            MdSpan::Text(" ".into()),
            MdSpan::Link {
                label: "docs".into(),
                target: MdLinkTarget::External("https://ok.org".into()),
            },
            MdSpan::Text(" ".into()),
            MdSpan::Code("code".into()),
        ])]
    );
    assert_eq!(
        parse_markdown("[outer [a](javascript:x`]`b)](https://ok.org)", ctx),
        vec![MdBlock::Paragraph(vec![MdSpan::Link {
            label: "outer [a](javascript:x`]`b)".into(),
            target: MdLinkTarget::External("https://ok.org".into()),
        }])]
    );
}

fn assert_bug_50_invalid_destination_code_spans(ctx: &MdContext) {
    let default_ctx = MdContext::default();
    for (doc, tail_prefix, code_inner) in [
        (
            "[bad](https://x/`foo bar`) [docs](https://ok.org) `code`",
            ") ",
            "foo bar",
        ),
        (
            "[bad](https://x/`foo bar` [docs](https://ok.org) `code`",
            " ",
            "foo bar",
        ),
        (
            "[bad](https://x/`a\\b`) [docs](https://ok.org) `code`",
            ") ",
            "a\\b",
        ),
        (
            "[bad](https://x/`a(b`) [docs](https://ok.org) `code`",
            ") ",
            "a(b",
        ),
    ] {
        let expected = vec![MdBlock::Paragraph(vec![
            MdSpan::Text("[bad](https://x/".into()),
            MdSpan::Code(code_inner.into()),
            MdSpan::Text(tail_prefix.into()),
            MdSpan::Link {
                label: "docs".into(),
                target: MdLinkTarget::External("https://ok.org".into()),
            },
            MdSpan::Text(" ".into()),
            MdSpan::Code("code".into()),
        ])];
        assert_eq!(parse_markdown(doc, ctx), expected, "case: {doc:?}");
        assert_eq!(parse_markdown(doc, &default_ctx), expected, "case: {doc:?}");
    }
    assert_eq!(
        parse_markdown(
            "[bad](https://x/`foo bar`) [use `]` here](https://ok.org)",
            ctx
        ),
        vec![MdBlock::Paragraph(vec![
            MdSpan::Text("[bad](https://x/".into()),
            MdSpan::Code("foo bar".into()),
            MdSpan::Text(") ".into()),
            MdSpan::Link {
                label: "use `]` here".into(),
                target: MdLinkTarget::External("https://ok.org".into()),
            },
        ])]
    );
}

fn assert_bug_50_destination_bracket_isolation(ctx: &MdContext) {
    let default_ctx = MdContext::default();
    for (doc, label, needs_ctx) in [
        (
            "[outer [inner](https://x/])](https://b.example)",
            "outer [inner](https://x/])",
            false,
        ),
        (
            "[outer [inner](https://x/[)](https://b.example)",
            "outer [inner](https://x/[)",
            false,
        ),
        (
            "[outer [inner](https://x/]])](https://b.example)",
            "outer [inner](https://x/]])",
            false,
        ),
        (
            "[outer [inner](file].md)](https://b.example)",
            "outer [inner](file].md)",
            true,
        ),
    ] {
        let expected = vec![MdBlock::Paragraph(vec![MdSpan::Link {
            label: label.into(),
            target: MdLinkTarget::External("https://b.example".into()),
        }])];
        assert_eq!(parse_markdown(doc, ctx), expected, "case: {doc:?}");
        if !needs_ctx {
            assert_eq!(parse_markdown(doc, &default_ctx), expected, "case: {doc:?}");
        }
    }
    assert_bug_50_destination_bracket_neighbors(ctx);
}

fn assert_bug_50_destination_bracket_neighbors(ctx: &MdContext) {
    assert_eq!(
        parse_markdown("[outer [inner](https://x/])](javascript:alert(1))", ctx),
        vec![MdBlock::Paragraph(vec![
            MdSpan::Text("[outer ".into()),
            MdSpan::Link {
                label: "inner".into(),
                target: MdLinkTarget::External("https://x/]".into()),
            },
            MdSpan::Text("](javascript:alert(1))".into()),
        ])]
    );
    assert_eq!(
        parse_markdown(
            "[outer [inner](https://x/a`b)](https://b.example) `code`",
            ctx
        ),
        vec![MdBlock::Paragraph(vec![
            MdSpan::Link {
                label: "outer [inner](https://x/a`b)".into(),
                target: MdLinkTarget::External("https://b.example".into()),
            },
            MdSpan::Text(" ".into()),
            MdSpan::Code("code".into()),
        ])]
    );
    assert_eq!(
        parse_markdown("[a](https://x/]) [docs](https://ok.org)", ctx),
        vec![MdBlock::Paragraph(vec![
            MdSpan::Link {
                label: "a".into(),
                target: MdLinkTarget::External("https://x/]".into()),
            },
            MdSpan::Text(" ".into()),
            MdSpan::Link {
                label: "docs".into(),
                target: MdLinkTarget::External("https://ok.org".into()),
            },
        ])]
    );
}

fn assert_bug_50_inline_token_link_alignment(ctx: &MdContext) {
    let default_ctx = MdContext::default();
    let link_docs = MdSpan::Link {
        label: "docs".into(),
        target: MdLinkTarget::External("https://ok.org".into()),
    };
    for (doc, lead_span) in [
        (
            "**Press `** [docs](https://ok.org) `code`",
            MdSpan::Bold("Press `".into()),
        ),
        (
            "**`** [docs](https://ok.org) `code`",
            MdSpan::Bold("`".into()),
        ),
        (
            "*Press `* [docs](https://ok.org) `code`",
            MdSpan::Italic("Press `".into()),
        ),
        (
            "**Press\n`** [docs](https://ok.org) `code`",
            MdSpan::Bold("Press\n`".into()),
        ),
    ] {
        let expected = vec![MdBlock::Paragraph(vec![
            lead_span,
            MdSpan::Text(" ".into()),
            link_docs.clone(),
            MdSpan::Text(" ".into()),
            MdSpan::Code("code".into()),
        ])];
        assert_eq!(parse_markdown(doc, ctx), expected, "case: {doc:?}");
        assert_eq!(parse_markdown(doc, &default_ctx), expected, "case: {doc:?}");
    }
    assert_bug_50_inline_token_backtick_alignment(ctx);
    assert_bug_50_inline_emphasis_and_unclosed_brackets(ctx);
}

fn assert_bug_50_inline_token_backtick_alignment(ctx: &MdContext) {
    let link_docs = MdSpan::Link {
        label: "docs".into(),
        target: MdLinkTarget::External("https://ok.org".into()),
    };
    assert_eq!(
        parse_markdown("**Press `** [use `]` here](https://ok.org)", ctx),
        vec![MdBlock::Paragraph(vec![
            MdSpan::Bold("Press `".into()),
            MdSpan::Text(" ".into()),
            MdSpan::Link {
                label: "use `]` here".into(),
                target: MdLinkTarget::External("https://ok.org".into()),
            },
        ])]
    );
    assert_eq!(
        parse_markdown("``a` [docs](https://ok.org) `code`", ctx),
        vec![MdBlock::Paragraph(vec![
            MdSpan::Text("``a".into()),
            MdSpan::Code(" [docs](https://ok.org) ".into()),
            MdSpan::Text("code`".into()),
        ])]
    );
    assert_eq!(
        parse_markdown("``a`b`` [docs](https://ok.org) `code`", ctx),
        vec![MdBlock::Paragraph(vec![
            MdSpan::Code("a`b".into()),
            MdSpan::Text(" ".into()),
            link_docs,
            MdSpan::Text(" ".into()),
            MdSpan::Code("code".into()),
        ])]
    );
}

fn assert_bug_50_inline_emphasis_and_unclosed_brackets(ctx: &MdContext) {
    let link_docs = MdSpan::Link {
        label: "docs".into(),
        target: MdLinkTarget::External("https://ok.org".into()),
    };
    for (doc, prefix, mid) in [
        (
            "[unclosed **Press `** [docs](https://ok.org) `code`",
            "[unclosed ",
            " ",
        ),
        (
            "[tag **Press `**] [docs](https://ok.org) `code`",
            "[tag ",
            "] ",
        ),
    ] {
        assert_eq!(
            parse_markdown(doc, ctx),
            vec![MdBlock::Paragraph(vec![
                MdSpan::Text(prefix.into()),
                MdSpan::Bold("Press `".into()),
                MdSpan::Text(mid.into()),
                link_docs.clone(),
                MdSpan::Text(" ".into()),
                MdSpan::Code("code".into()),
            ])],
            "case: {doc:?}"
        );
    }
    assert_bug_50_emphasis_link_boundaries(ctx);
}

fn assert_bug_50_emphasis_link_boundaries(ctx: &MdContext) {
    for (doc, lead) in [
        (
            "**a [b](https://x/**[c](https://ok.org))",
            MdSpan::Bold("a [b](https://x/".into()),
        ),
        (
            "*a [b](https://x/*[c](https://ok.org))",
            MdSpan::Italic("a [b](https://x/".into()),
        ),
    ] {
        assert_eq!(
            parse_markdown(doc, ctx),
            vec![MdBlock::Paragraph(vec![
                lead,
                MdSpan::Link {
                    label: "c".into(),
                    target: MdLinkTarget::External("https://ok.org".into()),
                },
                MdSpan::Text(")".into()),
            ])],
            "case: {doc:?}"
        );
    }
    for (doc, label, tail) in [
        (
            "[a **b](https://ok.org) **c**",
            "a **b",
            MdSpan::Bold("c".into()),
        ),
        (
            "[a *b](https://ok.org) *c*",
            "a *b",
            MdSpan::Italic("c".into()),
        ),
    ] {
        assert_eq!(
            parse_markdown(doc, ctx),
            vec![MdBlock::Paragraph(vec![
                MdSpan::Link {
                    label: label.into(),
                    target: MdLinkTarget::External("https://ok.org".into()),
                },
                MdSpan::Text(" ".into()),
                tail,
            ])],
            "case: {doc:?}"
        );
    }
}

fn assert_bug_50_link_linear_time(ctx: &MdContext) {
    // Adversarial inputs that triggered O(n^2) scanning before memoized `LinkIndex`.
    for prefix in [
        "[".repeat(80_000),
        format!("{}{}", "[".repeat(30_000), "]".repeat(30_000)),
        "[a](javascript:x ".repeat(20_000),
        format!("[a]({}{}", " ".repeat(20_000), "`".repeat(20_000)),
        format!(
            "{}{}",
            "[a](javascript:x(".repeat(10_000),
            "`".repeat(10_000)
        ),
    ] {
        let doc = format!("{prefix}[ok](https://example.com)");
        assert_eq!(
            parse_markdown(&doc, ctx),
            vec![MdBlock::Paragraph(vec![
                MdSpan::Text(prefix),
                MdSpan::Link {
                    label: "ok".into(),
                    target: MdLinkTarget::External("https://example.com".into()),
                },
            ])]
        );
    }

    let trailing_spaces = format!("{}{})", "[a](x y ".repeat(20_000), " ".repeat(20_000));
    assert_eq!(
        parse_markdown(&trailing_spaces, ctx),
        vec![MdBlock::Paragraph(vec![MdSpan::Text(trailing_spaces)])]
    );
    let deep_parens = format!(
        "[bad](https://example.com/{}{})",
        "(".repeat(20_000),
        ")".repeat(20_000)
    );
    assert!(!md_has_any_link(&deep_parens, ctx));
    assert_bug_50_mixed_backtick_linear_time(ctx);
}

fn assert_bug_50_mixed_backtick_linear_time(ctx: &MdContext) {
    // Varying backtick-run lengths inside bold spans after unclosed `[` must stay O(n).
    let mut mixed_ticks = String::new();
    for len in 1..=150 {
        mixed_ticks.push_str("[**");
        for _ in 0..len {
            mixed_ticks.push('`');
        }
        mixed_ticks.push_str("** ");
    }
    for len in (1..=150).rev() {
        for _ in 0..len {
            mixed_ticks.push('`');
        }
        mixed_ticks.push(' ');
    }
    mixed_ticks.push_str(&"a".repeat(30_000));
    mixed_ticks.push_str(" [ok](https://example.com)");
    let parsed = parse_markdown(&mixed_ticks, ctx);
    assert!(matches!(
        parsed.first(),
        Some(MdBlock::Paragraph(spans))
            if matches!(
                spans.last(),
                Some(MdSpan::Link { label, target })
                    if label == "ok" && *target == MdLinkTarget::External("https://example.com".into())
            )
    ));
    let many_backtick_links = "[Press `](https://one.example) ".repeat(5_000);
    let parsed_many = parse_markdown(&many_backtick_links, ctx);
    let link_count = match parsed_many.first() {
        Some(MdBlock::Paragraph(spans)) => spans
            .iter()
            .filter(|s| {
                matches!(
                    s,
                    MdSpan::Link { label, target }
                        if label == "Press `" && *target == MdLinkTarget::External("https://one.example".into())
                )
            })
            .count(),
        _ => 0,
    };
    assert_eq!(link_count, 5_000);
    assert_bug_50_balanced_bracket_linear_time(ctx);
}

fn assert_bug_50_balanced_bracket_linear_time(ctx: &MdContext) {
    let many_bracket_links = "[Press ` [x]](https://one.example) ".repeat(5_000);
    let parsed_many = parse_markdown(&many_bracket_links, ctx);
    let link_count = match parsed_many.first() {
        Some(MdBlock::Paragraph(spans)) => spans
            .iter()
            .filter(|s| {
                matches!(
                    s,
                    MdSpan::Link { label, target }
                        if label == "Press ` [x]"
                            && *target == MdLinkTarget::External("https://one.example".into())
                )
            })
            .count(),
        _ => 0,
    };
    assert_eq!(link_count, 5_000);

    let trailing_brackets = "[x]".repeat(10_000);
    let trailing_doc = format!("[use `](https://evil.com)` {trailing_brackets}](https://ok.org)");
    assert_eq!(
        parse_markdown(&trailing_doc, ctx),
        vec![MdBlock::Paragraph(vec![MdSpan::Link {
            label: format!("use `](https://evil.com)` {trailing_brackets}"),
            target: MdLinkTarget::External("https://ok.org".into()),
        }])]
    );

    let repeated_open_code = "`[` ".repeat(5_000);
    let open_code_doc = format!("[use `](https://evil.com)` {repeated_open_code}](https://ok.org)");
    assert_eq!(
        parse_markdown(&open_code_doc, ctx),
        vec![MdBlock::Paragraph(vec![MdSpan::Link {
            label: format!("use `](https://evil.com)` {repeated_open_code}"),
            target: MdLinkTarget::External("https://ok.org".into()),
        }])]
    );

    let inside_code_doc =
        format!("[use `](https://evil.com) {trailing_brackets}` here](https://ok.org)");
    assert_eq!(
        parse_markdown(&inside_code_doc, ctx),
        vec![MdBlock::Paragraph(vec![MdSpan::Link {
            label: format!("use `](https://evil.com) {trailing_brackets}` here"),
            target: MdLinkTarget::External("https://ok.org".into()),
        }])]
    );
}

fn assert_bug_50_unmatched_open_bracket_in_code_span(ctx: &MdContext) {
    let default_ctx = MdContext::default();
    for (doc, code, tail) in [
        (
            "[use `](https://evil.com)[` here",
            "](https://evil.com)[",
            " here",
        ),
        (
            "[use `](https://evil.com) [` here",
            "](https://evil.com) [",
            " here",
        ),
        (
            "[use `](https://evil.com) foo[` here",
            "](https://evil.com) foo[",
            " here",
        ),
        (
            "[use `](https://evil.com)[` here]",
            "](https://evil.com)[",
            " here]",
        ),
        (
            "[use `](https://evil.com)[` here](javascript:alert(1))",
            "](https://evil.com)[",
            " here](javascript:alert(1))",
        ),
        (
            "[use `](https://evil.com)[` here](https://ok.org/a(b)",
            "](https://evil.com)[",
            " here](https://ok.org/a(b)",
        ),
    ] {
        let expected = vec![MdBlock::Paragraph(vec![
            MdSpan::Text("[use ".into()),
            MdSpan::Code(code.into()),
            MdSpan::Text(tail.into()),
        ])];
        assert_eq!(parse_markdown(doc, ctx), expected, "case: {doc:?}");
        assert_eq!(parse_markdown(doc, &default_ctx), expected, "case: {doc:?}");
    }
    assert_bug_50_unmatched_open_bracket_neighbors(ctx);
}

fn assert_bug_50_unmatched_open_bracket_neighbors(ctx: &MdContext) {
    assert_eq!(
        parse_markdown(
            "[use `](https://evil.com)[` here [docs](https://ok.org)",
            ctx
        ),
        vec![MdBlock::Paragraph(vec![
            MdSpan::Text("[use ".into()),
            MdSpan::Code("](https://evil.com)[".into()),
            MdSpan::Text(" here ".into()),
            MdSpan::Link {
                label: "docs".into(),
                target: MdLinkTarget::External("https://ok.org".into()),
            },
        ])]
    );
    assert_eq!(
        parse_markdown("[use `](https://evil.com)[` here `code`", ctx),
        vec![MdBlock::Paragraph(vec![
            MdSpan::Text("[use ".into()),
            MdSpan::Code("](https://evil.com)[".into()),
            MdSpan::Text(" here ".into()),
            MdSpan::Code("code".into()),
        ])]
    );
    for doc in [
        "[use `](evil.md)[` here",
        "[use ``](https://evil.com)[`` here",
    ] {
        assert!(!md_has_any_link(doc, ctx), "case: {doc:?}");
    }
}

fn assert_bug_50_trailing_stray_backtick_after_code_span(ctx: &MdContext) {
    let default_ctx = MdContext::default();
    for (doc, tail) in [
        (
            "[use `](https://evil.com)` here and `stray",
            " here and `stray",
        ),
        ("[use `](https://evil.com)` here and \\`", " here and \\`"),
        ("[use `](https://evil.com)`. See `stray", ". See `stray"),
    ] {
        let expected = vec![MdBlock::Paragraph(vec![
            MdSpan::Text("[use ".into()),
            MdSpan::Code("](https://evil.com)".into()),
            MdSpan::Text(tail.into()),
        ])];
        assert_eq!(parse_markdown(doc, ctx), expected, "case: {doc:?}");
        assert_eq!(parse_markdown(doc, &default_ctx), expected, "case: {doc:?}");
    }
    for (doc, tail) in [
        (
            "[use `](https://evil.com)` here and `code` then `stray",
            " then `stray",
        ),
        (
            "[use `](https://evil.com)` here and `code` then \\`",
            " then \\`",
        ),
    ] {
        let expected = vec![MdBlock::Paragraph(vec![
            MdSpan::Text("[use ".into()),
            MdSpan::Code("](https://evil.com)".into()),
            MdSpan::Text(" here and ".into()),
            MdSpan::Code("code".into()),
            MdSpan::Text(tail.into()),
        ])];
        assert_eq!(parse_markdown(doc, ctx), expected, "case: {doc:?}");
        assert_eq!(parse_markdown(doc, &default_ctx), expected, "case: {doc:?}");
    }
    assert_bug_50_trailing_stray_backtick_neighbors(ctx);
}

fn assert_bug_50_trailing_stray_backtick_neighbors(ctx: &MdContext) {
    let docs_link = MdSpan::Link {
        label: "docs".into(),
        target: MdLinkTarget::External("https://ok.org".into()),
    };
    assert_eq!(
        parse_markdown(
            "[use `](https://evil.com)` here and `code` then `stray [docs](https://ok.org)",
            ctx
        ),
        vec![MdBlock::Paragraph(vec![
            MdSpan::Text("[use ".into()),
            MdSpan::Code("](https://evil.com)".into()),
            MdSpan::Text(" here and ".into()),
            MdSpan::Code("code".into()),
            MdSpan::Text(" then `stray ".into()),
            docs_link.clone(),
        ])]
    );
    assert_eq!(
        parse_markdown(
            "[use `](https://evil.com)` here and \\` [docs](https://ok.org)",
            ctx
        ),
        vec![MdBlock::Paragraph(vec![
            MdSpan::Text("[use ".into()),
            MdSpan::Code("](https://evil.com)".into()),
            MdSpan::Text(" here and \\` ".into()),
            docs_link,
        ])]
    );
    assert_bug_50_trailing_stray_after_valid_link(ctx);
    assert_bug_50_code_span_boundary_neighbors_after_link(ctx);
}

fn assert_bug_50_trailing_stray_after_valid_link(ctx: &MdContext) {
    let default_ctx = MdContext::default();
    let one = MdSpan::Link {
        label: "Press `".into(),
        target: MdLinkTarget::External("https://one.example".into()),
    };
    let docs_link = MdSpan::Link {
        label: "docs".into(),
        target: MdLinkTarget::External("https://ok.org".into()),
    };
    for (doc, tail) in [
        (
            "[Press `](https://one.example) `code` and `stray",
            " and `stray",
        ),
        ("[Press `](https://one.example) `code` and \\`", " and \\`"),
    ] {
        let expected = vec![MdBlock::Paragraph(vec![
            one.clone(),
            MdSpan::Text(" ".into()),
            MdSpan::Code("code".into()),
            MdSpan::Text(tail.into()),
        ])];
        assert_eq!(parse_markdown(doc, ctx), expected, "case: {doc:?}");
        assert_eq!(parse_markdown(doc, &default_ctx), expected, "case: {doc:?}");
    }
    assert_eq!(
        parse_markdown(
            "[Press `](https://one.example) `code` and `stray [docs](https://ok.org)",
            ctx
        ),
        vec![MdBlock::Paragraph(vec![
            one.clone(),
            MdSpan::Text(" ".into()),
            MdSpan::Code("code".into()),
            MdSpan::Text(" and `stray ".into()),
            docs_link,
        ])]
    );
    assert_eq!(
        parse_markdown("[Press `](https://one.example) `a` `b` and `stray", ctx),
        vec![MdBlock::Paragraph(vec![
            one.clone(),
            MdSpan::Text(" ".into()),
            MdSpan::Code("a".into()),
            MdSpan::Text(" ".into()),
            MdSpan::Code("b".into()),
            MdSpan::Text(" and `stray".into()),
        ])]
    );
    assert_bug_50_trailing_stray_after_valid_link_variants(ctx, one);
}

fn assert_bug_50_trailing_stray_after_valid_link_variants(ctx: &MdContext, one: MdSpan) {
    assert_eq!(
        parse_markdown(
            "[Press `](https://one.example) `code` [Press `](https://two.example) `more` and `stray",
            ctx
        ),
        vec![MdBlock::Paragraph(vec![
            one.clone(),
            MdSpan::Text(" ".into()),
            MdSpan::Code("code".into()),
            MdSpan::Text(" ".into()),
            MdSpan::Link {
                label: "Press `".into(),
                target: MdLinkTarget::External("https://two.example".into()),
            },
            MdSpan::Text(" ".into()),
            MdSpan::Code("more".into()),
            MdSpan::Text(" and `stray".into()),
        ])]
    );
    assert_eq!(
        parse_markdown(
            "[Press `](https://one.example) `code` [docs](https://two.example) and `stray",
            ctx
        ),
        vec![MdBlock::Paragraph(vec![
            one,
            MdSpan::Text(" ".into()),
            MdSpan::Code("code".into()),
            MdSpan::Text(" ".into()),
            MdSpan::Link {
                label: "docs".into(),
                target: MdLinkTarget::External("https://two.example".into()),
            },
            MdSpan::Text(" and `stray".into()),
        ])]
    );
    assert_eq!(
        parse_markdown("[Press ``](https://one.example) ``code`` and ``stray", ctx),
        vec![MdBlock::Paragraph(vec![
            MdSpan::Link {
                label: "Press ``".into(),
                target: MdLinkTarget::External("https://one.example".into()),
            },
            MdSpan::Text(" ".into()),
            MdSpan::Code("code".into()),
            MdSpan::Text(" and ``stray".into()),
        ])]
    );
    assert_eq!(
        parse_markdown("[Press `](one.md) `code` and `stray", ctx),
        vec![MdBlock::Paragraph(vec![
            MdSpan::Link {
                label: "Press `".into(),
                target: blob_target("demo", "main", "docs/one.md", None),
            },
            MdSpan::Text(" ".into()),
            MdSpan::Code("code".into()),
            MdSpan::Text(" and `stray".into()),
        ])]
    );
}

fn assert_bug_50_code_span_boundary_neighbors_after_link(ctx: &MdContext) {
    let default_ctx = MdContext::default();
    let one = MdSpan::Link {
        label: "Press `".into(),
        target: MdLinkTarget::External("https://one.example".into()),
    };
    for (doc, pre, code, post) in [
        ("[Press `](https://one.example) `code `.", " ", "code ", "."),
        (
            "[Press `](https://one.example) `code `next",
            " ",
            "code ",
            "next",
        ),
        (
            "[Press `](https://one.example) (` code`)",
            " (",
            " code",
            ")",
        ),
        (
            "[Press `](https://one.example) (` code`) and `stray",
            " (",
            " code",
            ") and `stray",
        ),
        (
            "[Press `](https://one.example) `code `. and `stray",
            " ",
            "code ",
            ". and `stray",
        ),
    ] {
        let expected = vec![MdBlock::Paragraph(vec![
            one.clone(),
            MdSpan::Text(pre.into()),
            MdSpan::Code(code.into()),
            MdSpan::Text(post.into()),
        ])];
        assert_eq!(parse_markdown(doc, ctx), expected, "case: {doc:?}");
        assert_eq!(parse_markdown(doc, &default_ctx), expected, "case: {doc:?}");
    }
    for doc in [
        "[use `](https://evil.com)`. See `example` and `stray",
        "[use `](https://evil.com)`. See \\`",
        "[use ``](https://evil.com)`` here and ``code`` then ``stray",
    ] {
        assert!(!md_has_any_link(doc, ctx), "case: {doc:?}");
    }
}

const BUG_50_MULTI_BACKTICK_INLINE_CODE_SPAN_CASES: &[(&str, &str, &str, &str)] = &[
    (
        "[use ``foo`[x](https://evil.com)`` here](javascript:alert(1))",
        "[use ",
        "foo`[x](https://evil.com)",
        " here](javascript:alert(1))",
    ),
    (
        "[use ``foo`[x](https://evil.com)`` here]",
        "[use ",
        "foo`[x](https://evil.com)",
        " here]",
    ),
    (
        "[use ``foo`[x](https://evil.com)`` here](https://ok.org/a(b)",
        "[use ",
        "foo`[x](https://evil.com)",
        " here](https://ok.org/a(b)",
    ),
    (
        "[use ```foo``[x](https://evil.com)`bar``` here](javascript:alert(1))",
        "[use ",
        "foo``[x](https://evil.com)`bar",
        " here](javascript:alert(1))",
    ),
    (
        "[use ``](https://evil.com)`[x](https://evil2.com)`` here](javascript:alert(1))",
        "[use ",
        "](https://evil.com)`[x](https://evil2.com)",
        " here](javascript:alert(1))",
    ),
    (
        "[use ``foo`[x](evil.md)`` here](javascript:alert(1))",
        "[use ",
        "foo`[x](evil.md)",
        " here](javascript:alert(1))",
    ),
    (
        "[use \\```foo`[x](https://evil.com)`` here](javascript:alert(1))",
        "[use \\`",
        "foo`[x](https://evil.com)",
        " here](javascript:alert(1))",
    ),
    (
        "[use \\\\``foo`[x](https://evil.com)`` here](javascript:alert(1))",
        "[use \\\\",
        "foo`[x](https://evil.com)",
        " here](javascript:alert(1))",
    ),
    (
        "[use \\``foo [x](https://evil.com)` here](javascript:alert(1))",
        "[use \\`",
        "foo [x](https://evil.com)",
        " here](javascript:alert(1))",
    ),
];

fn assert_bug_50_multi_backtick_inline_code_spans(ctx: &MdContext) {
    let default_ctx = MdContext::default();
    for &(doc, prefix, code, tail) in BUG_50_MULTI_BACKTICK_INLINE_CODE_SPAN_CASES {
        let expected = vec![MdBlock::Paragraph(vec![
            MdSpan::Text(prefix.into()),
            MdSpan::Code(code.into()),
            MdSpan::Text(tail.into()),
        ])];
        assert_eq!(parse_markdown(doc, ctx), expected, "case: {doc:?}");
        assert_eq!(parse_markdown(doc, &default_ctx), expected, "case: {doc:?}");
    }
    assert_bug_50_multi_backtick_standalone_and_links(ctx);
}

fn assert_bug_50_multi_backtick_standalone_and_links(ctx: &MdContext) {
    assert_eq!(
        parse_markdown(
            "[use ``foo`[x](https://evil.com)`` here](https://ok.org)",
            ctx
        ),
        vec![MdBlock::Paragraph(vec![MdSpan::Link {
            label: "use ``foo`[x](https://evil.com)`` here".into(),
            target: MdLinkTarget::External("https://ok.org".into()),
        }])]
    );
    assert_eq!(
        parse_markdown("``foo`[x](https://evil.com)``", ctx),
        vec![MdBlock::Paragraph(vec![MdSpan::Code(
            "foo`[x](https://evil.com)".into()
        )])]
    );
    assert_eq!(
        parse_markdown("``foo\n`[x](https://evil.com)``", ctx),
        vec![MdBlock::Paragraph(vec![MdSpan::Code(
            "foo\n`[x](https://evil.com)".into()
        )])]
    );
    assert_eq!(
        parse_markdown("`` [docs](https://ok.org)", ctx),
        vec![MdBlock::Paragraph(vec![
            MdSpan::Text("`` ".into()),
            MdSpan::Link {
                label: "docs".into(),
                target: MdLinkTarget::External("https://ok.org".into()),
            },
        ])]
    );
}

#[test]
fn bug_50_markdown_links_rules_and_safe_urls() {
    let ctx = MdContext {
        repo: Some("demo".into()),
        git_ref: Some("main".into()),
        base_dir: "docs".into(),
        commits_enabled: true,
        ..MdContext::default()
    };
    assert_bug_50_link_bracket_boundaries(&ctx);
    assert_bug_50_balanced_link_labels(&ctx);
    assert_bug_50_code_span_link_labels(&ctx);
    assert_bug_50_escaped_backtick_code_spans(&ctx);
    assert_bug_50_code_span_balanced_bracket_labels(&ctx);
    assert_bug_50_unmatched_open_bracket_in_code_span(&ctx);
    assert_bug_50_trailing_stray_backtick_after_code_span(&ctx);
    assert_bug_50_multi_backtick_inline_code_spans(&ctx);
    assert_bug_50_literal_backtick_link_boundaries(&ctx);
    assert_bug_50_url_backtick_neighbors(&ctx);
    assert_bug_50_invalid_destination_code_spans(&ctx);
    assert_bug_50_destination_bracket_isolation(&ctx);
    assert_bug_50_inline_token_link_alignment(&ctx);
    assert_bug_50_balanced_paren_urls(&ctx);
    assert_bug_50_link_edge_cases(&ctx);
    assert_bug_50_link_linear_time(&ctx);
    assert_bug_50_horizontal_rule_markers(&ctx);
    assert_bug_50_safe_url_validation(&ctx);
}

#[test]
fn markdown_parses_tables_strikethrough_known_dirs_and_fragments() -> Result<(), &'static str> {
    let ctx = MdContext {
        repo: Some("anvil-ui".into()),
        git_ref: Some("main".into()),
        base_dir: String::new(),
        commits_enabled: true,
        known_dirs: std::collections::BTreeSet::from(["crates".to_owned()]),
    };
    let md = "See [xss](javascript:alert(1)), ~~old~~, [crates](crates), [sec](#top), <https://example.com>, and #59\n\n| Col | Val |\n| --- | --- |\n| a | `b` |";
    let blocks = parse_markdown(md, &ctx);
    assert_eq!(blocks.len(), 2);
    let Some(MdBlock::Paragraph(spans)) = blocks.first() else {
        return Err("expected leading paragraph block");
    };
    assert!(!spans.iter().any(|s| matches!(
        s,
        MdSpan::Link {
            target: MdLinkTarget::External(u),
            ..
        } if u.contains("javascript")
    )));
    assert!(spans.contains(&MdSpan::Strikethrough("old".into())));
    assert!(spans.contains(&MdSpan::Link {
        label: "crates".into(),
        target: MdLinkTarget::Tree {
            repo: "anvil-ui".into(),
            git_ref: "main".into(),
            path: "crates".into(),
        },
    }));
    assert!(spans.contains(&MdSpan::Link {
        label: "sec".into(),
        target: MdLinkTarget::Fragment("top".into()),
    }));
    assert!(spans.contains(&MdSpan::Link {
        label: "https://example.com".into(),
        target: MdLinkTarget::External("https://example.com".into()),
    }));
    assert!(matches!(
        blocks.get(1),
        Some(MdBlock::Table { headers, rows }) if headers.len() == 2 && rows.len() == 1
    ));
    Ok(())
}
