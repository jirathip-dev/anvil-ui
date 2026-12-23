use std::sync::Arc;

use anvil_client::{
    IssueComment, MdContext, MdLinkTarget,
    markdown::display::{MdBlock, MdListItem, Run, parse_markdown},
};
use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Div, FontStyle, FontWeight, HighlightStyle, InteractiveText, ObjectFit,
    SharedString, StrikethroughStyle, StyledText, UnderlineStyle, div, img, px,
};

use crate::model::fmt::ago;
use crate::model::highlight::{SyntaxLang, highlight_line};
use crate::model::route::Route;
use crate::model::theme::Palette;

use super::AnvilApp;
use super::images::{Drawn, drawn_image};
use super::input::{InputTarget, text_field_box};
use super::style::{
    MONO_FONT, bracket_btn, card, empty_line, error_line, hsla, section_heading, styled_code_line,
};

#[must_use]
pub(crate) fn render_markdown(
    input: &str,
    md_ctx: &MdContext,
    palette: &Palette,
    id_prefix: &str,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let blocks = parse_markdown(input, md_ctx);
    let mut root = div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .text_size(px(14.))
        .max_w(px(760.0));
    for (idx, block) in blocks.iter().enumerate() {
        root = root.child(render_block(
            block,
            palette,
            &format!("{id_prefix}-b{idx}"),
            cx,
        ));
    }
    root
}

fn render_block(
    block: &MdBlock,
    palette: &Palette,
    id_prefix: &str,
    cx: &mut Context<AnvilApp>,
) -> AnyElement {
    match block {
        MdBlock::Heading { level, spans } => {
            let size = match level {
                1 => px(20.),
                2 => px(18.),
                _ => px(16.),
            };
            div()
                .flex()
                .flex_col()
                .pt(px(4.))
                .when(*level <= 2, |d| {
                    d.pb(px(5.)).border_b_1().border_color(hsla(palette.line))
                })
                .text_size(size)
                .font_weight(FontWeight::BOLD)
                .child(render_spans(spans, palette, id_prefix, cx))
                .into_any_element()
        }
        MdBlock::Paragraph(spans) => render_spans(spans, palette, id_prefix, cx).into_any_element(),
        MdBlock::Blockquote(spans) => div()
            .pl(px(10.0))
            .border_l_2()
            .border_color(hsla(palette.edge))
            .text_color(hsla(palette.mute))
            .child(render_spans(spans, palette, id_prefix, cx))
            .into_any_element(),
        MdBlock::CodeBlock { lang, code } => {
            render_code_block(lang, code, palette).into_any_element()
        }
        MdBlock::List { ordered, items } => {
            render_list_block(*ordered, items, palette, id_prefix, cx).into_any_element()
        }
        MdBlock::Table { headers, rows } => {
            render_table_block(headers, rows, palette, id_prefix, cx).into_any_element()
        }
        MdBlock::Rule => div()
            .w_full()
            .h(px(1.0))
            .my(px(4.0))
            .bg(hsla(palette.line))
            .into_any_element(),
    }
}

fn render_table_block(
    headers: &[Vec<Run>],
    rows: &[Vec<Vec<Run>>],
    palette: &Palette,
    id_prefix: &str,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let mut table = div()
        .w_full()
        .flex()
        .flex_col()
        .border_1()
        .border_color(hsla(palette.line))
        .rounded(px(4.0));
    let mut header_row = div()
        .flex()
        .flex_row()
        .bg(hsla(palette.card))
        .border_b_1()
        .border_color(hsla(palette.line));
    for (ci, cell) in headers.iter().enumerate() {
        header_row = header_row.child(
            div()
                .flex_1()
                .px(px(8.0))
                .py(px(4.0))
                .font_weight(FontWeight::BOLD)
                .child(render_spans(
                    cell,
                    palette,
                    &format!("{id_prefix}-th{ci}"),
                    cx,
                )),
        );
    }
    table = table.child(header_row);
    for (ri, row) in rows.iter().enumerate() {
        let mut rdiv = div()
            .flex()
            .flex_row()
            .border_b_1()
            .border_color(hsla(palette.line));
        for (ci, cell) in row.iter().enumerate() {
            rdiv = rdiv.child(div().flex_1().px(px(8.0)).py(px(4.0)).child(render_spans(
                cell,
                palette,
                &format!("{id_prefix}-r{ri}c{ci}"),
                cx,
            )));
        }
        table = table.child(rdiv);
    }
    table
}

fn render_list_block(
    ordered: bool,
    items: &[MdListItem],
    palette: &Palette,
    id_prefix: &str,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let mut list = div().flex().flex_col().gap(px(4.0)).pl(px(8.0));
    for (i, item) in items.iter().enumerate() {
        let bullet = match item.checked {
            Some(true) => "[x]".to_owned(),
            Some(false) => "[ ]".to_owned(),
            None if ordered => format!("{}.", i + 1),
            None => "•".to_owned(),
        };
        list = list.child(
            div()
                .flex()
                .flex_row()
                .gap(px(6.0))
                .child(div().text_color(hsla(palette.mute)).child(bullet))
                .child(render_spans(
                    &item.spans,
                    palette,
                    &format!("{id_prefix}-i{i}"),
                    cx,
                )),
        );
    }
    list
}

fn render_code_block(lang: &str, code: &str, palette: &Palette) -> Div {
    let syntax = SyntaxLang::from_path_or_tag(lang);
    let mut box_el = div()
        .w_full()
        .p(px(10.0))
        .rounded(px(6.0))
        .bg(hsla(palette.card))
        .border_1()
        .border_color(hsla(palette.line))
        .flex()
        .flex_col()
        .gap(px(1.0))
        .font_family(MONO_FONT)
        .text_size(px(12.0));
    for line in code.lines() {
        let spans = highlight_line(syntax, line);
        box_el = box_el.child(styled_code_line(line, &spans, palette, None));
    }
    box_el
}

fn render_spans(spans: &[Run], palette: &Palette, id: &str, cx: &mut Context<AnvilApp>) -> Div {
    let images: Vec<Option<Drawn>> = spans
        .iter()
        .map(|s| s.image.as_ref().and_then(|image| drawn_image(image, cx)))
        .collect();
    let body = div().min_w(px(0.)).flex_1();
    if images.iter().all(Option::is_none) {
        return body.child(render_text(spans, palette, id, cx));
    }
    let mut row = body.flex().flex_row().flex_wrap().items_center();
    for (i, (span, drawn)) in spans.iter().zip(images).enumerate() {
        if let Some(drawn) = drawn {
            row = row.child(render_image(&drawn, span, &format!("{id}-m{i}"), cx));
            continue;
        }
        for (w, word) in words(&span.text).into_iter().enumerate() {
            if word == "\n" {
                row = row.child(div().w_full().h(px(0.)));
                continue;
            }
            let part = Run {
                text: word.to_owned(),
                ..span.clone()
            };
            row = row.child(div().flex_none().max_w_full().child(render_text(
                &[part],
                palette,
                &format!("{id}-m{i}w{w}"),
                cx,
            )));
        }
    }
    row
}

fn words(text: &str) -> Vec<&str> {
    text.split_inclusive(['\n', ' '])
        .flat_map(|word| match word.strip_suffix('\n') {
            Some(rest) => [rest, "\n"],
            None => [word, ""],
        })
        .filter(|word| !word.is_empty())
        .collect()
}

fn render_image(drawn: &Drawn, span: &Run, id: &str, cx: &mut Context<AnvilApp>) -> AnyElement {
    let picture = img(Arc::clone(&drawn.raster))
        .w(px(drawn.width))
        .h(px(drawn.height))
        .max_w_full()
        .object_fit(ObjectFit::Contain);
    let Some(target) = span.target.clone() else {
        return picture.into_any_element();
    };
    let app = cx.weak_entity();
    div()
        .id(SharedString::from(id.to_owned()))
        .max_w_full()
        .cursor_pointer()
        .child(picture)
        .on_click(move |_, _, cx| open_target(&target, &app, cx))
        .into_any_element()
}

fn open_target(target: &MdLinkTarget, app: &gpui::WeakEntity<AnvilApp>, cx: &mut gpui::App) {
    match target {
        MdLinkTarget::External(url) => cx.open_url(url),
        MdLinkTarget::Fragment(_) => {}
        other => {
            if let Some(route) = Route::from_md_link(other) {
                drop(app.update(cx, |this, cx| this.navigate_from_content(route, cx)));
            }
        }
    }
}

fn render_text(
    spans: &[Run],
    palette: &Palette,
    id: &str,
    cx: &mut Context<AnvilApp>,
) -> Paragraph {
    let mut text = String::new();
    let mut highlights = Vec::new();
    let mut targets = Vec::new();
    let mut ranges = Vec::new();
    for span in spans.iter().filter(|s| !s.text.is_empty()) {
        let start = text.len();
        text.push_str(&span.text);
        let range = start..text.len();
        let mut style = HighlightStyle {
            font_weight: span.emphasis.bold.then_some(FontWeight::BOLD),
            font_style: span.emphasis.italic.then_some(FontStyle::Italic),
            strikethrough: span.emphasis.strike.then(|| StrikethroughStyle {
                thickness: px(1.),
                color: None,
            }),
            background_color: span.code.then(|| hsla(palette.card)),
            color: span.code.then(|| hsla(palette.info)),
            ..Default::default()
        };
        if let Some(target) = &span.target {
            style.color = Some(hsla(palette.link));
            style.underline = Some(UnderlineStyle {
                thickness: px(1.),
                ..Default::default()
            });
            ranges.push(range);
            targets.push(target.clone());
        }
        highlights.push((span.text.len(), style, span.code));
    }
    Paragraph {
        text,
        highlights,
        targets,
        ranges,
        app: cx.weak_entity(),
        id: SharedString::from(id.to_owned()),
    }
}

#[derive(IntoElement)]
struct Paragraph {
    text: String,
    highlights: Vec<(usize, HighlightStyle, bool)>,
    targets: Vec<MdLinkTarget>,
    ranges: Vec<std::ops::Range<usize>>,
    app: gpui::WeakEntity<AnvilApp>,
    id: SharedString,
}

fn render_one_span(
    base: &gpui::TextStyle,
    len: usize,
    style: HighlightStyle,
    code: bool,
) -> gpui::TextRun {
    let mut styled = base.clone().highlight(style);
    if code {
        styled.font_family = MONO_FONT.into();
    }
    styled.to_run(len)
}

impl RenderOnce for Paragraph {
    fn render(self, window: &mut gpui::Window, _: &mut gpui::App) -> impl IntoElement {
        let Self {
            text,
            highlights,
            targets,
            ranges,
            app,
            id,
        } = self;
        let base = window.text_style();
        let runs = highlights
            .into_iter()
            .map(|(len, style, code)| render_one_span(&base, len, style, code))
            .collect();
        let words = StyledText::new(text).with_runs(runs);
        let line = div().w_full();
        if targets.is_empty() {
            return line.child(words);
        }
        line.child(
            InteractiveText::new(id, words).on_click(ranges, move |index, _, cx| {
                if let Some(target) = targets.get(index) {
                    open_target(target, &app, cx);
                }
            }),
        )
    }
}

#[must_use]
pub(crate) fn render_comment_card(
    comment: &IssueComment,
    md_ctx: &MdContext,
    palette: &Palette,
    now_secs: i64,
    id_prefix: &str,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let header = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .pb(px(6.0))
        .mb(px(8.0))
        .border_b_1()
        .border_color(hsla(palette.line))
        .text_size(px(12.0))
        .child(
            div()
                .font_weight(FontWeight::BOLD)
                .text_color(hsla(palette.fg))
                .child(comment.author.clone()),
        )
        .child(
            div()
                .text_color(hsla(palette.mute))
                .child(ago(comment.created_at, now_secs)),
        );
    card(palette, false).child(header).child(render_markdown(
        &comment.body,
        md_ctx,
        palette,
        id_prefix,
        cx,
    ))
}

#[must_use]
pub(crate) fn render_md_composer(
    app: &AnvilApp,
    draft_key: &str,
    placeholder: &str,
    md_ctx: &MdContext,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let preview = app.ui.is_preview(draft_key);
    let value = app.ui.draft(draft_key).to_owned();
    let target = InputTarget::Draft {
        key: draft_key.to_owned(),
        multiline: true,
    };
    let focused = app.active_input.as_ref() == Some(&target);
    let tabs = render_md_composer_tabs(draft_key, preview, palette, cx);

    let body: AnyElement = if preview {
        if value.trim().is_empty() {
            empty_line("nothing to preview", palette)
        } else {
            card(palette, false)
                .child(render_markdown(
                    &value,
                    md_ctx,
                    palette,
                    &format!("prev-{draft_key}"),
                    cx,
                ))
                .into_any_element()
        }
    } else {
        text_field_box(
            format!("md-box-{draft_key}"),
            &value,
            placeholder,
            focused,
            true,
            false,
            palette,
        )
        .on_click(cx.listener(move |this, _, _, cx| {
            this.focus_input(target.clone(), cx);
        }))
        .into_any_element()
    };

    div().flex().flex_col().child(tabs).child(body)
}

fn render_md_composer_tabs(
    draft_key: &str,
    preview: bool,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let key_write = draft_key.to_owned();
    let key_preview = draft_key.to_owned();
    div()
        .flex()
        .flex_row()
        .gap(px(6.0))
        .mb(px(6.0))
        .child(
            bracket_btn(
                format!("md-w-{draft_key}"),
                "write",
                palette,
                !preview,
                false,
                false,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.ui.set_preview(key_write.clone(), false);
                cx.notify();
            })),
        )
        .child(
            bracket_btn(
                format!("md-p-{draft_key}"),
                "preview",
                palette,
                preview,
                false,
                false,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.ui.set_preview(key_preview.clone(), true);
                cx.notify();
            })),
        )
}

#[must_use]
pub(crate) fn comment_composer_shell(
    app: &AnvilApp,
    draft_key: &str,
    error_message: Option<&str>,
    md_ctx: &MdContext,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let mut box_el = div()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(section_heading("add a comment", palette))
        .child(render_md_composer(
            app,
            draft_key,
            "leave a comment… (⌘↵ to submit)",
            md_ctx,
            palette,
            cx,
        ));
    if let Some(msg) = error_message {
        box_el = box_el.child(error_line(msg.to_owned(), palette));
    }
    box_el
}

#[cfg(test)]
mod tests {
    use gpui::{Styled, TextStyle};

    use crate::model::config::SchemeChoice;
    use crate::model::theme::Palette;

    use super::super::style::{MONO_FONT, UI_FONT, bracket_btn, card, pill};
    use super::{render_code_block, render_one_span, words};

    #[test]
    fn text_beside_an_image_wraps_by_word_and_keeps_line_breaks() {
        assert_eq!(
            words(" anvil ui\nnext"),
            [" ", "anvil ", "ui", "\n", "next"]
        );
        assert_eq!(words("").len(), 0);
    }

    #[test]
    fn inline_code_inherits_heading_weight_and_uses_mono_with_byte_lengths() {
        let base = TextStyle {
            font_weight: gpui::FontWeight::BOLD,
            ..TextStyle::default()
        };
        let inline = render_one_span(&base, "λ".len(), gpui::HighlightStyle::default(), true);
        let ordinary = render_one_span(&base, 1, gpui::HighlightStyle::default(), false);
        assert_eq!(inline.font.family.as_ref(), MONO_FONT);
        assert_eq!(inline.font.weight, gpui::FontWeight::BOLD);
        assert_eq!(inline.len, 2);
        assert_eq!(ordinary.font.family.as_ref(), UI_FONT);
    }

    #[test]
    fn gpui_code_block_uses_mono_and_controls_inherit_system_sans() {
        assert_eq!(TextStyle::default().font_family.as_ref(), UI_FONT);
        assert_ne!(UI_FONT, MONO_FONT);

        let palette = Palette::resolve(SchemeChoice::CleanLight, false);
        let mut code_box = render_code_block("rs", "fn main() {}", &palette);
        assert_eq!(
            code_box
                .style()
                .text
                .font_family
                .as_ref()
                .map(AsRef::as_ref),
            Some(MONO_FONT),
            "markdown code blocks must resolve to MONO_FONT"
        );

        let mut btn = bracket_btn("test-btn", "open", &palette, false, false, false);
        assert_eq!(
            btn.style().text.font_family,
            None,
            "ordinary buttons must inherit root UI_FONT instead of overriding with MONO_FONT"
        );

        let mut surface = card(&palette, false);
        assert_eq!(surface.style().text.font_family, None);

        let mut badge = pill("open", super::super::style::hsla(palette.ok));
        assert_eq!(badge.style().text.font_family, None);
    }
}
