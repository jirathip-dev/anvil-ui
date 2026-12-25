use anvil_client::markdown::display::{self, Run};
use anvil_client::{
    AnvilClient, ClientConfig, MAX_IMAGE_BYTES, MdContext, MdImage, MdLinkTarget, SvgImage,
};

use crate::fake_server::FakeServer;

const COMMIT: &str = "0e38a6d7d4860d3142864730753fd7c0cb5ca4f6";

fn ctx(base_dir: &str) -> MdContext {
    MdContext {
        repo: Some("anvil-ui".into()),
        git_ref: Some("drover/issue-79".into()),
        base_dir: base_dir.into(),
        commits_enabled: true,
        ..MdContext::default()
    }
    .at_commit(COMMIT)
}

fn runs(doc: &str, base_dir: &str) -> Vec<Run> {
    display::parse_markdown(doc, &ctx(base_dir))
        .into_iter()
        .flat_map(|block| match block {
            display::MdBlock::Paragraph(s)
            | display::MdBlock::Blockquote(s)
            | display::MdBlock::Heading { spans: s, .. } => s,
            display::MdBlock::List { items, .. } => {
                items.into_iter().flat_map(|i| i.spans).collect()
            }
            display::MdBlock::Table { headers, rows } => headers
                .into_iter()
                .chain(rows.into_iter().flatten())
                .flatten()
                .collect(),
            _ => Vec::new(),
        })
        .collect()
}

fn text(parts: &[Run]) -> String {
    parts.iter().map(|r| r.text.as_str()).collect()
}

fn images(parts: &[Run]) -> Vec<(&str, &MdImage)> {
    parts
        .iter()
        .filter_map(|r| Some((r.text.as_str(), r.image.as_ref()?)))
        .collect()
}

fn external(run: &Run) -> Option<&str> {
    match &run.target {
        Some(MdLinkTarget::External(url)) => Some(url),
        _ => None,
    }
}

#[test]
fn this_readme_title_has_the_logo_beside_the_name() {
    let readme = include_str!("../../../README.md");
    let parts = runs(readme.lines().next().unwrap(), "");
    assert_eq!(text(&parts), " anvil-ui");
    let found = images(&parts);
    let [("", logo)] = found.as_slice() else {
        unreachable!("expected one logo, got {found:?}");
    };
    assert_eq!(logo.path, "assets/logo/anvil-light.svg");
    assert_eq!(logo.git_ref, COMMIT);
    assert_eq!((logo.width, logo.height), (Some(48), Some(48)));
    let drawn = SvgImage::parse(include_str!("../../../assets/logo/anvil-light.svg")).unwrap();
    assert_eq!(drawn.natural_size(), (1024.0, 1024.0));
    assert_eq!(drawn.drawn_size(logo.width, logo.height), (48.0, 48.0));
}

#[test]
fn image_paths_resolve_from_the_file_folder_at_the_viewed_commit() {
    for (src, base, path) in [
        ("shot.svg", "docs/design", "docs/design/shot.svg"),
        ("./shot.svg", "docs", "docs/shot.svg"),
        ("../logo/a.svg", "docs/design", "docs/logo/a.svg"),
        ("/assets/a.svg", "docs/design", "assets/a.svg"),
        ("my%20logo.svg?raw=true#top", "docs", "docs/my logo.svg"),
        ("a%2F..%2F..%2Fb.svg", "docs", "b.svg"),
        ("a_(1).svg", "", "a_(1).svg"),
    ] {
        for doc in [format!("![x]({src})"), format!("<img src='{src}' alt=x>")] {
            let parts = runs(&doc, base);
            let found = images(&parts);
            assert!(
                matches!(found.as_slice(), [("x", i)] if i.path == path && i.git_ref == COMMIT),
                "{doc}: {found:?}"
            );
        }
    }
    let branch = MdContext {
        commit: None,
        ..ctx("")
    };
    assert!(matches!(
        display::parse_markdown("![x](a.svg)", &branch).as_slice(),
        [display::MdBlock::Paragraph(s)]
            if matches!(images(s).as_slice(), [(_, i)] if i.git_ref == "drover/issue-79")
    ));
}

#[test]
fn image_syntax_variants_never_leave_raw_markup() {
    for doc in [
        "![logo](a.svg)",
        "![logo](a.svg \"A title\")",
        "![logo](<a.svg> 'A title')",
        "![**logo**](a.svg)",
        "<img src=a.svg alt=logo>",
        "<IMG alt='logo' SRC=\"a.svg\" onerror=alert(1) />",
        "<img\n  src=\"a.svg\"\n  alt=\"logo\"\n/>",
        "<img\n  src=\"a.svg\"\n  alt=\"logo\"\n>",
        "<img\r\n  src=\"a.svg\"\r\n  alt=\"logo\"\r\n>",
        "# <img\n  src=\"a.svg\"\n  alt=\"logo\"\n>",
        "- <img\n  src=\"a.svg\"\n  alt=\"logo\"\n  >",
        "1. [x] <img src=\"a.svg\"\n  alt=\"logo\">",
        "> <img\n>   src=\"a.svg\"\n>   alt=\"logo\"\n> >",
        "> <img\nsrc=\"a.svg\"\nalt=\"logo\">",
        "- ![logo](\n  a.svg)",
        "![logo](\n  a.svg\n  \"A title\"\n)",
        "[<img\n  src=\"a.svg\"\n  alt=\"logo\"\n>](https://example.com)",
        "**![logo](a.svg)**",
        "**<img src=\"a.svg\" alt=\"logo\">**",
        "*<img src=\"a.svg\" alt=\"logo\" title=\"*\">*",
        "_![logo](a.svg \"x_y_ z\")_",
        "- ![logo](a.svg)",
        "> <img src=\"a.svg\" alt=\"logo\">",
        "[![logo](a.svg)](https://example.com)",
        "[<img src=\"a.svg\" alt=\"logo\">](https://example.com)",
        "[![logo](a.svg \"title\")](https://example.com)",
        "**- <img src=\"a.svg\" alt=\"logo\">**",
    ] {
        let parts = runs(doc, "");
        let found = images(&parts);
        assert!(
            matches!(found.as_slice(), [("logo", i)] if i.path == "a.svg"),
            "{doc}: {parts:?}"
        );
        assert!(!text(&parts).contains(['<', '!', ']']), "{doc}: {parts:?}");
        if doc.starts_with('[') {
            assert!(
                parts
                    .iter()
                    .all(|r| external(r) == Some("https://example.com"))
            );
        }
    }
    let table = runs("| a |\n| - |\n| ![logo](a.svg) |", "");
    assert_eq!(images(&table).len(), 1);
}

#[test]
fn an_image_over_several_lines_keeps_the_text_around_it() {
    for (doc, alt, around) in [
        ("![multi\nline](a.svg)", "multi line", ""),
        ("- ![multi\n  line](a.svg)\n- next", "multi line", "next"),
        ("> ![multi\n> line](a.svg) end", "multi line", " end"),
        ("# ![multi\nline](a.svg) name", "multi line", " name"),
        ("**![multi\nline](a.svg)** bold", "multi line", " bold"),
        (
            "<p>\n<img\n  src=a.svg\n  alt='multi\n- line'\n>\n</p>",
            "multi - line",
            "<p>\n\n</p>",
        ),
    ] {
        let parts = runs(doc, "");
        let found = images(&parts);
        assert!(
            matches!(found.as_slice(), [(a, i)] if *a == alt && i.path == "a.svg"),
            "{doc}: {parts:?}"
        );
        let rest: String = parts
            .iter()
            .filter(|r| r.image.is_none())
            .map(|r| r.text.as_str())
            .collect();
        assert_eq!(rest, around, "{doc}");
    }
    let twice = "<img\nsrc=a.svg\n> <img\nsrc=b.svg\n>\n\n> quote";
    let blocks = display::parse_markdown(twice, &ctx(""));
    assert!(
        matches!(blocks.as_slice(), [
            display::MdBlock::Paragraph(p),
            display::MdBlock::Blockquote(q),
        ] if images(p).len() == 2 && text(q) == "quote"),
        "{blocks:?}"
    );
}

#[test]
fn unfinished_images_leave_the_next_blocks_alone() {
    for doc in [
        "<img src=a.svg\n\n> quote",
        "`<img src=a.svg`\n> quote",
        "\\<img src=a.svg\n> quote",
        "```\n<img\n```\n> quote",
        "- use <img when\n- a > b",
        "- ![todo\n- done](a.svg)",
        "![todo\n> done](a.svg)",
        "> ```\n> <img\n>   src=a.svg\n> >\n> ```",
    ] {
        let blocks = display::parse_markdown(doc, &ctx(""));
        assert_eq!(images(&runs(doc, "")).len(), 0, "{doc}: {blocks:?}");
        let kept = match blocks.last() {
            Some(display::MdBlock::Blockquote(q)) => {
                ["quote", "done](a.svg)", "\n<img\n  src=a.svg\n>\n"]
                    .contains(&text(q).trim_start_matches("```"))
            }
            Some(display::MdBlock::List { items, .. }) => items.len() == 2,
            _ => false,
        };
        assert!(kept, "{doc}: {blocks:?}");
    }
}

#[test]
fn outside_and_unsafe_images_show_alt_text_only() {
    for doc in [
        "![badge](https://example.com/b.svg)",
        "<img src=\"https://example.com/b.svg\" alt=\"badge\">",
        "**<img src=\"https://example.com/b.svg\" alt=\"badge\">**",
    ] {
        let parts = runs(doc, "");
        assert_eq!(text(&parts), "badge");
        assert_eq!(images(&parts).len(), 0);
        assert_eq!(
            parts.first().and_then(external),
            Some("https://example.com/b.svg"),
            "{doc}"
        );
    }
    let linked = runs("[![badge](https://a.test/b.svg)](https://ci.test)", "");
    assert_eq!(linked.first().and_then(external), Some("https://ci.test"));
    for src in [
        "javascript:alert(1)",
        "data:image/svg+xml,x",
        "file:///etc/passwd",
        "//example.com/b.svg",
        "mailto:a@b.c",
        "a\\b.svg",
        "%00.svg",
        "",
    ] {
        let parts = runs(&format!("<img src=\"{src}\" alt=\"A &amp; B\">"), "");
        assert_eq!(text(&parts), "A & B", "{src}");
        assert!(
            parts
                .iter()
                .all(|r| r.image.is_none() && r.target.is_none())
        );
        for doc in [
            format!("<img src=\"{src}\">"),
            format!("**<img src=\"{src}\" alt=\"\">**"),
        ] {
            assert_eq!(text(&runs(&doc, "")), "", "{doc}");
        }
    }
}

#[test]
fn other_html_code_and_escapes_stay_inert_text() {
    for doc in [
        "<script>alert(1)</script>",
        "<image src=\"a.svg\">",
        "<imgx src=\"a.svg\">",
        "`<img src=\"a.svg\">` and `![a](b.svg)`",
        "\\![a](https://example.com)",
        "\\<img src=\"a.svg\">",
        "<img src=\"a.svg\" never closed",
    ] {
        assert_eq!(images(&runs(doc, "")).len(), 0, "{doc}");
    }
    let mixed = runs("<p><img src=\"a.svg\"></p>", "");
    assert_eq!(text(&mixed), "<p></p>");
    assert_eq!(images(&mixed).len(), 1);
}

fn assert_draws_from_repeated(units: &[(&str, usize)]) {
    for &(unit, drawn) in units {
        let doc = unit.repeat(if drawn == 0 {
            200_000 / unit.len()
        } else {
            drawn
        });
        let images = runs(&doc, "").iter().filter(|r| r.image.is_some()).count();
        assert_eq!(images, drawn, "{unit:?}");
    }
}

#[test]
fn hostile_image_markup_parses_in_linear_time() {
    assert_draws_from_repeated(&[
        ("![", 0),
        ("![](", 0),
        ("<img ", 0),
        ("<img a=\"", 0),
        ("<img a='<img a=\"", 0),
        ("![](a \"", 0),
        ("![](a (", 0),
        ("<img a=", 0),
        ("![a](b.svg)", 18_000),
        ("**<img src=a>", 15_000),
    ]);
}

#[test]
fn hostile_images_over_several_lines_parse_in_linear_time() {
    assert_draws_from_repeated(&[
        ("![\n", 0),
        ("![](\n", 0),
        ("<img\n", 0),
        ("<img a='\n", 0),
        ("> <img a=\"\n<img a='\n", 0),
        ("- ![a\n", 0),
        ("<img\nsrc=a\n> ", 15_000),
        ("> ![a\n> b](c.svg)\n\n", 10_000),
    ]);
}

#[test]
fn svg_keeps_inner_links_and_drops_outside_ones() {
    let source = r##"<?xml version="1.0"?><!-- <svg width="1"> --><!DOCTYPE svg>
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 40 20"><use href="#a"/>
<image href="data:image/png;base64,AA"/><image xlink:href = "/etc/a.png"/>
<image href='https://a.test/x.png'/><image href="&#47;etc/b.png"/><image href="#/../c.png"/>
<g title="href='#" href="/etc/d.png"/><script>alert(1)</script></svg>"##;
    let svg = SvgImage::parse(source).unwrap();
    assert_eq!(svg.natural_size(), (40.0, 20.0));
    assert!(svg.source().contains("href=\"#a\"") && svg.source().contains("data:image/png"));
    for gone in ["a.png", "x.png", "b.png", "c.png", "d.png"] {
        assert!(!svg.source().contains(gone), "{gone}: {}", svg.source());
    }
    let url = svg.data_url();
    assert!(url.starts_with("data:image/svg+xml,%3C") && !url.contains(['<', '"', '#']));
}

#[test]
fn svg_size_is_capped_and_unusable_sources_are_refused() {
    let size = |root: &str| SvgImage::parse(root).unwrap();
    let wide = size(r#"<svg width="3000px" height="1500"/>"#);
    assert_eq!(wide.drawn_size(None, None), (760.0, 380.0));
    assert_eq!(wide.drawn_size(Some(100), None), (100.0, 50.0));
    assert_eq!(wide.drawn_size(None, Some(100)), (200.0, 100.0));
    assert_eq!(wide.drawn_size(Some(u32::MAX), Some(1)), (760.0, 1.0));
    assert_eq!(
        size(r#"<svg width="100%"/>"#).natural_size(),
        (300.0, 150.0)
    );
    assert_eq!(
        size(r#"<svg width="-1" height="NaN"/>"#).natural_size(),
        (300.0, 150.0)
    );
    assert_eq!(
        size(r#"<svg width="10" viewBox="0,0 4 2"/>"#).natural_size(),
        (10.0, 5.0)
    );
    let oversized = format!("<svg>{}</svg>", " ".repeat(MAX_IMAGE_BYTES));
    for bad in [
        "",
        "plain text",
        "<html><svg/></html>",
        "<!DOCTYPE svg [<!ENTITY x '/etc/a.png'>]><svg/>",
        oversized.as_str(),
    ] {
        assert!(SvgImage::parse(bad).is_err());
    }
}

#[tokio::test]
async fn images_load_with_the_token_and_settled_answers_are_cached() {
    let server = FakeServer::start().await;
    let mut config = ClientConfig::new(server.url.clone());
    config.token = Some("secret".into());
    let client = AnvilClient::new(config).unwrap();
    let image = |git_ref: &str, path: &str| MdImage {
        repo: "anvil-ui".into(),
        git_ref: git_ref.into(),
        path: path.into(),
        width: None,
        height: None,
    };
    let calls = || server.state.rec.lock().unwrap().requests.len();

    let logo = client
        .get_image(&image(COMMIT, "a b/logo.svg"))
        .await
        .unwrap();
    assert_eq!(logo.natural_size(), (20.0, 10.0));
    {
        let r = server.state.rec.lock().unwrap();
        assert_eq!(r.auth_headers.last(), Some(&Some("Bearer secret".into())));
        assert!(r.requests.last().is_some_and(|(_, body)| {
            body.get("rest").and_then(|v| v.as_str()) == Some(&format!("{COMMIT}/a b/logo.svg"))
        }));
    }
    for path in [
        "photo.png",
        "vast.svg",
        "huge.svg",
        "missing.svg",
        "notes.txt",
    ] {
        assert!(
            client.get_image(&image(COMMIT, path)).await.is_err(),
            "{path}"
        );
        let before = calls();
        assert!(client.get_image(&image(COMMIT, path)).await.is_err());
        assert_eq!(calls(), before, "{path} is settled for this commit");
    }
    for (git_ref, path) in [(COMMIT, "busy.svg"), ("drover/issue-79", "logo.svg")] {
        drop(client.get_image(&image(git_ref, path)).await);
        let before = calls();
        drop(client.get_image(&image(git_ref, path)).await);
        assert_eq!(calls(), before + 1, "{git_ref}/{path} can still change");
    }
}
