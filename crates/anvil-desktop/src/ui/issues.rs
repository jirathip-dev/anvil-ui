//! Issues list, new issue creation form, and issue detail view with inline editing and comments.

use anvil_client::{AppState, Issue, IssueDetailState, MdContext};
use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, div, px};

use crate::model::controller::{
    BusyAction, default_branch_for, issue_comment_draft_key, issue_edit_keys, issue_new_keys,
};
use crate::model::fmt::{ago, filter_matches};
use crate::model::route::Route;
use crate::model::theme::Palette;

use super::AnvilApp;
use super::input::{InputTarget, text_field_box};
use super::markdown::{
    comment_composer_shell, render_comment_card, render_markdown, render_md_composer,
};
use super::style::{
    Icon, bracket_btn, card, empty_line, error_line, fact, hsla, label_pills, list_row, load_gate,
    pill, section_heading, state_color,
};

/// Renders the Issues list with `[open]`/`[all]` toggle, `[new]` button, and filter input.
#[must_use]
pub(crate) fn render_issues(
    app: &AnvilApp,
    state: &AppState,
    repo: &str,
    all: bool,
    palette: &Palette,
    now_secs: i64,
    cx: &mut Context<AnvilApp>,
) -> AnyElement {
    let toolbar = render_issues_toolbar(app, repo, all, palette, cx);
    let slot = state.repo(repo).map(|r| r.issues.get(!all));
    if let Some(gated) = load_gate(slot, palette) {
        return div()
            .flex()
            .flex_col()
            .child(toolbar)
            .child(gated)
            .into_any_element();
    }
    let issues = slot
        .and_then(|s| s.data.as_ref())
        .map_or(&[][..], Vec::as_slice);
    let query = app.ui.filter_query.trim();
    let visible: Vec<&Issue> = issues
        .iter()
        .filter(|i| {
            let hay = format!("#{} {} {}", i.number, i.title, i.labels.join(" "));
            filter_matches(&hay, query)
        })
        .collect();

    if visible.is_empty() {
        let msg = if query.is_empty() {
            if all { "no issues" } else { "no open issues" }
        } else {
            "no issues match filter"
        };
        return div()
            .flex()
            .flex_col()
            .child(toolbar)
            .child(empty_line(msg, palette))
            .into_any_element();
    }

    let mut list = div().flex().flex_col().child(toolbar);
    for (idx, issue) in visible.iter().enumerate() {
        list = list.child(render_issue_row(
            issue,
            idx == app.ui.selected_row,
            palette,
            now_secs,
            cx,
        ));
    }
    list.into_any_element()
}

fn render_issues_toolbar(
    app: &AnvilApp,
    repo: &str,
    all: bool,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let focused = app.active_input == Some(InputTarget::Filter);
    let filter = div().w(px(260.0)).child(
        text_field_box(
            "iss-filter",
            &app.ui.filter_query,
            "filter (f)…",
            focused,
            false,
            false,
            palette,
        )
        .on_click(cx.listener(|this, _, _, cx| this.focus_input(InputTarget::Filter, cx))),
    );
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .mb(px(10.0))
        .child(render_issues_filter_buttons(repo, all, palette, cx))
        .child(filter)
}

fn render_issues_filter_buttons(
    repo: &str,
    all: bool,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let open_route = Route::Issues {
        repo: repo.to_owned(),
        all: false,
    };
    let all_route = Route::Issues {
        repo: repo.to_owned(),
        all: true,
    };
    let new_route = Route::IssueNew {
        repo: repo.to_owned(),
    };
    div()
        .flex()
        .flex_row()
        .gap(px(6.0))
        .child(
            bracket_btn("iss-open", "open", palette, !all, false, false)
                .on_click(cx.listener(move |this, _, _, cx| this.navigate(open_route.clone(), cx))),
        )
        .child(
            bracket_btn("iss-all", "all", palette, all, false, false)
                .on_click(cx.listener(move |this, _, _, cx| this.navigate(all_route.clone(), cx))),
        )
        .child(
            bracket_btn("iss-new", "new", palette, false, false, false)
                .on_click(cx.listener(move |this, _, _, cx| this.navigate(new_route.clone(), cx))),
        )
}

fn render_issue_row(
    issue: &Issue,
    selected: bool,
    palette: &Palette,
    now_secs: i64,
    cx: &mut Context<AnvilApp>,
) -> gpui::Stateful<Div> {
    let target = Route::IssueDetail {
        repo: issue.repo.clone(),
        number: issue.number,
    };
    let left = div()
        .flex()
        .flex_col()
        .gap(px(3.0))
        .min_w(px(0.))
        .flex_1()
        .child(
            div()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(issue.title.clone()),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(10.))
                .text_size(px(12.))
                .text_color(hsla(palette.mute))
                .child(fact(
                    Icon::Issue,
                    format!("#{}", issue.number),
                    hsla(palette.link),
                ))
                .child(format!(
                    "Opened {} · Updated {}",
                    ago(issue.created_at, now_secs),
                    ago(issue.updated_at, now_secs)
                ))
                .child(label_pills(&issue.labels, palette)),
        );
    list_row(format!("iss-row-{}", issue.number), selected, palette)
        .on_click(cx.listener(move |this, _, _, cx| this.navigate(target.clone(), cx)))
        .child(left)
        .child(pill(
            issue.state.clone(),
            state_color(palette, &issue.state),
        ))
}

pub(super) fn issue_md_ctx(state: &AppState, repo: &str) -> MdContext {
    let default_branch = state
        .repos
        .data
        .as_deref()
        .and_then(|rs| default_branch_for(rs, repo))
        .unwrap_or_else(|| "main".to_owned());
    MdContext {
        repo: Some(repo.to_owned()),
        git_ref: Some(default_branch),
        base_dir: String::new(),
        commits_enabled: state.capabilities.supports_browse(),
        ..MdContext::default()
    }
}

/// Renders the New Issue form (title, markdown body composer, comma-separated labels, submit).
#[must_use]
pub(crate) fn render_issue_new(
    app: &AnvilApp,
    state: &AppState,
    repo: &str,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> AnyElement {
    let (title_k, body_k, labels_k) = issue_new_keys(repo);
    let md_ctx = issue_md_ctx(state, repo);
    let busy = app.ui.busy == Some(BusyAction::IssueCreate);
    let can_submit = !busy && !app.ui.draft(&title_k).trim().is_empty();
    let err = app
        .ui
        .error
        .as_ref()
        .filter(|e| e.action == BusyAction::IssueCreate);

    let mut form = div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .max_w(px(760.0))
        .child(section_heading("new issue", palette))
        .child(draft_line_field(app, &title_k, "title", palette, cx))
        .child(render_md_composer(
            app,
            &body_k,
            "description (markdown)…",
            &md_ctx,
            palette,
            cx,
        ))
        .child(draft_line_field(
            app,
            &labels_k,
            "labels (comma-separated)",
            palette,
            cx,
        ));
    if let Some(e) = err {
        form = form.child(error_line(e.message.clone(), palette));
    }
    form.child(render_issue_new_actions(
        repo, busy, can_submit, palette, cx,
    ))
    .into_any_element()
}

fn render_issue_new_actions(
    repo: &str,
    busy: bool,
    can_submit: bool,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let cancel_route = Route::Issues {
        repo: repo.to_owned(),
        all: false,
    };
    let r_submit = repo.to_owned();
    div()
        .flex()
        .flex_row()
        .justify_end()
        .gap(px(8.0))
        .child(
            bracket_btn("new-iss-cancel", "cancel", palette, false, false, busy).on_click(
                cx.listener(move |this, _, _, cx| this.navigate(cancel_route.clone(), cx)),
            ),
        )
        .child(
            bracket_btn(
                "new-iss-create",
                if busy { "creating…" } else { "create" },
                palette,
                can_submit,
                false,
                !can_submit,
            )
            .when(can_submit, |el| {
                el.on_click(cx.listener(move |this, _, _, cx| {
                    this.submit_issue_create(r_submit.clone(), cx);
                }))
            }),
        )
}

/// Renders an Issue detail view with inline edit form, close/reopen toggle, and comment thread.
#[must_use]
pub(crate) fn render_issue_detail(
    app: &AnvilApp,
    state: &AppState,
    repo: &str,
    number: u64,
    palette: &Palette,
    now_secs: i64,
    cx: &mut Context<AnvilApp>,
) -> AnyElement {
    let detail = state.repo(repo).and_then(|r| r.issue_details.get(&number));
    if let Some(gated) = load_gate(detail.map(|d| &d.issue), palette) {
        return gated;
    }
    let Some(detail) = detail else {
        return empty_line("loading…", palette);
    };
    let Some(issue) = detail.issue.data.as_ref() else {
        return empty_line("issue not found", palette);
    };

    let md_ctx = issue_md_ctx(state, repo);
    let header = render_issue_header(app, issue, palette, now_secs, cx);
    let body = if app.ui.editing_issue {
        render_issue_edit_form(app, issue, &md_ctx, palette, cx)
    } else {
        render_issue_thread(app, issue, detail, &md_ctx, palette, now_secs, cx)
    };

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .max_w(px(820.0))
        .child(header)
        .child(body)
        .into_any_element()
}

fn render_issue_header(
    app: &AnvilApp,
    issue: &Issue,
    palette: &Palette,
    now_secs: i64,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let title_bar = div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(8.0))
        .child(
            div()
                .text_size(px(16.0))
                .font_weight(FontWeight::BOLD)
                .text_color(hsla(palette.fg))
                .child(issue.title.clone()),
        )
        .child(
            div()
                .text_size(px(14.0))
                .text_color(hsla(palette.mute))
                .child(format!("#{}", issue.number)),
        )
        .child(pill(
            issue.state.clone(),
            state_color(palette, &issue.state),
        ));
    div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .pb(px(10.0))
        .border_b_1()
        .border_color(hsla(palette.line))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(title_bar)
                .child(render_issue_header_actions(app, issue, palette, cx)),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(10.0))
                .text_size(px(12.0))
                .text_color(hsla(palette.mute))
                .child(format!("opened {}", ago(issue.created_at, now_secs)))
                .when_some(issue.closed_at, |el, ts| {
                    el.child(format!("closed {}", ago(ts, now_secs)))
                })
                .child(label_pills(&issue.labels, palette)),
        )
}

fn render_issue_header_actions(
    app: &AnvilApp,
    issue: &Issue,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let busy_state = app.ui.busy == Some(BusyAction::IssueState);
    let next_state = if issue.state == "open" {
        "closed"
    } else {
        "open"
    };
    let toggle_label = if issue.state == "open" {
        "close"
    } else {
        "reopen"
    };
    let issue_clone = issue.clone();
    let r_toggle = issue.repo.clone();
    let num = issue.number;
    div()
        .flex()
        .flex_row()
        .gap(px(6.0))
        .when(!app.ui.editing_issue, |el| {
            el.child(
                bracket_btn("iss-edit", "edit", palette, false, false, false).on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.begin_issue_edit(&issue_clone, cx);
                    }),
                ),
            )
        })
        .child(
            bracket_btn(
                "iss-toggle",
                toggle_label,
                palette,
                false,
                false,
                busy_state,
            )
            .when(!busy_state, |el| {
                el.on_click(cx.listener(move |this, _, _, cx| {
                    this.toggle_issue_state(r_toggle.clone(), num, next_state, cx);
                }))
            }),
        )
}

fn render_issue_edit_form(
    app: &AnvilApp,
    issue: &Issue,
    md_ctx: &MdContext,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> AnyElement {
    let (title_k, body_k, labels_k) = issue_edit_keys(&issue.repo, issue.number);
    let busy = app.ui.busy == Some(BusyAction::IssueSave);
    let can_save = !busy && !app.ui.draft(&title_k).trim().is_empty();
    let err = app
        .ui
        .error
        .as_ref()
        .filter(|e| e.action == BusyAction::IssueSave);
    let r_save = issue.repo.clone();
    let num = issue.number;

    let mut form = div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(draft_line_field(app, &title_k, "title", palette, cx))
        .child(render_md_composer(
            app,
            &body_k,
            "description…",
            md_ctx,
            palette,
            cx,
        ))
        .child(draft_line_field(
            app,
            &labels_k,
            "labels (comma-separated)",
            palette,
            cx,
        ));
    if let Some(e) = err {
        form = form.child(error_line(e.message.clone(), palette));
    }
    form.child(render_issue_edit_actions(
        r_save, num, busy, can_save, palette, cx,
    ))
    .into_any_element()
}

fn render_issue_edit_actions(
    repo: String,
    number: u64,
    busy: bool,
    can_save: bool,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    div()
        .flex()
        .flex_row()
        .justify_end()
        .gap(px(8.0))
        .child(
            bracket_btn("iss-edit-cancel", "cancel", palette, false, false, busy).on_click(
                cx.listener(|this, _, _, cx| {
                    this.ui.editing_issue = false;
                    this.active_input = None;
                    cx.notify();
                }),
            ),
        )
        .child(
            bracket_btn(
                "iss-edit-save",
                if busy { "saving…" } else { "save" },
                palette,
                can_save,
                false,
                !can_save,
            )
            .when(can_save, |el| {
                el.on_click(cx.listener(move |this, _, _, cx| {
                    this.submit_issue_edit(repo.clone(), number, cx);
                }))
            }),
        )
}

fn render_issue_thread(
    app: &AnvilApp,
    issue: &Issue,
    detail: &IssueDetailState,
    md_ctx: &MdContext,
    palette: &Palette,
    now_secs: i64,
    cx: &mut Context<AnvilApp>,
) -> AnyElement {
    let mut col = div().flex().flex_col().gap(px(12.0));
    if !issue.body.trim().is_empty() {
        col = col.child(card(palette, false).child(render_markdown(
            &issue.body,
            md_ctx,
            palette,
            "iss-body",
            cx,
        )));
    }
    let comments = detail.comments.data.as_deref().unwrap_or(&[]);
    for (idx, c) in comments.iter().enumerate() {
        col = col.child(render_comment_card(
            c,
            md_ctx,
            palette,
            now_secs,
            &format!("issc-{idx}"),
            cx,
        ));
    }
    col.child(render_issue_composer(app, issue, md_ctx, palette, cx))
        .into_any_element()
}

fn render_issue_composer(
    app: &AnvilApp,
    issue: &Issue,
    md_ctx: &MdContext,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let key = issue_comment_draft_key(&issue.repo, issue.number);
    let busy = app.ui.busy == Some(BusyAction::Comment);
    let has_text = !app.ui.draft(&key).trim().is_empty();
    let next_state = if issue.state == "open" {
        "closed"
    } else {
        "open"
    };
    let combo_label = if issue.state == "open" {
        "close with comment"
    } else {
        "reopen with comment"
    };
    let r_comment = issue.repo.clone();
    let r_combo = issue.repo.clone();
    let num = issue.number;
    let err_msg = app
        .ui
        .error
        .as_ref()
        .filter(|e| matches!(e.action, BusyAction::Comment | BusyAction::IssueState))
        .map(|e| e.message.as_str());

    comment_composer_shell(app, &key, err_msg, md_ctx, palette, cx).child(
        div()
            .flex()
            .flex_row()
            .justify_end()
            .gap(px(8.0))
            .child(
                bracket_btn(
                    "iss-combo",
                    combo_label,
                    palette,
                    false,
                    false,
                    busy || !has_text,
                )
                .when(!busy && has_text, |el| {
                    el.on_click(cx.listener(move |this, _, _, cx| {
                        this.submit_issue_comment(r_combo.clone(), num, Some(next_state), cx);
                    }))
                }),
            )
            .child(
                bracket_btn(
                    "iss-post",
                    if busy { "posting…" } else { "comment" },
                    palette,
                    !busy && has_text,
                    false,
                    busy || !has_text,
                )
                .when(!busy && has_text, |el| {
                    el.on_click(cx.listener(move |this, _, _, cx| {
                        this.submit_issue_comment(r_comment.clone(), num, None, cx);
                    }))
                }),
            ),
    )
}

pub(super) fn draft_line_field(
    app: &AnvilApp,
    key: &str,
    placeholder: &str,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> gpui::Stateful<Div> {
    let target = InputTarget::Draft {
        key: key.to_owned(),
        multiline: false,
    };
    let focused = app.active_input.as_ref() == Some(&target);
    text_field_box(
        format!("df-{key}"),
        app.ui.draft(key),
        placeholder,
        focused,
        false,
        false,
        palette,
    )
    .on_click(cx.listener(move |this, _, _, cx| {
        this.focus_input(target.clone(), cx);
    }))
}
