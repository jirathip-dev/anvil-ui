//! Syntax-highlighted GPUI diff viewer supporting unified & split modes, word-level emphasis,
//! collapsible files, and inline PR diff comment threads + composers.

use std::collections::BTreeMap;

use anvil_client::{
    DiffFile, DiffFileStatus, DiffHunk, DiffLine, DiffLineKind, IssueComment, LineAnchor,
    MdContext, anchor_of, diff_totals, file_line_count, split_rows,
};
use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, SharedString, div, px};

use crate::model::config::DiffMode;
use crate::model::controller::{BusyAction, inline_comment_draft_key};
use crate::model::fmt::{ago, format_count};
use crate::model::highlight::{SyntaxLang, highlight_diff_line};
use crate::model::theme::Palette;

use super::AnvilApp;
use super::markdown::{render_markdown, render_md_composer};
use super::style::{
    MONO_FONT, bracket_btn, card, empty_line, error_line, hsla, pill, styled_code_line,
};

/// Inline comment rendering context passed into [`render_diff_files`] for PR files tabs.
pub struct InlineDiffContext<'a> {
    pub repo: &'a str,
    pub pr_number: u64,
    pub comments_by_line: &'a BTreeMap<String, Vec<IssueComment>>,
    pub can_add: bool,
    pub target_comment: Option<i64>,
    pub md_ctx: &'a MdContext,
}

/// Renders the diff summary bar, unified/split switcher, truncation banner, and file cards.
#[must_use]
pub(crate) fn render_diff_files(
    app: &AnvilApp,
    files: &[DiffFile],
    truncated: bool,
    inline: Option<&InlineDiffContext<'_>>,
    palette: &Palette,
    now_secs: i64,
    cx: &mut Context<AnvilApp>,
) -> Div {
    if files.is_empty() {
        return div().child(empty_line("no changes", palette));
    }
    let mode = app.ui.prefs.diff;
    let mut root = div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(render_diff_header(files, mode, palette, cx));
    if truncated {
        root = root.child(
            card(palette, true)
                .text_size(px(12.0))
                .text_color(hsla(palette.warn))
                .child("diff truncated by the server"),
        );
    }
    for (idx, file) in files.iter().enumerate() {
        root = root.child(render_file_section(
            app, file, idx, mode, inline, palette, now_secs, cx,
        ));
    }
    root
}

fn render_diff_header(
    files: &[DiffFile],
    mode: DiffMode,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let (total_add, total_del) = diff_totals(files);
    let file_word = if files.len() == 1 { "file" } else { "files" };
    let stats = div()
        .flex()
        .flex_row()
        .gap(px(8.0))
        .text_size(px(12.0))
        .child(
            div()
                .text_color(hsla(palette.mute))
                .child(format!("{} {file_word} ·", files.len())),
        )
        .child(
            div()
                .text_color(hsla(palette.ok))
                .child(format!("+{}", format_count(total_add))),
        )
        .child(
            div()
                .text_color(hsla(palette.bad))
                .child(format!("−{}", format_count(total_del))),
        );
    let toggle = div()
        .flex()
        .flex_row()
        .gap(px(4.0))
        .child(
            bracket_btn(
                "diff-unified",
                "unified",
                palette,
                mode == DiffMode::Unified,
                false,
                false,
            )
            .on_click(cx.listener(|this, _, _, cx| this.set_diff_mode(DiffMode::Unified, cx))),
        )
        .child(
            bracket_btn(
                "diff-split",
                "split",
                palette,
                mode == DiffMode::Split,
                false,
                false,
            )
            .on_click(cx.listener(|this, _, _, cx| this.set_diff_mode(DiffMode::Split, cx))),
        );
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .mb(px(10.0))
        .child(stats)
        .child(toggle)
}

#[allow(
    clippy::too_many_arguments,
    reason = "diff section needs file, mode, inline ctx, palette, clock"
)]
fn render_file_section(
    app: &AnvilApp,
    file: &DiffFile,
    idx: usize,
    mode: DiffMode,
    inline: Option<&InlineDiffContext<'_>>,
    palette: &Palette,
    now_secs: i64,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let lines = file_line_count(file);
    let force_open = inline.is_some_and(|ctx| file_has_target_comment(file, ctx));
    let is_open = app.ui.is_diff_file_open(&file.path, lines, force_open);
    let border = if app.ui.selected_file == idx {
        palette.accent
    } else {
        palette.edge
    };
    let mut section = div()
        .rounded(px(8.0))
        .overflow_hidden()
        .border_1()
        .border_color(hsla(border))
        .flex()
        .flex_col()
        .child(render_file_header(
            file, idx, lines, is_open, inline, palette, cx,
        ));
    if lines == 0 {
        section = section.child(
            div()
                .px(px(10.0))
                .py(px(8.0))
                .text_size(px(12.0))
                .text_color(hsla(palette.mute))
                .child(file_meta_note(file)),
        );
    } else if is_open {
        let lang = SyntaxLang::from_path_or_tag(&file.path);
        for (h_idx, hunk) in file.hunks.iter().enumerate() {
            section = section.child(render_hunk(
                app, file, hunk, idx, h_idx, mode, lang, inline, palette, now_secs, cx,
            ));
        }
        if let Some(ctx) = inline {
            section = section.child(render_stray_comments(file, ctx, palette, now_secs, cx));
        }
    }
    section
}

fn render_file_header(
    file: &DiffFile,
    idx: usize,
    lines: u64,
    is_open: bool,
    inline: Option<&InlineDiffContext<'_>>,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let left = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .child(
            div()
                .text_size(px(12.0))
                .font_weight(FontWeight::BOLD)
                .child(display_file_name(file)),
        )
        .when(file.status != DiffFileStatus::Modified, |el| {
            el.child(pill(status_label(file.status), hsla(palette.mute)))
        });
    div()
        .px(px(10.0))
        .py(px(7.0))
        .bg(hsla(palette.card))
        .border_b_1()
        .border_color(hsla(palette.line))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(left)
        .child(render_file_header_stats(
            file, idx, lines, is_open, inline, palette, cx,
        ))
}

fn render_file_header_stats(
    file: &DiffFile,
    idx: usize,
    lines: u64,
    is_open: bool,
    inline: Option<&InlineDiffContext<'_>>,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let comment_cnt = inline.map_or(0, |ctx| {
        count_file_comments(&file.path, ctx.comments_by_line)
    });
    let mut right = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .text_size(px(12.0));
    if comment_cnt > 0 {
        let noun = if comment_cnt == 1 {
            "comment"
        } else {
            "comments"
        };
        right = right.child(
            div()
                .text_color(hsla(palette.mute))
                .child(format!("{comment_cnt} {noun}")),
        );
    }
    right = right
        .child(
            div()
                .text_color(hsla(palette.ok))
                .child(format!("+{}", file.additions)),
        )
        .child(
            div()
                .text_color(hsla(palette.bad))
                .child(format!("−{}", file.deletions)),
        );
    if lines > 0 {
        let path_for_toggle = file.path.clone();
        let label = if is_open {
            "x".to_owned()
        } else {
            format!("show {} lines", format_count(lines))
        };
        right = right.child(
            bracket_btn(format!("ftog-{idx}"), label, palette, false, false, false).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.ui.toggle_diff_file(&path_for_toggle, lines);
                    cx.notify();
                }),
            ),
        );
    }
    right
}

#[allow(
    clippy::too_many_arguments,
    reason = "hunk renderer needs file, hunk, mode, lang, inline ctx"
)]
fn render_hunk(
    app: &AnvilApp,
    file: &DiffFile,
    hunk: &DiffHunk,
    file_idx: usize,
    hunk_idx: usize,
    mode: DiffMode,
    lang: SyntaxLang,
    inline: Option<&InlineDiffContext<'_>>,
    palette: &Palette,
    now_secs: i64,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let mut box_el = div().flex().flex_col().child(
        div()
            .px(px(10.0))
            .py(px(4.0))
            .bg(hsla(palette.card))
            .font_family(MONO_FONT)
            .text_size(px(11.0))
            .text_color(hsla(palette.info))
            .child(hunk.header.clone()),
    );
    match mode {
        DiffMode::Unified => {
            for (l_idx, line) in hunk.lines.iter().enumerate() {
                box_el = box_el.child(render_unified_line(
                    app, file, line, file_idx, hunk_idx, l_idx, lang, inline, palette, now_secs, cx,
                ));
            }
        }
        DiffMode::Split => {
            for (r_idx, row) in split_rows(hunk).iter().enumerate() {
                box_el = box_el.child(render_split_row(
                    app, file, row, file_idx, hunk_idx, r_idx, lang, inline, palette, now_secs, cx,
                ));
            }
        }
    }
    box_el
}

#[allow(
    clippy::too_many_arguments,
    reason = "unified diff line with syntax highlight and inline thread"
)]
fn render_unified_line(
    app: &AnvilApp,
    file: &DiffFile,
    line: &DiffLine,
    file_idx: usize,
    hunk_idx: usize,
    line_idx: usize,
    lang: SyntaxLang,
    inline: Option<&InlineDiffContext<'_>>,
    palette: &Palette,
    now_secs: i64,
    cx: &mut Context<AnvilApp>,
) -> Div {
    if line.kind == DiffLineKind::NoNewline {
        return div()
            .px(px(10.0))
            .py(px(2.0))
            .font_family(MONO_FONT)
            .text_size(px(11.0))
            .text_color(hsla(palette.mute))
            .child(line.text.clone());
    }
    let anchor = anchor_of(&file.path, line);
    let (bg, em_bg, sign, sign_color) = line_colors(line.kind, palette);
    let spans = highlight_diff_line(lang, &line.text, line.emphasis);
    let row = div()
        .w_full()
        .flex()
        .flex_row()
        .items_start()
        .font_family(MONO_FONT)
        .text_size(px(12.0))
        .bg(hsla(bg))
        .child(gutter_cell(
            line.old_line,
            anchor
                .as_ref()
                .filter(|a| a.side == anvil_client::DiffSide::Old),
            inline,
            format!("ul-{file_idx}-{hunk_idx}-{line_idx}-o"),
            palette,
            cx,
        ))
        .child(gutter_cell(
            line.new_line,
            anchor
                .as_ref()
                .filter(|a| a.side == anvil_client::DiffSide::New),
            inline,
            format!("ul-{file_idx}-{hunk_idx}-{line_idx}-n"),
            palette,
            cx,
        ))
        .child(div().w(px(18.0)).text_color(hsla(sign_color)).child(sign))
        .child(
            div()
                .flex_1()
                .overflow_x_hidden()
                .child(styled_code_line(&line.text, &spans, palette, em_bg)),
        );
    let mut wrap = div().flex().flex_col().child(row);
    if let (Some(ctx), Some(anc)) = (inline, anchor.as_ref()) {
        wrap = attach_inline_below(app, wrap, anc, ctx, palette, now_secs, cx);
    }
    wrap
}

#[allow(
    clippy::too_many_arguments,
    reason = "split diff row with syntax highlight and inline thread"
)]
fn render_split_row(
    app: &AnvilApp,
    file: &DiffFile,
    row: &anvil_client::SplitRow,
    file_idx: usize,
    hunk_idx: usize,
    row_idx: usize,
    lang: SyntaxLang,
    inline: Option<&InlineDiffContext<'_>>,
    palette: &Palette,
    now_secs: i64,
    cx: &mut Context<AnvilApp>,
) -> Div {
    if let Some(meta) = &row.meta {
        return div()
            .px(px(10.0))
            .py(px(2.0))
            .font_family(MONO_FONT)
            .text_size(px(11.0))
            .text_color(hsla(palette.mute))
            .child(meta.clone());
    }
    let left_anchor = row.left.as_ref().and_then(|l| anchor_of(&file.path, l));
    let right_anchor = row.right.as_ref().and_then(|r| anchor_of(&file.path, r));
    let split_line = div()
        .w_full()
        .flex()
        .flex_row()
        .font_family(MONO_FONT)
        .text_size(px(12.0))
        .child(render_split_half(
            row.left.as_ref(),
            true,
            left_anchor.as_ref(),
            lang,
            inline,
            format!("sl-{file_idx}-{hunk_idx}-{row_idx}-l"),
            palette,
            cx,
        ))
        .child(render_split_half(
            row.right.as_ref(),
            false,
            right_anchor.as_ref(),
            lang,
            inline,
            format!("sl-{file_idx}-{hunk_idx}-{row_idx}-r"),
            palette,
            cx,
        ));
    let mut wrap = div().flex().flex_col().child(split_line);
    if let Some(ctx) = inline {
        if row.left != row.right
            && let Some(anc) = left_anchor.as_ref()
        {
            wrap = attach_inline_below(app, wrap, anc, ctx, palette, now_secs, cx);
        }
        if let Some(anc) = right_anchor.as_ref() {
            wrap = attach_inline_below(app, wrap, anc, ctx, palette, now_secs, cx);
        }
    }
    wrap
}

#[allow(clippy::too_many_arguments, reason = "one side of a split diff row")]
fn render_split_half(
    line: Option<&DiffLine>,
    is_left: bool,
    anchor: Option<&LineAnchor>,
    lang: SyntaxLang,
    inline: Option<&InlineDiffContext<'_>>,
    id: String,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let Some(ln) = line else {
        return div()
            .w_1_2()
            .bg(hsla(palette.card))
            .border_r_1()
            .border_color(hsla(palette.line));
    };
    let (bg, em_bg, _, _) = line_colors(ln.kind, palette);
    let num = if is_left { ln.old_line } else { ln.new_line };
    let show_plus = !(is_left && ln.kind == DiffLineKind::Context);
    let spans = highlight_diff_line(lang, &ln.text, ln.emphasis);
    div()
        .w_1_2()
        .flex()
        .flex_row()
        .bg(hsla(bg))
        .when(is_left, |el| {
            el.border_r_1().border_color(hsla(palette.line))
        })
        .child(gutter_cell(
            num,
            anchor.filter(|_| show_plus),
            inline,
            id,
            palette,
            cx,
        ))
        .child(
            div()
                .flex_1()
                .overflow_x_hidden()
                .px(px(4.0))
                .child(styled_code_line(&ln.text, &spans, palette, em_bg)),
        )
}

fn gutter_cell(
    num: Option<u64>,
    anchor: Option<&LineAnchor>,
    inline: Option<&InlineDiffContext<'_>>,
    id: String,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let can_add = inline.is_some_and(|c| c.can_add) && anchor.is_some();
    let label = num.map_or_else(String::new, |n| n.to_string());
    let mut cell = div()
        .w(px(52.0))
        .px(px(4.0))
        .flex()
        .flex_row()
        .justify_between()
        .text_size(px(11.0))
        .text_color(hsla(palette.mute));
    if can_add && let Some(anc) = anchor.cloned() {
        cell = cell.child(
            div()
                .id(SharedString::from(id))
                .text_color(hsla(palette.link))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.open_inline_composer(anc.clone(), cx);
                }))
                .child("+"),
        );
    } else {
        cell = cell.child(" ");
    }
    cell.child(label)
}

fn attach_inline_below(
    app: &AnvilApp,
    mut wrap: Div,
    anchor: &LineAnchor,
    ctx: &InlineDiffContext<'_>,
    palette: &Palette,
    now_secs: i64,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let key = anchor.line_key();
    if let Some(comments) = ctx.comments_by_line.get(&key) {
        wrap = wrap.child(render_inline_thread(
            comments, ctx, false, palette, now_secs, cx,
        ));
    }
    if app.ui.inline_anchor.as_ref() == Some(anchor) {
        wrap = wrap.child(render_inline_composer(app, anchor, ctx, palette, cx));
    }
    wrap
}

fn render_inline_thread(
    comments: &[IssueComment],
    ctx: &InlineDiffContext<'_>,
    show_where: bool,
    palette: &Palette,
    now_secs: i64,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let mut box_el = div()
        .mx(px(12.0))
        .my(px(6.0))
        .p(px(10.0))
        .rounded(px(6.0))
        .bg(hsla(palette.card))
        .border_1()
        .border_color(hsla(palette.edge))
        .flex()
        .flex_col()
        .gap(px(8.0));
    for c in comments {
        let is_target = ctx.target_comment == Some(c.id);
        let where_txt = if show_where {
            format!(
                " on {} line {}",
                c.side.as_deref().unwrap_or("new"),
                c.line.unwrap_or(0)
            )
        } else {
            String::new()
        };
        box_el = box_el.child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .when(is_target, |el| {
                    el.bg(hsla(palette.hl_bg)).p(px(4.0)).rounded(px(4.0))
                })
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(hsla(palette.mute))
                        .child(format!(
                            "{}{where_txt} · {}",
                            c.author,
                            ago(c.created_at, now_secs)
                        )),
                )
                .child(render_markdown(
                    &c.body,
                    ctx.md_ctx,
                    palette,
                    &format!("ic-{}", c.id),
                    cx,
                )),
        );
    }
    box_el
}

fn render_inline_composer(
    app: &AnvilApp,
    anchor: &LineAnchor,
    ctx: &InlineDiffContext<'_>,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let draft_key = inline_comment_draft_key(ctx.repo, ctx.pr_number, anchor);
    let busy = app.ui.busy == Some(BusyAction::LineComment);
    let placeholder = format!(
        "comment on {}:{}  (⌘↵ to send)",
        anchor.file_path, anchor.line
    );
    let mut box_el = card(palette, false)
        .mx(px(12.0))
        .my(px(6.0))
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(render_md_composer(
            app,
            &draft_key,
            &placeholder,
            ctx.md_ctx,
            palette,
            cx,
        ));
    if let Some(err) = app
        .ui
        .error
        .as_ref()
        .filter(|e| e.action == BusyAction::LineComment)
    {
        box_el = box_el.child(error_line(err.message.clone(), palette));
    }
    box_el.child(render_inline_composer_actions(
        ctx.repo.to_owned(),
        ctx.pr_number,
        anchor.clone(),
        draft_key,
        busy,
        palette,
        cx,
    ))
}

fn render_inline_composer_actions(
    repo: String,
    pr_number: u64,
    anchor: LineAnchor,
    draft_key: String,
    busy: bool,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    div()
        .flex()
        .flex_row()
        .justify_end()
        .gap(px(8.0))
        .child(
            bracket_btn("lc-cancel", "cancel", palette, false, false, busy).on_click(cx.listener(
                |this, _, _, cx| {
                    this.ui.inline_anchor = None;
                    this.active_input = None;
                    cx.notify();
                },
            )),
        )
        .child(
            bracket_btn("lc-send", "comment", palette, false, false, busy).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.submit_inline_comment(
                        repo.clone(),
                        pr_number,
                        anchor.clone(),
                        draft_key.clone(),
                        cx,
                    );
                },
            )),
        )
}

fn render_stray_comments(
    file: &DiffFile,
    ctx: &InlineDiffContext<'_>,
    palette: &Palette,
    now_secs: i64,
    cx: &mut Context<AnvilApp>,
) -> AnyElement {
    let mut seen = std::collections::HashSet::new();
    for hunk in &file.hunks {
        for line in &hunk.lines {
            if let Some(a) = anchor_of(&file.path, line) {
                seen.insert(a.line_key());
            }
        }
    }
    let mut stray = Vec::new();
    for (k, list) in ctx.comments_by_line {
        if !seen.contains(k)
            && list
                .first()
                .is_some_and(|c| c.file_path.as_deref() == Some(file.path.as_str()))
        {
            stray.extend(list.iter().cloned());
        }
    }
    if stray.is_empty() {
        return div().into_any_element();
    }
    render_inline_thread(&stray, ctx, true, palette, now_secs, cx).into_any_element()
}

fn line_colors(
    kind: DiffLineKind,
    palette: &Palette,
) -> (
    crate::model::theme::RgbaColor,
    Option<crate::model::theme::RgbaColor>,
    &'static str,
    crate::model::theme::RgbaColor,
) {
    match kind {
        DiffLineKind::Add => (palette.add_bg, Some(palette.add_em_bg), "+", palette.ok),
        DiffLineKind::Del => (palette.del_bg, Some(palette.del_em_bg), "−", palette.bad),
        DiffLineKind::Context | DiffLineKind::NoNewline => (
            crate::model::theme::RgbaColor::rgba(0, 0),
            None,
            " ",
            palette.mute,
        ),
    }
}

fn display_file_name(file: &DiffFile) -> String {
    if matches!(
        file.status,
        DiffFileStatus::Renamed | DiffFileStatus::Copied
    ) && let (Some(old), Some(new)) = (&file.old_path, &file.new_path)
        && old != new
    {
        return format!("{old} → {new}");
    }
    file.path.clone()
}

const fn status_label(status: DiffFileStatus) -> &'static str {
    match status {
        DiffFileStatus::Added => "added",
        DiffFileStatus::Modified => "modified",
        DiffFileStatus::Deleted => "deleted",
        DiffFileStatus::Renamed => "renamed",
        DiffFileStatus::Copied => "copied",
        DiffFileStatus::Mode => "mode",
    }
}

fn file_meta_note(file: &DiffFile) -> String {
    if file.binary {
        return "binary file".to_owned();
    }
    match file.status {
        DiffFileStatus::Mode => format!(
            "mode {} → {}",
            file.old_mode.as_deref().unwrap_or(""),
            file.new_mode.as_deref().unwrap_or("")
        ),
        DiffFileStatus::Renamed => "renamed without changes".to_owned(),
        DiffFileStatus::Added => "empty file added".to_owned(),
        DiffFileStatus::Deleted => "empty file deleted".to_owned(),
        DiffFileStatus::Modified | DiffFileStatus::Copied => "no changes".to_owned(),
    }
}

fn file_has_target_comment(file: &DiffFile, ctx: &InlineDiffContext<'_>) -> bool {
    let Some(target) = ctx.target_comment else {
        return false;
    };
    ctx.comments_by_line
        .values()
        .flatten()
        .any(|c| c.id == target && c.file_path.as_deref() == Some(file.path.as_str()))
}

fn count_file_comments(path: &str, comments: &BTreeMap<String, Vec<IssueComment>>) -> usize {
    comments
        .values()
        .filter(|list| list.first().and_then(|c| c.file_path.as_deref()) == Some(path))
        .map(Vec::len)
        .sum()
}
