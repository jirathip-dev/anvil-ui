use anvil_client::{
    AppState, CheckRun, IssueComment, MdContext, PrDetailState, PrTimelineKind, PullRequest,
    classify_check_state, group_inline_comments, is_protected_base, sort_checks,
};
use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, SharedString, div, px};

use crate::model::controller::{ActiveSheet, BusyAction, issue_comment_draft_key};
use crate::model::fmt::{ago, filter_matches, short_sha};
use crate::model::pulls::ChecksView;
use crate::model::route::{PrTab, Route};
use crate::model::theme::Palette;

use super::AnvilApp;
use super::diffview::{InlineDiffContext, render_diff_files};
use super::input::{InputTarget, text_field_box};
use super::markdown::{comment_composer_shell, render_comment_card, render_markdown};
use super::style::{
    Icon, MONO_FONT, bracket_btn, card, check_color, empty_line, error_line, fact, hsla,
    label_pills, list_row, load_gate, pill, section_heading, signal, state_color,
};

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
            .filter(|c| c.error.is_none() && !c.stale)
            .and_then(|c| c.data.as_deref())
            .unwrap_or(&[]);
        list = list.child(render_pr_row(
            pr,
            checks,
            idx == app.ui.selected_row,
            state.connection == anvil_client::ConnectionState::Live,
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
    let focused = app.active_input == Some(InputTarget::Filter);
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .mb(px(10.0))
        .child(pr_filter(repo, all, palette, cx))
        .child(
            bracket_btn(
                "pr-create",
                "New PR",
                palette,
                false,
                false,
                app.ui.busy.is_some(),
            )
            .on_click(cx.listener(|this, _, _, cx| this.open_pull_editor(None, cx))),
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

fn pull_facts(
    pr: &PullRequest,
    checks: &[CheckRun],
    live: bool,
    palette: &Palette,
    now_secs: i64,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let state = pr.display_state();
    let num = pr.number;
    let moving = pr.state == "open"
        && checks
            .iter()
            .any(|run| anvil_client::presentation::check_active(run, live, now_secs));
    super::style::work_facts(state, palette)
        .when(moving, |el| {
            el.child(signal(
                &format!("running-{num}"),
                hsla(palette.link),
                true,
                cx,
            ))
        })
        .when(!checks.is_empty(), |el| {
            let tone = anvil_client::presentation::check_tone(Some(checks));
            el.child(
                pill(
                    anvil_client::presentation::check_caption(checks),
                    check_color(palette, tone),
                )
                .flex_shrink_0(),
            )
        })
        .when_some(pr.issue, |e, n| {
            e.child(fact(Icon::Issue, format!("#{n}"), hsla(palette.link)))
        })
        .child(super::style::glyph(Icon::Branch, hsla(palette.mute), 14.))
        .child(
            div()
                .min_w(px(0.))
                .truncate()
                .child(format!("{} → {}", pr.head_branch, pr.base_branch)),
        )
}

fn render_pr_row(
    pr: &PullRequest,
    checks: &[CheckRun],
    selected: bool,
    live: bool,
    palette: &Palette,
    now_secs: i64,
    cx: &mut Context<AnvilApp>,
) -> gpui::Stateful<Div> {
    let repo = pr.repo.clone();
    let num = pr.number;
    let state = pr.display_state();
    let body = div()
        .flex_1()
        .min_w(px(0.))
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(super::style::work_title(
            num,
            &pr.title,
            ago(pr.updated_at, now_secs),
            palette,
        ))
        .child(pull_facts(pr, checks, live, palette, now_secs, cx));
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
        .items_start()
        .child(div().pt(px(1.)).child(super::style::glyph(
            anvil_client::presentation::pull_icon(state),
            state_color(palette, state),
            18.,
        )))
        .child(body)
}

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

    let checks = ChecksView::of(state.repo(repo).and_then(|r| r.checks.get(&pr.head_sha)));
    let live = pr.state == "open" && state.connection == anvil_client::ConnectionState::Live;
    let header = render_pr_header(
        pr,
        checks.runs().unwrap_or(&[]),
        palette,
        now_secs,
        live && tab != PrTab::Checks,
        cx,
    );
    let tabs = render_pr_tabs(
        repo,
        number,
        tab,
        detail
            .diff_raw
            .data
            .as_ref()
            .map(|_| detail.diff_files.len()),
        checks.runs().map(<[CheckRun]>::len),
        palette,
        cx,
    );
    let body = match tab {
        PrTab::Conversation => {
            render_pr_conversation(app, state, pr, detail, checks, palette, now_secs, cx)
        }
        PrTab::Files => render_pr_files(app, pr, detail, target_comment, palette, now_secs, cx),
        PrTab::Checks => render_pr_checks(checks, palette, now_secs, live, cx),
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
    live: bool,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let protected = is_protected_base(&pr.base_branch);
    let target = if protected {
        format!("{} (protected)", pr.base_branch)
    } else {
        pr.base_branch.clone()
    };
    let moving = checks
        .iter()
        .any(|r| anvil_client::presentation::check_active(r, live, now_secs));
    div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .pb(px(10.0))
        .border_b_1()
        .border_color(hsla(palette.line))
        .child(pr_title(pr, palette, cx))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(10.0))
                .text_size(px(12.0))
                .text_color(hsla(palette.mute))
                .flex_wrap()
                .child(fact(
                    Icon::Branch,
                    format!("{} → {target}", pr.head_branch),
                    hsla(palette.info),
                ))
                .when(moving, |el| {
                    el.child(signal("active-checks", hsla(palette.link), true, cx))
                })
                .child(format!("opened {}", ago(pr.created_at, now_secs)))
                .child(format!("updated {}", ago(pr.updated_at, now_secs))),
        )
}

fn render_pr_tabs(
    repo: &str,
    number: u64,
    active: PrTab,
    file_count: Option<usize>,
    check_count: Option<usize>,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let items = [
        (PrTab::Conversation, "Conversation".to_owned()),
        (
            PrTab::Files,
            file_count.map_or_else(|| "Files".to_owned(), |n| format!("Files {n}")),
        ),
        (
            PrTab::Checks,
            check_count.map_or_else(|| "Checks".to_owned(), |n| format!("Checks {n}")),
        ),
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
    checks: ChecksView<'_>,
    palette: &Palette,
    now_secs: i64,
    cx: &mut Context<AnvilApp>,
) -> AnyElement {
    let md_ctx = pr_markdown(state, pr);
    let (inline, general): (Vec<_>, Vec<_>) = detail
        .comments
        .data
        .iter()
        .flatten()
        .partition(|comment| comment.anchor().is_some());
    let mut main_col = div()
        .flex_1()
        .min_w(px(0.0))
        .flex()
        .flex_col()
        .gap(px(12.0));
    main_col = main_col
        .child(render_merge_box(pr, checks.runs(), palette, cx))
        .child(section_heading("Description", palette));
    if pr.body.trim().is_empty() {
        main_col = main_col.child(empty_line("No description", palette));
    } else {
        main_col = main_col.child(render_markdown(&pr.body, &md_ctx, palette, "pr-body", cx));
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
    main_col = main_col.child(render_pr_composer(app, pr, &md_ctx, palette, cx));

    let rail = render_pr_rail(pr, palette, cx);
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
    let matching = crate::model::pulls::pr_timeline_entries(state, pr);
    if matching.is_empty() {
        return None;
    }
    let mut box_el = div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(section_heading("Activity", palette));
    for ev in matching {
        let (action, sha, tone) = match ev.kind {
            PrTimelineKind::Opened => ("opened".to_owned(), None, hsla(palette.mute)),
            PrTimelineKind::Synchronize { sha } => {
                ("pushed".to_owned(), Some(sha), hsla(palette.mute))
            }
            PrTimelineKind::Merged { merge_sha } => {
                ("merged".to_owned(), Some(merge_sha), hsla(palette.merged))
            }
            PrTimelineKind::CheckUpdated { name, state, class } => {
                (format!("{name} {state}"), None, check_color(palette, class))
            }
        };
        let summary = div()
            .flex()
            .flex_wrap()
            .min_w(px(0.0))
            .gap(px(4.0))
            .child(div().text_color(hsla(palette.mute)).child(ev.actor))
            .child(div().text_color(tone).child(action))
            .when_some(sha.filter(|s| !s.is_empty()), |row, sha| {
                row.child(
                    div()
                        .text_color(hsla(palette.mute))
                        .font_family(MONO_FONT)
                        .child(short_sha(&sha)),
                )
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
    checks: Option<&[CheckRun]>,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    if pr.display_state() == "draft" {
        return div().text_color(hsla(palette.warn)).child(format!(
            "Draft · Mark ready before merging · {}",
            anvil_client::presentation::check_note(checks)
        ));
    }
    if pr.state != "open" {
        return render_closed_merge_box(pr, palette);
    }
    let protected = is_protected_base(&pr.base_branch);
    let mut note = anvil_client::presentation::check_note(checks);
    let warn = protected || anvil_client::presentation::check_warning(checks);
    if protected {
        note = format!(
            "{note} · {} is protected. Type the branch name to confirm.",
            pr.base_branch
        );
    }
    let focus = protected.then_some(InputTarget::MergeConfirm);
    card(palette, warn)
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(
            div()
                .text_size(px(12.0))
                .text_color(check_color(
                    palette,
                    anvil_client::presentation::check_tone(checks),
                ))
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

fn render_pr_rail(pr: &PullRequest, palette: &Palette, cx: &mut Context<AnvilApp>) -> Div {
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
        .child(rail_link_kv(
            "pr-rail-sha",
            "head sha",
            short_sha(&pr.head_sha),
            sha_route,
            true,
            palette,
            cx,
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
    }
    .at_commit(&pr.head_sha);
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

fn render_pr_checks(
    checks: ChecksView<'_>,
    palette: &Palette,
    now_secs: i64,
    live: bool,
    cx: &gpui::App,
) -> AnyElement {
    let checks = match checks {
        ChecksView::Ready([]) => return empty_line("no check runs for head commit", palette),
        ChecksView::Ready(runs) => runs,
        ChecksView::Loading => return empty_line("loading checks…", palette),
        ChecksView::Unavailable(error) => {
            let note = anvil_client::presentation::check_note(None);
            return error_line(
                error.map_or_else(|| note.clone(), |e| format!("{note}: {e}")),
                palette,
            )
            .into_any_element();
        }
    };
    let sorted = sort_checks(checks);
    let mut list = div().flex().flex_col().gap(px(6.0));
    for run in sorted {
        let moving = anvil_client::presentation::check_active(&run, live, now_secs);
        list = list.child(
            div()
                .border_b_1()
                .border_color(hsla(palette.line))
                .py(px(anvil_client::presentation::ROW_SPACE))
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
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .when(moving, |el| {
                                    el.child(signal(&run.name, hsla(palette.link), true, cx))
                                })
                                .font_family(MONO_FONT)
                                .child(run.name),
                        )
                        .when(!run.summary.is_empty(), |el| {
                            el.child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(hsla(palette.mute))
                                    .child(run.summary),
                            )
                        }),
                )
                .child(run_state(run.state, run.updated_at, palette, now_secs)),
        );
    }
    list.into_any_element()
}

fn pr_filter(repo: &str, all: bool, palette: &Palette, cx: &mut Context<AnvilApp>) -> Div {
    let r_open = repo.to_owned();
    let r_all = repo.to_owned();
    div()
        .flex()
        .flex_row()
        .gap(px(4.0))
        .child(
            bracket_btn("prs-open", "Open", palette, !all, false, false).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.navigate(
                        Route::Prs {
                            repo: r_open.clone(),
                            all: false,
                        },
                        cx,
                    );
                },
            )),
        )
        .child(
            bracket_btn("prs-all", "All", palette, all, false, false).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.navigate(
                        Route::Prs {
                            repo: r_all.clone(),
                            all: true,
                        },
                        cx,
                    );
                },
            )),
        )
}

fn pr_title(pr: &PullRequest, palette: &Palette, cx: &mut Context<AnvilApp>) -> Div {
    let editable = pr.clone();
    div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(8.0))
        .child(super::style::glyph(
            anvil_client::presentation::pull_icon(pr.display_state()),
            state_color(palette, pr.display_state()),
            18.,
        ))
        .child(
            div()
                .text_size(px(16.))
                .font_weight(FontWeight::BOLD)
                .child(format!("#{}", pr.number)),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .text_size(px(16.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(pr.title.clone()),
        )
        .child(pill(
            pr.display_state().to_owned(),
            state_color(palette, pr.display_state()),
        ))
        .child(
            bracket_btn("pr-edit", "Edit", palette, false, false, false).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.open_pull_editor(Some(&editable), cx);
                },
            )),
        )
}

pub(super) fn pr_markdown(state: &AppState, pr: &PullRequest) -> MdContext {
    MdContext {
        repo: Some(pr.repo.clone()),
        git_ref: Some(pr.head_branch.clone()),
        base_dir: String::new(),
        commits_enabled: state.capabilities.supports_browse(),
        ..MdContext::default()
    }
    .at_commit(&pr.head_sha)
}

fn run_state(state: String, updated_at: i64, palette: &Palette, now_secs: i64) -> Div {
    let class = classify_check_state(&state);
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .child(
            div()
                .text_size(px(11.0))
                .text_color(hsla(palette.mute))
                .child(ago(updated_at, now_secs)),
        )
        .child(pill(state, check_color(palette, class)))
}
