//! Pull Requests list and PR detail views (Conversation, Files + inline diff, Checks).

use anvil_client::{
    AppState, CheckRun, ForgeEvent, IssueComment, MdContext, PrDetailState, PullRequest,
    classify_check_state, group_inline_comments, is_protected_base, sort_checks, summarize_checks,
};
use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, SharedString, div, px};

use crate::model::controller::{ActiveSheet, BusyAction, issue_comment_draft_key};
use crate::model::fmt::{ago, describe_event, filter_matches, short_sha};
use crate::model::route::{PrTab, Route};
use crate::model::theme::Palette;

use super::AnvilApp;
use super::diffview::{InlineDiffContext, render_diff_files};
use super::input::{InputTarget, text_field_box};
use super::markdown::{comment_composer_shell, render_comment_card, render_markdown};
use super::style::{
    MONO_FONT, bracket_btn, card, check_color, check_dots, empty_line, hsla, item_title_row,
    label_pills, list_row, load_gate, pill, section_heading, state_color,
};

/// Renders the repository Pull Requests list with `[open]`/`[all]` toggle and filter bar.
#[must_use]
pub(crate) fn render_prs(
    app: &AnvilApp,
    state: &AppState,
    repo: &str,
    all: bool,
    palette: &Palette,
    now_secs: i64,
    cx: &mut Context<AnvilApp>,
) -> AnyElement {
    let toolbar = render_pr_toolbar(app, repo, all, palette, cx);
    let slot = state.repo(repo).map(|r| r.prs.get(!all));
    if let Some(gated) = load_gate(slot, palette) {
        return div()
            .flex()
            .flex_col()
            .child(toolbar)
            .child(gated)
            .into_any_element();
    }
    let prs = slot
        .and_then(|s| s.data.as_ref())
        .map_or(&[][..], Vec::as_slice);
    let query = app.ui.filter_query.trim();
    let visible = filter_visible_prs(prs, query);

    if visible.is_empty() {
        let msg = if !query.is_empty() {
            "no pull requests match filter"
        } else if all {
            "no pull requests"
        } else {
            "no open pull requests"
        };
        return div()
            .flex()
            .flex_col()
            .child(toolbar)
            .child(empty_line(msg, palette))
            .into_any_element();
    }

    let mut list = div().flex().flex_col().child(toolbar);
    for (idx, pr) in visible.iter().enumerate() {
        let checks = state
            .repo(repo)
            .and_then(|r| r.checks.get(&pr.head_sha))
            .and_then(|c| c.data.as_deref())
            .unwrap_or(&[]);
        list = list.child(render_pr_row(
            pr,
            checks,
            idx == app.ui.selected_row,
            palette,
            now_secs,
            cx,
        ));
    }
    list.into_any_element()
}

fn filter_visible_prs<'a>(prs: &'a [PullRequest], query: &str) -> Vec<&'a PullRequest> {
    prs.iter()
        .filter(|pr| {
            let hay = format!(
                "#{} {} {} {} {}",
                pr.number,
                pr.title,
                pr.head_branch,
                pr.base_branch,
                pr.labels.join(" ")
            );
            filter_matches(&hay, query)
        })
        .collect()
}

fn render_pr_toolbar(
    app: &AnvilApp,
    repo: &str,
    all: bool,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let r_open = repo.to_owned();
    let r_all = repo.to_owned();
    let focused = app.active_input == Some(InputTarget::Filter);
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .mb(px(10.0))
        .child(
            div()
                .flex()
                .flex_row()
                .gap(px(4.0))
                .child(
                    bracket_btn("prs-open", "open", palette, !all, false, false).on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.navigate(
                                Route::Prs {
                                    repo: r_open.clone(),
                                    all: false,
                                },
                                cx,
                            );
                        }),
                    ),
                )
                .child(
                    bracket_btn("prs-all", "all", palette, all, false, false).on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.navigate(
                                Route::Prs {
                                    repo: r_all.clone(),
                                    all: true,
                                },
                                cx,
                            );
                        }),
                    ),
                ),
        )
        .child(
            div().w(px(260.0)).child(
                text_field_box(
                    "prs-filter",
                    &app.ui.filter_query,
                    "filter (f)…",
                    focused,
                    false,
                    false,
                    palette,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.focus_input(InputTarget::Filter, cx);
                })),
            ),
        )
}

fn render_pr_row(
    pr: &PullRequest,
    checks: &[CheckRun],
    selected: bool,
    palette: &Palette,
    now_secs: i64,
    cx: &mut Context<AnvilApp>,
) -> gpui::Stateful<Div> {
    let repo = pr.repo.clone();
    let num = pr.number;
    let summary = summarize_checks(checks);
    let left = div()
        .flex()
        .flex_col()
        .gap(px(3.0))
        .child(item_title_row(num, &pr.title, &pr.labels, palette))
        .child(
            div()
                .text_size(px(11.0))
                .text_color(hsla(palette.mute))
                .child(format!(
                    "{} → {} · {}",
                    pr.head_branch,
                    pr.base_branch,
                    ago(pr.updated_at, now_secs)
                )),
        );
    let right = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .when(summary.total > 0, |el| {
            el.child(check_dots(summary, palette))
        })
        .child(pill(pr.state.clone(), state_color(palette, &pr.state)));

    list_row(format!("pr-row-{num}"), selected, palette)
        .on_click(cx.listener(move |this, _, _, cx| {
            this.navigate(
                Route::PrDetail {
                    repo: repo.clone(),
                    number: num,
                    tab: PrTab::Conversation,
                    target_comment: None,
                },
                cx,
            );
        }))
        .child(left)
        .child(right)
}

/// Renders Pull Request detail with Conversation, Files (syntax-highlighted diff), and Checks tabs.
#[must_use]
#[allow(
    clippy::too_many_arguments,
    reason = "PR detail needs route params, state, palette, clock"
)]
pub(crate) fn render_pr_detail(
    app: &AnvilApp,
    state: &AppState,
    repo: &str,
    number: u64,
    tab: PrTab,
    target_comment: Option<i64>,
    palette: &Palette,
    now_secs: i64,
    cx: &mut Context<AnvilApp>,
) -> AnyElement {
    let detail = state.repo(repo).and_then(|r| r.pr_details.get(&number));
    if let Some(gated) = load_gate(detail.map(|d| &d.pr), palette) {
        return gated;
    }
    let Some(detail) = detail else {
        return empty_line("loading…", palette);
    };
    let Some(pr) = detail.pr.data.as_ref() else {
        return empty_line("pull request not found", palette);
    };

    let checks = state
        .repo(repo)
        .and_then(|r| r.checks.get(&pr.head_sha))
        .and_then(|c| c.data.as_deref())
        .unwrap_or(&[]);
    let header = render_pr_header(pr, checks, palette, now_secs);
    let tabs = render_pr_tabs(
        repo,
        number,
        tab,
        detail.diff_files.len(),
        checks.len(),
        palette,
        cx,
    );
    let body = match tab {
        PrTab::Conversation => {
            render_pr_conversation(app, state, pr, detail, checks, palette, now_secs, cx)
        }
        PrTab::Files => render_pr_files(app, pr, detail, target_comment, palette, now_secs, cx),
        PrTab::Checks => render_pr_checks(checks, palette, now_secs),
    };

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(header)
        .child(tabs)
        .child(body)
        .into_any_element()
}

fn render_pr_header(
    pr: &PullRequest,
    checks: &[CheckRun],
    palette: &Palette,
    now_secs: i64,
) -> Div {
    let summary = summarize_checks(checks);
    let protected = is_protected_base(&pr.base_branch);
    let target = if protected {
        format!("⛨ {}", pr.base_branch)
    } else {
        pr.base_branch.clone()
    };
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
                .flex_wrap()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(16.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(hsla(palette.fg))
                        .child(pr.title.clone()),
                )
                .child(
                    div()
                        .text_size(px(14.0))
                        .text_color(hsla(palette.mute))
                        .child(format!("#{}", pr.number)),
                )
                .child(pill(pr.state.clone(), state_color(palette, &pr.state))),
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
                .child(format!("{} → {target}", pr.head_branch))
                .child(format!("opened {}", ago(pr.created_at, now_secs)))
                .when(summary.total > 0, |el| {
                    el.child(check_dots(summary, palette))
                })
                .child(label_pills(&pr.labels, palette)),
        )
}

fn render_pr_tabs(
    repo: &str,
    number: u64,
    active: PrTab,
    file_count: usize,
    check_count: usize,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let items = [
        (PrTab::Conversation, "conversation".to_owned()),
        (PrTab::Files, format!("files {file_count}")),
        (PrTab::Checks, format!("checks {check_count}")),
    ];
    let mut row = div().flex().flex_row().gap(px(6.0));
    for (tab, label) in items {
        let r = repo.to_owned();
        row = row.child(
            bracket_btn(
                format!("pr-tab-{tab:?}"),
                label,
                palette,
                tab == active,
                false,
                false,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.navigate(
                    Route::PrDetail {
                        repo: r.clone(),
                        number,
                        tab,
                        target_comment: None,
                    },
                    cx,
                );
            })),
        );
    }
    row
}

#[allow(
    clippy::too_many_arguments,
    reason = "conversation tab renders body, timeline, comments, merge box, and rail"
)]
fn render_pr_conversation(
    app: &AnvilApp,
    state: &AppState,
    pr: &PullRequest,
    detail: &PrDetailState,
    checks: &[CheckRun],
    palette: &Palette,
    now_secs: i64,
    cx: &mut Context<AnvilApp>,
) -> AnyElement {
    let md_ctx = MdContext {
        repo: Some(pr.repo.clone()),
        git_ref: Some(pr.head_branch.clone()),
        base_dir: String::new(),
        commits_enabled: state.capabilities.supports_browse(),
        ..MdContext::default()
    };
    let all_comments = detail.comments.data.as_deref().unwrap_or(&[]);
    let general: Vec<&IssueComment> = all_comments
        .iter()
        .filter(|c| c.anchor().is_none())
        .collect();
    let inline: Vec<&IssueComment> = all_comments
        .iter()
        .filter(|c| c.anchor().is_some())
        .collect();

    let mut main_col = div()
        .flex_1()
        .min_w(px(0.0))
        .flex()
        .flex_col()
        .gap(px(12.0));
    if !pr.body.trim().is_empty() {
        main_col = main_col.child(
            card(palette, false).child(render_markdown(&pr.body, &md_ctx, palette, "pr-body", cx)),
        );
    }
    if let Some(timeline) = render_pr_timeline(state, pr, palette, now_secs) {
        main_col = main_col.child(timeline);
    }
    for (idx, comment) in general.iter().enumerate() {
        main_col = main_col.child(render_comment_card(
            comment,
            &md_ctx,
            palette,
            now_secs,
            &format!("prc-{idx}"),
            cx,
        ));
    }
    if !inline.is_empty() {
        main_col = main_col.child(render_inline_summary(
            &pr.repo, pr.number, &inline, palette, now_secs, cx,
        ));
    }
    main_col = main_col
        .child(render_merge_box(pr, checks, palette, cx))
        .child(render_pr_composer(app, pr, &md_ctx, palette, cx));

    let rail = render_pr_rail(pr, checks, palette, cx);
    div()
        .flex()
        .flex_row()
        .items_start()
        .gap(px(16.0))
        .child(main_col)
        .child(rail)
        .into_any_element()
}

fn render_pr_timeline(
    state: &AppState,
    pr: &PullRequest,
    palette: &Palette,
    now_secs: i64,
) -> Option<Div> {
    let events = state.events_for(Some(&pr.repo), 100)?.data.as_ref()?;
    let matching: Vec<&ForgeEvent> = events
        .iter()
        .filter(|e| {
            let num_match =
                e.data.get("number").and_then(serde_json::Value::as_u64) == Some(pr.number);
            let sha_match =
                e.data.get("sha").and_then(serde_json::Value::as_str) == Some(pr.head_sha.as_str());
            num_match || sha_match
        })
        .take(20)
        .collect();
    if matching.is_empty() {
        return None;
    }
    let mut box_el = div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(section_heading("timeline", palette));
    for ev in matching {
        let desc = describe_event(ev);
        let text = if desc.detail.is_empty() {
            format!("{} {}", ev.actor, ev.kind)
        } else {
            format!("{} {} {}", ev.actor, ev.kind, desc.detail)
        };
        let summary = div()
            .flex()
            .flex_row()
            .gap(px(4.0))
            .text_color(hsla(palette.mute))
            .child(text)
            .when_some(desc.sha, |row, sha| {
                row.child(div().font_family(MONO_FONT).child(sha))
            });
        box_el = box_el.child(
            div()
                .flex()
                .flex_row()
                .justify_between()
                .text_size(px(12.0))
                .child(summary)
                .child(
                    div()
                        .text_color(hsla(palette.mute))
                        .child(ago(ev.ts, now_secs)),
                ),
        );
    }
    Some(box_el)
}

fn render_inline_summary(
    repo: &str,
    number: u64,
    inline: &[&IssueComment],
    palette: &Palette,
    now_secs: i64,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let mut box_el = div().flex().flex_col().gap(px(6.0)).child(section_heading(
        format!("inline review comments ({})", inline.len()),
        palette,
    ));
    for c in inline {
        let Some(anchor) = c.anchor() else { continue };
        let r = repo.to_owned();
        let cid = c.id;
        let preview: String = c
            .body
            .lines()
            .next()
            .unwrap_or("")
            .chars()
            .take(80)
            .collect();
        box_el = box_el.child(
            card(palette, false)
                .id(SharedString::from(format!("inl-sum-{cid}")))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.navigate(
                        Route::PrDetail {
                            repo: r.clone(),
                            number,
                            tab: PrTab::Files,
                            target_comment: Some(cid),
                        },
                        cx,
                    );
                }))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .justify_between()
                        .text_size(px(11.0))
                        .child(
                            div()
                                .text_color(hsla(palette.link))
                                .child(format!("{}:L{}", anchor.file_path, anchor.line)),
                        )
                        .child(div().text_color(hsla(palette.mute)).child(format!(
                            "{} · {}",
                            c.author,
                            ago(c.created_at, now_secs)
                        ))),
                )
                .child(
                    div()
                        .mt(px(4.0))
                        .text_size(px(12.0))
                        .text_color(hsla(palette.fg))
                        .child(preview),
                ),
        );
    }
    box_el
}

fn render_closed_merge_box(pr: &PullRequest, palette: &Palette) -> Div {
    let mut msg = card(palette, false)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(4.0))
        .text_size(px(12.0))
        .text_color(hsla(palette.mute))
        .child(format!("pull request is {}", pr.state));
    if let Some(sha) = pr.merge_sha.as_deref() {
        msg = msg.child("·").child(
            div()
                .font_family(MONO_FONT)
                .text_color(hsla(palette.info))
                .child(short_sha(sha)),
        );
    }
    msg
}

fn render_merge_box(
    pr: &PullRequest,
    checks: &[CheckRun],
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    if pr.state != "open" {
        return render_closed_merge_box(pr, palette);
    }
    let protected = is_protected_base(&pr.base_branch);
    let summary = summarize_checks(checks);
    let note = if protected {
        format!(
            "⛨ {} is protected — typed confirmation required",
            pr.base_branch
        )
    } else if summary.bad > 0 {
        format!("{} check(s) failing", summary.bad)
    } else {
        format!("ready to merge {} into {}", pr.head_branch, pr.base_branch)
    };
    let focus = protected.then_some(InputTarget::MergeConfirm);
    card(palette, protected || summary.bad > 0)
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(
            div()
                .text_size(px(12.0))
                .text_color(if protected {
                    hsla(palette.warn)
                } else {
                    hsla(palette.fg)
                })
                .child(note),
        )
        .child(
            bracket_btn(
                "open-merge-sheet",
                "merge (m)",
                palette,
                false,
                protected,
                false,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.open_sheet_focus(ActiveSheet::Merge, focus.clone(), cx);
            })),
        )
}

fn render_pr_composer(
    app: &AnvilApp,
    pr: &PullRequest,
    md_ctx: &MdContext,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let key = issue_comment_draft_key(&pr.repo, pr.number);
    let busy = app.ui.busy == Some(BusyAction::Comment);
    let can_post = !busy && !app.ui.draft(&key).trim().is_empty();
    let repo = pr.repo.clone();
    let num = pr.number;
    let err_msg = app
        .ui
        .error
        .as_ref()
        .filter(|e| e.action == BusyAction::Comment)
        .map(|e| e.message.as_str());

    comment_composer_shell(app, &key, err_msg, md_ctx, palette, cx).child(
        div().flex().flex_row().justify_end().child(
            bracket_btn(
                "pr-comment-submit",
                if busy { "posting…" } else { "comment" },
                palette,
                can_post,
                false,
                !can_post,
            )
            .when(can_post, |el| {
                el.on_click(cx.listener(move |this, _, _, cx| {
                    this.submit_pr_comment(repo.clone(), num, cx);
                }))
            }),
        ),
    )
}

fn render_pr_rail(
    pr: &PullRequest,
    checks: &[CheckRun],
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let summary = summarize_checks(checks);
    let sha_route = Route::Commit {
        repo: pr.repo.clone(),
        sha: pr.head_sha.clone(),
    };
    let mut rail = card(palette, false)
        .w(px(250.0))
        .flex()
        .flex_col()
        .gap(px(8.0))
        .text_size(px(12.0))
        .child(rail_kv("state", pr.state.clone(), palette))
        .child(rail_kv("base", pr.base_branch.clone(), palette))
        .child(rail_kv("head", pr.head_branch.clone(), palette))
        .child(rail_link_kv(
            "pr-rail-sha",
            "head sha",
            short_sha(&pr.head_sha),
            sha_route,
            true,
            palette,
            cx,
        ))
        .child(rail_kv(
            "checks",
            format!(
                "{} ok · {} fail · {} wait",
                summary.ok, summary.bad, summary.warn
            ),
            palette,
        ));
    if let Some(issue_num) = pr.issue {
        let route = Route::IssueDetail {
            repo: pr.repo.clone(),
            number: issue_num,
        };
        rail = rail.child(rail_link_kv(
            "pr-rail-issue",
            "issue",
            format!("#{issue_num}"),
            route,
            false,
            palette,
            cx,
        ));
    }
    if !pr.labels.is_empty() {
        rail = rail.child(label_pills(&pr.labels, palette));
    }
    rail
}

fn rail_link_kv(
    id: &'static str,
    label: &str,
    text: String,
    target: Route,
    mono: bool,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    div()
        .flex()
        .flex_row()
        .justify_between()
        .child(div().text_color(hsla(palette.mute)).child(label.to_owned()))
        .child(
            div()
                .id(id)
                .when(mono, |el| el.font_family(MONO_FONT))
                .text_color(hsla(palette.link))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| this.navigate(target.clone(), cx)))
                .child(text),
        )
}

fn rail_kv(k: &str, v: String, palette: &Palette) -> Div {
    div()
        .flex()
        .flex_row()
        .justify_between()
        .gap(px(8.0))
        .child(div().text_color(hsla(palette.mute)).child(k.to_owned()))
        .child(div().text_color(hsla(palette.fg)).child(v))
}

fn render_pr_files(
    app: &AnvilApp,
    pr: &PullRequest,
    detail: &PrDetailState,
    target_comment: Option<i64>,
    palette: &Palette,
    now_secs: i64,
    cx: &mut Context<AnvilApp>,
) -> AnyElement {
    if let Some(gated) = load_gate(Some(&detail.diff_raw), palette) {
        return gated;
    }
    let comments = detail.comments.data.as_deref().unwrap_or(&[]);
    let grouped = group_inline_comments(comments);
    let md_ctx = MdContext {
        repo: Some(pr.repo.clone()),
        git_ref: Some(pr.head_branch.clone()),
        base_dir: String::new(),
        commits_enabled: true,
        ..MdContext::default()
    };
    let inline = InlineDiffContext {
        repo: &pr.repo,
        pr_number: pr.number,
        comments_by_line: &grouped,
        can_add: pr.state == "open",
        target_comment,
        md_ctx: &md_ctx,
    };
    render_diff_files(
        app,
        &detail.diff_files,
        false,
        Some(&inline),
        palette,
        now_secs,
        cx,
    )
    .into_any_element()
}

fn render_pr_checks(checks: &[CheckRun], palette: &Palette, now_secs: i64) -> AnyElement {
    if checks.is_empty() {
        return empty_line("no check runs for head commit", palette);
    }
    let sorted = sort_checks(checks);
    let mut list = div().flex().flex_col().gap(px(6.0));
    for run in sorted {
        let class = classify_check_state(&run.state);
        list = list.child(
            card(palette, false)
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_size(px(13.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(hsla(palette.fg))
                                .child(run.name),
                        )
                        .when(!run.summary.is_empty(), |el| {
                            el.child(
                                div()
                                    .font_family(MONO_FONT)
                                    .text_size(px(12.0))
                                    .text_color(hsla(palette.mute))
                                    .child(run.summary),
                            )
                        }),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(hsla(palette.mute))
                                .child(ago(run.updated_at, now_secs)),
                        )
                        .child(pill(run.state, check_color(palette, class))),
                ),
        );
    }
    list.into_any_element()
}
