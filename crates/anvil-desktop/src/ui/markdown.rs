//! GPUI renderer for parsed [`anvil_client::markdown`] blocks with syntax-highlighted code fences.

use anvil_client::{
    IssueComment, MdBlock, MdContext, MdLinkTarget, MdListItem, MdSpan, parse_markdown,
};
use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, SharedString, div, px};

use crate::model::fmt::ago;
use crate::model::highlight::{SyntaxLang, highlight_line};
use crate::model::route::Route;
use crate::model::theme::Palette;

use super::AnvilApp;
use super::input::{InputTarget, text_field_box};
use super::style::{
    MONO_FONT, bracket_btn, card, empty_line, error_line, hsla, section_heading, styled_code_line,
};

/// Parses and renders Markdown into a vertical GPUI element tree.
#[must_use]
pub(crate) fn render_markdown(
    input: &str,
    md_ctx: &MdContext,
    palette: &Palette,
    id_prefix: &str,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let blocks = parse_markdown(input, md_ctx);
    let mut root = div().flex().flex_col().gap(px(8.0)).max_w(px(760.0));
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
                1 => px(15.0),
                2 => px(14.0),
                _ => px(13.0),
            };
            let prefix = "#".repeat(usize::from(*level));
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(4.0))
                .text_size(size)
                .font_weight(FontWeight::BOLD)
                .child(div().text_color(hsla(palette.mute)).child(prefix))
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
    headers: &[Vec<MdSpan>],
    rows: &[Vec<Vec<MdSpan>>],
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

fn render_spans(
    spans: &[MdSpan],
    palette: &Palette,
    id_prefix: &str,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let mut row = div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_baseline()
        .gap(px(2.0))
        .text_size(px(13.0));
    for (idx, span) in spans.iter().enumerate() {
        row = row.child(render_one_span(
            span,
            palette,
            &format!("{id_prefix}-s{idx}"),
            cx,
        ));
    }
    row
}

fn render_one_span(
    span: &MdSpan,
    palette: &Palette,
    id: &str,
    cx: &mut Context<AnvilApp>,
) -> AnyElement {
    match span {
        MdSpan::Text(t) => div().child(t.clone()).into_any_element(),
        MdSpan::Bold(t) => div()
            .font_weight(FontWeight::BOLD)
            .child(t.clone())
            .into_any_element(),
        MdSpan::Italic(t) => div().italic().child(t.clone()).into_any_element(),
        MdSpan::Strikethrough(t) => div()
            .line_through()
            .text_color(hsla(palette.mute))
            .child(t.clone())
            .into_any_element(),
        MdSpan::Code(t) => div()
            .px(px(4.0))
            .rounded(px(3.0))
            .bg(hsla(palette.card))
            .font_family(MONO_FONT)
            .text_color(hsla(palette.info))
            .child(t.clone())
            .into_any_element(),
        MdSpan::Link { label, target } => {
            let target = target.clone();
            div()
                .id(SharedString::from(id.to_owned()))
                .text_color(hsla(palette.link))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _window, cx| match &target {
                    MdLinkTarget::External(url) => cx.open_url(url),
                    MdLinkTarget::Fragment(_) => {}
                    other => {
                        if let Some(route) = Route::from_md_link(other) {
                            this.navigate(route, cx);
                        }
                    }
                }))
                .child(label.clone())
                .into_any_element()
        }
    }
}

/// Renders one general comment card (author, relative timestamp, rendered markdown body).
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

/// Renders a markdown composer with `[write]` / `[preview]` tabs and either an editable multiline
/// text box or a rendered markdown preview.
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

/// Renders the shared `"add a comment"` heading, markdown composer, and optional error line.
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
    use super::render_code_block;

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
