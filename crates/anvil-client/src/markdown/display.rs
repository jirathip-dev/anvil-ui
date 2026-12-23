use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

use super::image::{Piece, has_img_tag, pieces, resolve_image};
use super::{MdContext, MdImage, MdImageSource, MdLinkTarget, MdSpan, resolve_link_target};

pub type MdBlock = super::MdBlock<Run>;
pub type MdListItem = super::MdListItem<Run>;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Emphasis {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Run {
    pub text: String,
    pub emphasis: Emphasis,
    pub code: bool,
    pub target: Option<MdLinkTarget>,
    /// Image to draw in place of `text`, which holds its alt text for when it cannot be drawn.
    pub image: Option<MdImage>,
}

impl Run {
    fn with_image(mut self, alt: String, source: MdImageSource) -> Option<Self> {
        self.text = alt;
        match source {
            MdImageSource::Repo(image) => self.image = Some(image),
            _ if self.text.is_empty() => return None,
            MdImageSource::External(url) => {
                self.target.get_or_insert(MdLinkTarget::External(url));
            }
            MdImageSource::Blocked => {}
        }
        Some(self)
    }
}

/// Preserve the forge's validated link boundaries and resolve nested formatting once for all clients.
#[must_use]
pub fn parse_markdown(input: &str, ctx: &MdContext) -> Vec<MdBlock> {
    let rows = |cells: Vec<Vec<MdSpan>>| cells.into_iter().map(|cell| runs(cell, ctx)).collect();
    super::parse_markdown(input, ctx)
        .into_iter()
        .map(|block| match block {
            super::MdBlock::Heading { level, spans } => MdBlock::Heading {
                level,
                spans: runs(spans, ctx),
            },
            super::MdBlock::Paragraph(s) => MdBlock::Paragraph(runs(s, ctx)),
            super::MdBlock::Blockquote(s) => MdBlock::Blockquote(runs(s, ctx)),
            super::MdBlock::CodeBlock { lang, code } => MdBlock::CodeBlock { lang, code },
            super::MdBlock::List { ordered, items } => MdBlock::List {
                ordered,
                items: items
                    .into_iter()
                    .map(|item| MdListItem {
                        checked: item.checked,
                        spans: runs(item.spans, ctx),
                    })
                    .collect(),
            },
            super::MdBlock::Table {
                headers,
                rows: body,
            } => MdBlock::Table {
                headers: rows(headers),
                rows: body.into_iter().map(rows).collect(),
            },
            super::MdBlock::Rule => MdBlock::Rule,
        })
        .collect()
}

fn runs(spans: Vec<MdSpan>, ctx: &MdContext) -> Vec<Run> {
    let mut out = Vec::with_capacity(spans.len());
    for span in spans {
        let mut run = Run::default();
        let span = match span {
            MdSpan::Image { alt, source } => {
                out.extend(run.with_image(alt, source));
                continue;
            }
            other => other,
        };
        let styled = match &span {
            MdSpan::Text(_) | MdSpan::Code(_) => false,
            MdSpan::Link { label, .. } => !super::has_allowed_scheme(label),
            _ => true,
        };
        run.text = match span {
            MdSpan::Text(text) => text,
            MdSpan::Bold(text) => {
                run.emphasis.bold = true;
                text
            }
            MdSpan::Italic(text) => {
                run.emphasis.italic = true;
                text
            }
            MdSpan::Strikethrough(text) => {
                run.emphasis.strike = true;
                text
            }
            MdSpan::Code(text) => {
                run.code = true;
                text
            }
            MdSpan::Link { label, target } => {
                run.target = Some(target);
                label
            }
            MdSpan::Image { alt, .. } => alt,
        };
        if styled
            && (run.text.contains(['*', '_', '~', '\x60', '[']) || has_img_tag(&run.text))
            && let Some(parts) = nested(&run, ctx).or_else(|| images_only(&run, ctx))
        {
            out.extend(parts);
        } else {
            out.push(run);
        }
    }
    out
}

fn split_images(outer: &Run, text: &str, ctx: &MdContext) -> (Vec<Run>, bool) {
    let mut found = false;
    let mut out = Vec::new();
    for piece in pieces(text, ctx) {
        match piece {
            Piece::Text(text) => out.push(Run {
                text: text.to_owned(),
                ..outer.clone()
            }),
            Piece::Image { alt, source } => {
                found = true;
                out.extend(outer.clone().with_image(alt, source));
            }
        }
    }
    (out, found)
}

fn images_only(outer: &Run, ctx: &MdContext) -> Option<Vec<Run>> {
    let (out, found) = split_images(outer, &outer.text, ctx);
    found.then_some(out)
}

fn nested(outer: &Run, ctx: &MdContext) -> Option<Vec<Run>> {
    let mut out = Vec::new();
    let mut stack = Vec::new();
    let mut style = outer.emphasis.clone();
    let mut target = outer.target.clone();
    let mut link_parts = 0;
    let (mut changed, mut drew_image) = (false, false);
    let mut events = Parser::new_ext(&outer.text, Options::ENABLE_STRIKETHROUGH);
    while let Some(event) = events.next() {
        let run = Run {
            emphasis: style.clone(),
            target: target.clone(),
            code: matches!(event, Event::Code(_)),
            ..Run::default()
        };
        let text = match event {
            Event::Start(Tag::Paragraph | Tag::HtmlBlock)
            | Event::End(TagEnd::Paragraph | TagEnd::HtmlBlock) => continue,
            Event::Start(Tag::Image { dest_url, .. }) => {
                let alt = image_alt(&mut events);
                out.extend(run.with_image(alt, resolve_image(&dest_url, None, None, ctx)));
                drew_image = true;
                continue;
            }
            Event::Html(html) | Event::InlineHtml(html) => {
                let (parts, found) = split_images(&run, &html, ctx);
                out.extend(parts);
                drew_image |= found;
                continue;
            }
            Event::Start(Tag::Link { dest_url, .. }) if outer.target.is_none() => {
                target = Some(resolve_link_target(&dest_url, ctx)?);
                changed = true;
                continue;
            }
            Event::End(TagEnd::Link) => {
                target = None;
                continue;
            }
            Event::Start(tag) => {
                stack.push(style.clone());
                apply_style(&mut style, &tag)?;
                changed = true;
                continue;
            }
            Event::End(_) => {
                style = stack.pop()?;
                continue;
            }
            Event::Text(s) | Event::Code(s) => s.into_string(),
            Event::HardBreak | Event::SoftBreak => "\n".to_owned(),
            _ => return None,
        };
        changed |= run.code;
        link_parts += usize::from(run.target.is_some());
        if link_parts > 64 {
            return None;
        }
        out.push(Run { text, ..run });
    }
    (drew_image || (changed && !out.is_empty())).then_some(out)
}

fn apply_style(style: &mut Emphasis, tag: &Tag<'_>) -> Option<()> {
    match tag {
        Tag::Strong => style.bold = true,
        Tag::Emphasis => style.italic = true,
        Tag::Strikethrough => style.strike = true,
        _ => return None,
    }
    Some(())
}

fn image_alt(events: &mut Parser<'_>) -> String {
    let mut alt = String::new();
    let mut depth = 1;
    for event in events {
        match event {
            Event::Start(Tag::Image { .. }) => depth += 1,
            Event::End(TagEnd::Image) => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            Event::Text(text) | Event::Code(text) => alt.push_str(&text),
            Event::SoftBreak | Event::HardBreak => alt.push(' '),
            _ => {}
        }
    }
    alt
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_formatting_keeps_code_literal_and_routes_links_through_the_forge()
    -> Result<(), &'static str> {
        let ctx = MdContext {
            repo: Some("atlas".into()),
            git_ref: Some("topic".into()),
            ..MdContext::default()
        };
        let blocks = parse_markdown(
            "**Fix _nested_ \x60#23\x60 [source](src/lib.rs#L4)** [**notes**](docs.md)",
            &ctx,
        );
        let [MdBlock::Paragraph(parts)] = blocks.as_slice() else {
            return Err("expected one paragraph");
        };
        assert!(
            parts
                .iter()
                .any(|s| s.emphasis.bold && s.emphasis.italic && s.text == "nested")
        );
        assert!(
            parts
                .iter()
                .any(|s| s.emphasis.bold && s.code && s.text == "#23" && s.target.is_none())
        );
        assert!(parts.iter().any(|s| s.emphasis.bold
            && s.text == "source"
            && matches!(&s.target, Some(MdLinkTarget::Blob { line: Some(4), .. }))));
        assert!(
            parts
                .iter()
                .any(|s| s.emphasis.bold && s.text == "notes" && s.target.is_some())
        );
        Ok(())
    }

    #[test]
    fn shared_closing_markers_can_end_both_emphasis_levels() -> Result<(), &'static str> {
        let blocks = parse_markdown("***one*** **two *three***", &MdContext::default());
        let [MdBlock::Paragraph(parts)] = blocks.as_slice() else {
            return Err("expected a paragraph");
        };
        assert_eq!(
            parts.iter().map(|s| s.text.as_str()).collect::<String>(),
            "one two three"
        );
        for word in ["one", "three"] {
            assert!(
                parts
                    .iter()
                    .any(|s| s.emphasis.bold && s.emphasis.italic && s.text == word)
            );
        }
        Ok(())
    }

    fn paragraph(text: &str) -> Result<Vec<Run>, &'static str> {
        match parse_markdown(text, &MdContext::default()).as_slice() {
            [MdBlock::Paragraph(parts)] => Ok(parts.clone()),
            _ => Err("expected one paragraph"),
        }
    }

    #[test]
    fn delimiters_close_after_nested_emphasis_and_code_spans() -> Result<(), &'static str> {
        let parts = paragraph("*outer **bold** end*")?;
        assert_eq!(
            parts.iter().map(|s| s.text.as_str()).collect::<String>(),
            "outer bold end"
        );
        assert!(parts.iter().all(|s| s.emphasis.italic));
        assert!(parts.iter().any(|s| s.emphasis.bold && s.text == "bold"));

        let parts = paragraph("**use \x60a ** #23\x60 now**")?;
        assert_eq!(
            parts.iter().map(|s| s.text.as_str()).collect::<String>(),
            "use a ** #23 now"
        );
        assert!(parts.iter().all(|s| s.emphasis.bold && s.target.is_none()));
        assert!(parts.iter().any(|s| s.code && s.text == "a ** #23"));
        Ok(())
    }

    #[test]
    fn unmatched_emphasis_keeps_code_spans_literal() -> Result<(), &'static str> {
        let ctx = MdContext {
            repo: Some("atlas".into()),
            ..MdContext::default()
        };
        for text in [
            "**before \x60literal ** #42\x60 after",
            "**before \x60literal ** #42\x60 after \x60",
        ] {
            let blocks = parse_markdown(text, &ctx);
            let [MdBlock::Paragraph(parts)] = blocks.as_slice() else {
                return Err("expected one paragraph");
            };
            assert!(parts.iter().all(|s| s.target.is_none() && !s.emphasis.bold));
            assert!(parts.iter().any(|s| s.code && s.text == "literal ** #42"));
        }
        Ok(())
    }

    #[test]
    fn outer_emphasis_skips_validated_link_labels() -> Result<(), &'static str> {
        let parts = paragraph("**use [**bold**](https://example.org) here**")?;
        assert_eq!(
            parts.iter().map(|s| s.text.as_str()).collect::<String>(),
            "use bold here"
        );
        assert!(parts.iter().all(|s| s.emphasis.bold));
        assert!(parts.iter().any(|s| s.text == "bold"
            && matches!(&s.target, Some(MdLinkTarget::External(url)) if url == "https://example.org")));
        assert!(parts.iter().all(|s| s.text == "bold" || s.target.is_none()));
        Ok(())
    }

    #[test]
    fn asymmetric_closing_runs_keep_both_emphasis_levels() -> Result<(), &'static str> {
        let parts = paragraph("***Hello** world*")?;
        assert_eq!(
            parts.iter().map(|s| s.text.as_str()).collect::<String>(),
            "Hello world"
        );
        assert!(parts.iter().all(|s| s.emphasis.italic));
        assert!(parts.iter().any(|s| s.emphasis.bold && s.text == "Hello"));
        assert!(parts.iter().any(|s| !s.emphasis.bold && s.text == " world"));
        let parts = paragraph("***Hello* world**")?;
        assert!(parts.iter().all(|s| s.emphasis.bold));
        assert!(parts.iter().any(|s| s.emphasis.italic && s.text == "Hello"));
        Ok(())
    }

    #[test]
    fn url_labels_stay_literal() -> Result<(), &'static str> {
        let parts = paragraph("<https://example.com/a~~hidden~~b>")?;
        let [part] = parts.as_slice() else {
            return Err("expected one link run");
        };
        assert_eq!(part.text, "https://example.com/a~~hidden~~b");
        assert_eq!(part.emphasis, Emphasis::default());
        assert!(matches!(
            &part.target,
            Some(MdLinkTarget::External(url)) if url == "https://example.com/a~~hidden~~b"
        ));
        Ok(())
    }

    #[test]
    fn long_formatted_link_labels_fall_back_to_one_destination() {
        let label = "*more* ".repeat(150);
        let text = format!("[{label}](https://example.org)");
        let blocks = parse_markdown(&text, &MdContext::default());
        assert!(
            matches!(blocks.as_slice(), [MdBlock::Paragraph(parts)] if matches!(parts.as_slice(), [part] if part.target.is_some()))
        );
    }

    #[test]
    fn nested_unsafe_targets_are_never_clickable() {
        let spans = runs(
            vec![MdSpan::Bold("[click](javascript:alert(1))".into())],
            &MdContext::default(),
        );
        assert!(spans.iter().all(|run| run.target.is_none()));
    }
}
