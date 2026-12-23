use anvil_client::{
    MdContext, MdSource,
    markdown::display::{MdBlock, Run, parse_markdown},
};

fn text(runs: &[Run]) -> String {
    runs.iter().map(|run| run.text.as_str()).collect()
}

fn outline(input: &str, source: MdSource) -> Vec<String> {
    let ctx = MdContext {
        source,
        ..MdContext::default()
    };
    parse_markdown(input, &ctx)
        .into_iter()
        .flat_map(|block| match block {
            MdBlock::Heading { spans, .. } => vec![format!("h:{}", text(&spans))],
            MdBlock::Paragraph(spans) => vec![format!("p:{}", text(&spans))],
            MdBlock::Blockquote(spans) => vec![format!("q:{}", text(&spans))],
            MdBlock::CodeBlock { code, .. } => vec![format!("code:{code}")],
            MdBlock::List { items, .. } => items
                .iter()
                .map(|item| format!("li:{}", text(&item.spans)))
                .collect(),
            MdBlock::Table { rows, .. } => vec![format!("table:{}", rows.len())],
            MdBlock::Rule => vec!["rule".to_owned()],
        })
        .collect()
}

fn assert_file(cases: &[(&str, &[&str])]) {
    for (input, want) in cases {
        assert_eq!(outline(input, MdSource::File), *want, "case: {input:?}");
    }
}

#[test]
fn wrapped_file_text_flows_as_one_block() {
    assert_file(&[
        (
            "issues, a code browser,\ncommits and compares",
            &["p:issues, a code browser, commits and compares"],
        ),
        (
            "- one wraps\n  here\n- [ ] two\nlazily\n- three",
            &["li:one wraps here", "li:two lazily", "li:three"],
        ),
        ("1. one\n   more\n2. two", &["li:one more", "li:two"]),
        (
            "> quoted text\n> wraps\nlazily",
            &["q:quoted text wraps lazily"],
        ),
        (
            "**bold\ntext** and `code\nspan`",
            &["p:bold text and code span"],
        ),
        ("one \r\ntwo\r\n", &["p:one two"]),
        ("shipped in\n2024.\nand on", &["p:shipped in 2024. and on"]),
        (
            "- shipped in\n  2024.\n  and on",
            &["li:shipped in 2024. and on"],
        ),
        ("> - shipped in\n>   2024.", &["q:- shipped in 2024."]),
    ]);
}

#[test]
fn text_after_a_nested_list_or_quoted_fence_still_flows() {
    assert_file(&[
        (
            "1. a\n   - b\n\n     more\n     text\n\n   back\n   out",
            &["li:a", "li:b", "p:more text", "p:back out"],
        ),
        (
            "> ```\n> ~~~\n> a\n> b\n> ```\n> after\n> wraps",
            &["q:\n~~~\na\nb\n\nafter wraps"],
        ),
    ]);
}

#[test]
fn deliberate_breaks_in_files_start_a_new_line() {
    assert_file(&[
        ("one  \ntwo\\\nthree\nfour", &["p:one\ntwo\nthree four"]),
        ("- one  \n  two\\\n  three", &["li:one\ntwo\nthree"]),
        ("> one  \n> two\\\n> three", &["q:one\ntwo\nthree"]),
        ("**one  \ntwo _three_**", &["p:one\ntwo three"]),
        ("one\\\\\ntwo", &["p:one\\\\ two"]),
        ("`one\\\ntwo`", &["p:one\\ two"]),
        ("last  ", &["p:last"]),
    ]);
}

#[test]
fn file_blocks_never_flow_into_each_other() {
    assert_file(&[
        (
            "text\n# title\nmore\n***\n- item\n\nnext\n| a |\n|---|\n| b |",
            &[
                "p:text", "h:title", "p:more", "rule", "li:item", "p:next", "table:1",
            ],
        ),
        (
            "> one\n> wraps\n>\n> - a\n>   b\n> - c",
            &["q:one wraps\n\n- a b\n- c"],
        ),
        (
            "> # title\n> text\n\nafter",
            &["q:# title\ntext", "p:after"],
        ),
        (
            "> a | b\n> ---|---\n> 1 | 2\n> 3 | 4\n> after\n> wraps",
            &["q:a | b\n---|---\n1 | 2\n3 | 4\nafter wraps"],
        ),
        ("Title\n=====\ntext\nwraps", &["p:Title\n=====\ntext wraps"]),
        ("- item\n\n    more\n    text", &["li:item", "p:more text"]),
        ("- one\n- \n- three", &["li:one", "li:", "li:three"]),
        ("- one\n-\n- three", &["li:one", "li:", "li:three"]),
        ("1. one\n2. \n3. three", &["li:one", "li:", "li:three"]),
        (
            "1) one\n2)\n3)\n4) four",
            &["li:one", "li:", "li:", "li:four"],
        ),
        ("* a\n* \n\nafter", &["li:a", "li:", "p:after"]),
        ("+ a\n  + \n  + c", &["li:a", "li:", "li:c"]),
        ("1. a\n   1. \n   2. c", &["li:a", "li:", "li:c"]),
        ("- a\n-\nafter", &["li:a", "li:", "p:after"]),
        ("- a\n-\n  text\n  wraps", &["li:a", "li:text wraps"]),
        ("> - a\n> - \n> - c", &["q:- a\n-\n- c"]),
        ("> 1. a\n> 2.\n> 3.\n> 4. d", &["q:1. a\n2.\n3.\n4. d"]),
        ("> - a\n> -\n> after", &["q:- a\n-\nafter"]),
        ("> - a\n- \n- c", &["q:- a", "p:-", "li:c"]),
        (
            "-\tone\n-\ttwo\n-\tthree",
            &["li:one", "li:two", "li:three"],
        ),
        ("1.\tone\n\tmore\n2.\ttwo", &["li:one more", "li:two"]),
        ("- a\n-\tb\n- \tc", &["li:a", "li:b", "li:c"]),
        ("text\n*\ta\n+\tb", &["p:text", "li:a", "li:b"]),
        ("> -\tone\n> -\ttwo", &["q:-\tone\n-\ttwo"]),
        ("#\ttitle\ntext\nwraps", &["h:title", "p:text wraps"]),
        (
            "- a\n\n      code\n      more\ntext\nwraps",
            &["li:a", "p:code\nmore", "p:text wraps"],
        ),
        (
            "-   a\n  - b\n\n  run:\n\n    one\n    two",
            &["li:a", "li:b", "p:run:", "p:one\ntwo"],
        ),
        ("-\ta\n\n\t\tone\n\t\ttwo", &["li:a", "p:one\ntwo"]),
        ("text\n#\nmore", &["p:text", "h:", "p:more"]),
        ("text:\n    - a\n      wraps", &["p:text:", "li:a wraps"]),
    ]);
}

#[test]
fn tables_inside_quotes_and_items_keep_their_rows() {
    assert_file(&[
        (
            "> text\n> wraps\n> a | b\n> :--|--:\n> 1 | 2\n\nafter",
            &["q:text wraps\na | b\n:--|--:\n1 | 2", "p:after"],
        ),
        (
            "> - a | b\n>   ---|---\n>   1 | 2\n> - c",
            &["q:- a | b\n  ---|---\n  1 | 2\n- c"],
        ),
        (
            "- a | b\n  ---|---\n  1 | 2\n- c",
            &["li:a | b\n  ---|---\n  1 | 2", "li:c"],
        ),
        (
            "> a | b\n> ---|---\n> ```\n> 1 | 2\n> ```\n> c | d\n> wraps",
            &["q:a | b\n---|---\n\n1 | 2\n\nc | d wraps"],
        ),
        (
            "> | a | b\n> ---|---\n> 1 | 2\n> 3 | 4",
            &["q:| a | b\n---|---\n1 | 2\n3 | 4"],
        ),
        (
            "> | a | b |\n> |---|---|\n> 1 | 2\n> 3 | 4\n> after\n> wraps",
            &["q:| a | b |\n|---|---|\n1 | 2\n3 | 4\nafter wraps"],
        ),
        ("> a | b\n> wraps\n> c | d", &["q:a | b wraps c | d"]),
        ("> a | b\n---|---\n1 | 2", &["q:a | b ---|--- 1 | 2"]),
        ("> -\n    after", &["q:-\nafter"]),
        ("> - a | b\n> -\n> - c", &["q:- a | b\n-\n- c"]),
    ]);
}

#[test]
fn discussions_keep_every_line_break() {
    assert_eq!(MdContext::default().source, MdSource::Discussion);
    for (input, want) in [
        ("one\ntwo  \nthree", vec!["p:one\ntwo\nthree"]),
        ("> one\n> two\nthree", vec!["q:one\ntwo", "p:three"]),
        ("- one\n  two\n- three", vec!["li:one", "p:two", "li:three"]),
        (
            "> a | b\n> ---|---\n> 1 | 2",
            vec!["q:a | b\n---|---\n1 | 2"],
        ),
        ("-\tone\n-\ttwo", vec!["p:-\tone\n-\ttwo"]),
        ("#\tone\ntwo", vec!["p:#\tone\ntwo"]),
    ] {
        assert_eq!(
            outline(input, MdSource::Discussion),
            want,
            "case: {input:?}"
        );
    }
}

#[test]
fn code_blocks_are_the_same_in_files_and_discussions() {
    for input in [
        "```sh\none\n  two  \n\nthree\\\nfour\n```",
        "~~~\n> one\n- two\n~~~",
        "    one\n    two",
        "- item\n\n        one\n        two",
        "> ```\n> one\n>   two\n> ```",
        "1. item\n   - nested\n\n   run:\n\n       one\n       two",
        "1. item\n   - nested\n\n   ```\n   x\n   ```\n\n       one\n       two",
        "- a\n  - b\n    - c\n\n  run:\n\n      one\n      two",
        "run:\n\n    steps:\n      - uses: one\n        with: one\n        and: two",
        "> ```\n> ~~~\n> one\n> two\n> ```",
        "> ````\n> ```\n> one\n> two\n> ```\n> three\n> ````",
        "> ~~~\n> ~~\n> one\n> two\n> ~~~~",
    ] {
        let file = outline(input, MdSource::File);
        assert_eq!(
            file,
            outline(input, MdSource::Discussion),
            "case: {input:?}"
        );
        assert!(file.iter().any(|block| block.contains("one\n")), "{file:?}");
    }
}

#[test]
fn images_flow_with_wrapped_file_text() {
    let ctx = MdContext {
        repo: Some("repo".into()),
        git_ref: Some("main".into()),
        source: MdSource::File,
        ..MdContext::default()
    };
    for (input, want) in [
        ("text\n![a](a.svg)\n![b](b.svg)", "text [a.svg] [b.svg]"),
        (
            "![a](a.svg)  \n<img\n  src=\"b.svg\"\n>\\\nend",
            "[a.svg]\n[b.svg]\nend",
        ),
        (
            "- text\n  <img\n    src=\"a.svg\"\n  >\n  more",
            "text [a.svg] more",
        ),
        ("> text\n<img\nsrc=\"a.svg\">\n> more", "text [a.svg] more"),
        ("-\t![a](\n\ta.svg)\n\tmore", "[a.svg] more"),
        ("- ![a\n-\tb](b.svg)", "![a|b](b.svg)"),
        ("- ![a\n-\n  b](b.svg)", "![a|b](b.svg)"),
        ("![a\n#\nb](b.svg)", "![a||b](b.svg)"),
    ] {
        let shown: Vec<String> = parse_markdown(input, &ctx)
            .into_iter()
            .flat_map(|block| match block {
                MdBlock::Paragraph(runs)
                | MdBlock::Blockquote(runs)
                | MdBlock::Heading { spans: runs, .. } => vec![runs],
                MdBlock::List { items, .. } => items.into_iter().map(|item| item.spans).collect(),
                _ => vec![],
            })
            .map(|runs| {
                runs.into_iter()
                    .map(|run| run.image.map_or(run.text, |i| format!("[{}]", i.path)))
                    .collect()
            })
            .collect();
        assert_eq!(shown.join("|"), want, "case: {input:?}");
    }
}
