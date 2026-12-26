use anvil_client::look::pull_mark;
use anvil_client::{AppState, FailingPr, NEEDS_LOOK_TITLE, SHOW_ALL_LABEL};
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, Stateful, div, px};

use crate::model::controller::FailingRows;
use crate::model::fmt::ago;
use crate::model::needs_look::needs_look;
use crate::model::theme::Palette;

use super::AnvilApp;
use super::soft::{WorkRow, soft_list};
use super::style::{Icon, bracket_btn, error_line, fact, hsla};

pub(super) fn render_needs_look(
    app: &AnvilApp,
    state: &AppState,
    palette: &Palette,
    now_secs: i64,
    cx: &mut Context<AnvilApp>,
) -> Option<Div> {
    let look = needs_look(state, app.ui.failing_rows);
    let problem = state.failing_prs.error.clone();
    if look.is_none() && problem.is_none() {
        return None;
    }
    let block = div()
        .flex()
        .flex_col()
        .children(problem.map(|text| error_line(text, palette)));
    let Some(look) = look else {
        return Some(block);
    };
    let selectable = app.ui.filter_query.trim().is_empty();
    let rows = look.rows.iter().enumerate().map(|(idx, pr)| {
        let selected = selectable && idx == app.ui.selected_row;
        look_row(pr, selected, palette, now_secs, cx)
    });
    let rows = rows.collect();
    Some(
        block
            .child(headline(&look.summary, palette))
            .child(soft_list(palette, rows))
            .when(look.has_more, |block| {
                block.child(show_all_button(palette, cx))
            }),
    )
}

fn headline(summary: &str, palette: &Palette) -> Div {
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(4.0))
        .pt(px(22.0))
        .pb(px(14.0))
        .child(
            div()
                .text_size(px(28.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(NEEDS_LOOK_TITLE),
        )
        .child(
            div()
                .text_size(px(15.0))
                .text_color(hsla(palette.mute))
                .child(summary.to_owned()),
        )
}

fn show_all_button(palette: &Palette, cx: &mut Context<AnvilApp>) -> Div {
    let button = bracket_btn("look-all", SHOW_ALL_LABEL, palette, false, false, false);
    div()
        .flex()
        .justify_center()
        .mb(px(18.0))
        .child(button.on_click(cx.listener(|this, _, _, cx| {
            this.ui.failing_rows = FailingRows::All;
            cx.notify();
        })))
}

fn look_row(
    pr: &FailingPr,
    selected: bool,
    palette: &Palette,
    now_secs: i64,
    cx: &mut Context<AnvilApp>,
) -> Stateful<Div> {
    let target = pr.route();
    let row = WorkRow {
        id: format!("look-{}", pr.name()),
        selected,
        mark: pull_mark("open"),
        name: (Some(&pr.repo), pr.number),
        title: &pr.title,
        age: ago(pr.updated_at, now_secs),
        checks: Some(pr.checks_mark()),
        running: false,
    };
    let branches = fact(
        (Icon::Branch, "Source and target branch"),
        pr.branches(),
        hsla(palette.mute),
    );
    row.render(div().min_w(px(0.0)).child(branches.truncate()), palette, cx)
        .on_click(cx.listener(move |this, _, _, cx| this.navigate(target.clone(), cx)))
}
