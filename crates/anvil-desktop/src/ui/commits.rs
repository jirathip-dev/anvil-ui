//! Commits log, Commit detail, Compare (+ 1-click Promote), and Branches views.

use anvil_client::{
    AppState, CommitLogKey, CommitSummary, is_protected_base, parse_diff, promotion_pair,
};
use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, SharedString, div, px};

use crate::model::controller::ActiveSheet;
use crate::model::fmt::{ago, day, plural, short_sha};
use crate::model::route::{PrTab, Route};
use crate::model::theme::Palette;

use super::AnvilApp;
use super::code::ref_switcher;
use super::diffview::render_diff_files;
use super::style::{
    MONO_FONT, bracket_btn, card, empty_line, hsla, list_row, load_gate, pill, section_heading,
    state_color,
};

const COMMITS_PAGE_SIZE: usize = 50;

/// Renders paginated commit history grouped by day (`/{repo}/commits/{ref}`).
#[allow(
    clippy::too_many_arguments,
    reason = "commits view requires repo, optional ref, skip offset, palette, and clock"
)]
#[must_use]
pub(crate) fn render_commits(
    app: &AnvilApp,
    state: &AppState,
    repo: &str,
    git_ref: Option<&str>,
    skip: usize,
    palette: &Palette,
    now_secs: i64,
    cx: &mut Context<AnvilApp>,
) -> AnyElement {
    if !state.capabilities.supports_browse() {
        return empty_line("commits not available on this server", palette);
    }
    let info = find_repo(state, repo);
    let Some(ref_name) = git_ref
        .map(str::to_owned)
        .or_else(|| info.map(|r| r.default_branch.clone()))
    else {
        return load_gate(Some(&state.repos), palette)
            .unwrap_or_else(|| empty_line("no such repo", palette));
    };
    let key = CommitLogKey {
        git_ref: ref_name.clone(),
        skip,
        limit: COMMITS_PAGE_SIZE,
    };
    let entry = state.repo(repo).and_then(|r| r.commits.get(&key));
    if let Some(gate) = load_gate(entry, palette) {
        return gate;
    }
    let Some(log) = entry.and_then(|e| e.data.as_ref()) else {
        return empty_line("no commits", palette);
    };
    let mut root = div()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(render_commits_header(repo, &ref_name, info, palette, cx));
    if log.commits.is_empty() {
        root = root.child(empty_line("no commits", palette));
    } else {
        root = root.child(render_commit_rows(
            app,
            repo,
            &log.commits,
            palette,
            now_secs,
            cx,
        ));
    }
    if skip > 0 || log.has_more {
        root = root.child(render_pager(
            repo,
            &ref_name,
            skip,
            log.has_more,
            palette,
            cx,
        ));
    }
    root.into_any_element()
}

fn render_commits_header(
    repo: &str,
    ref_name: &str,
    info: Option<&anvil_client::RepoInfo>,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let code_target = Route::tree(repo, ref_name, "");
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .flex_wrap()
        .gap(px(8.0))
        .child(ref_switcher(
            ref_name,
            info,
            |b| Route::Commits {
                repo: repo.to_owned(),
                git_ref: Some(b.to_owned()),
                skip: 0,
            },
            palette,
            cx,
        ))
        .child(
            bracket_btn("commits-code", "code", palette, false, false, false).on_click(
                cx.listener(move |this, _, _, cx| this.navigate(code_target.clone(), cx)),
            ),
        )
}

/// Renders one commit detail with metadata, parent links, body, and syntax-highlighted diff.
#[must_use]
pub(crate) fn render_commit(
    app: &AnvilApp,
    state: &AppState,
    repo: &str,
    sha: &str,
    palette: &Palette,
    now_secs: i64,
    cx: &mut Context<AnvilApp>,
) -> AnyElement {
    if !state.capabilities.supports_browse() {
        return empty_line("commits not available on this server", palette);
    }
    let entry = state.repo(repo).and_then(|r| r.commit_details.get(sha));
    if let Some(gate) = load_gate(entry, palette) {
        return gate;
    }
    let Some(detail) = entry.and_then(|e| e.data.as_ref()) else {
        return empty_line("commit not found", palette);
    };
    let c = &detail.commit;
    let files = parse_diff(&detail.diff);
    let mut root = div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            div()
                .text_size(px(15.0))
                .font_weight(FontWeight::BOLD)
                .child(c.summary.clone()),
        )
        .child(render_commit_meta(repo, c, palette, now_secs, cx));
    if !c.body.trim().is_empty() {
        root = root.child(
            card(palette, false)
                .font_family(MONO_FONT)
                .text_size(px(12.0))
                .child(c.body.trim().to_owned()),
        );
    }
    root.child(render_diff_files(
        app,
        &files,
        detail.diff_truncated,
        None,
        palette,
        now_secs,
        cx,
    ))
    .into_any_element()
}

fn render_commit_meta(
    repo: &str,
    c: &CommitSummary,
    palette: &Palette,
    now_secs: i64,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let browse_target = Route::tree(repo, &c.sha, "");
    let mut meta = div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(10.0))
        .text_size(px(12.0))
        .text_color(hsla(palette.mute))
        .child(c.author_name.clone())
        .child(ago(c.author_time, now_secs))
        .child(
            div()
                .font_family(MONO_FONT)
                .text_color(hsla(palette.info))
                .child(c.sha.clone()),
        );
    for (idx, parent) in c.parents.iter().enumerate() {
        let target = Route::Commit {
            repo: repo.to_owned(),
            sha: parent.clone(),
        };
        meta = meta.child(
            div()
                .id(SharedString::from(format!("par-{idx}")))
                .flex()
                .flex_row()
                .gap(px(4.0))
                .text_color(hsla(palette.link))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| this.navigate(target.clone(), cx)))
                .child("parent")
                .child(div().font_family(MONO_FONT).child(short_sha(parent))),
        );
    }
    meta.child(
        bracket_btn("commit-browse", "browse", palette, false, false, false)
            .on_click(cx.listener(move |this, _, _, cx| this.navigate(browse_target.clone(), cx))),
    )
}

/// Renders branch comparison (`/{repo}/compare/{base}...{head}`) with 1-click Promote banner.
#[allow(
    clippy::too_many_arguments,
    reason = "compare view requires base, head, three_dot, palette, clock"
)]
#[must_use]
pub(crate) fn render_compare(
    app: &AnvilApp,
    state: &AppState,
    repo: &str,
    base: &str,
    head: &str,
    three_dot: bool,
    palette: &Palette,
    now_secs: i64,
    cx: &mut Context<AnvilApp>,
) -> AnyElement {
    if !state.capabilities.supports_browse() {
        return empty_line("compare not available on this server", palette);
    }
    let sep = if three_dot { "..." } else { ".." };
    let key = format!("{base}{sep}{head}");
    let entry = state.repo(repo).and_then(|r| r.compares.get(&key));
    if let Some(gate) = load_gate(entry, palette) {
        return gate;
    }
    let Some(cmp) = entry.and_then(|e| e.data.as_ref()) else {
        return empty_line("comparison not found", palette);
    };
    let mut root = div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            div()
                .flex()
                .flex_row()
                .gap(px(6.0))
                .text_size(px(15.0))
                .font_weight(FontWeight::BOLD)
                .child(div().text_color(hsla(palette.info)).child(base.to_owned()))
                .child("←")
                .child(div().text_color(hsla(palette.info)).child(head.to_owned())),
        )
        .child(render_compare_meta(
            state, repo, base, head, three_dot, cmp, palette, cx,
        ));
    let draft = draft_promotion(state, repo, base, head);
    if !draft && let Some(banner) = render_compare_promote(base, head, cmp.ahead_by, palette, cx) {
        root = root.child(banner);
    }
    if cmp.commits.is_empty() {
        root = root.child(empty_line(
            format!("{head} has nothing {base} doesn't"),
            palette,
        ));
    } else {
        root = root.child(render_commit_rows(
            app,
            repo,
            &cmp.commits,
            palette,
            now_secs,
            cx,
        ));
    }
    let files = parse_diff(&cmp.diff);
    root.child(render_diff_files(
        app,
        &files,
        cmp.diff_truncated,
        None,
        palette,
        now_secs,
        cx,
    ))
    .into_any_element()
}

#[allow(
    clippy::too_many_arguments,
    reason = "compare metadata bar shows ahead/behind, linked PR, and swap button"
)]
fn render_compare_meta(
    state: &AppState,
    repo: &str,
    base: &str,
    head: &str,
    three_dot: bool,
    cmp: &anvil_client::Compare,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let open_prs = state
        .repo(repo)
        .and_then(|r| r.prs.open.data.as_deref())
        .unwrap_or(&[]);
    let linked_pr = open_prs
        .iter()
        .filter(|p| p.state == "open" && p.head_branch == head && p.base_branch == base)
        .min_by_key(|p| p.number);
    let swap_target = Route::Compare {
        repo: repo.to_owned(),
        base: head.to_owned(),
        head: base.to_owned(),
        three_dot,
    };
    let mut meta = div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(10.0))
        .text_size(px(12.0))
        .child(
            div()
                .text_color(hsla(palette.ok))
                .child(format!("{} ahead", plural(cmp.ahead_by, "commit"))),
        )
        .child(
            div()
                .text_color(hsla(palette.bad))
                .child(format!("{} behind", cmp.behind_by)),
        );
    if let Some(pr) = linked_pr {
        let pr_target = Route::PrDetail {
            repo: repo.to_owned(),
            number: pr.number,
            tab: PrTab::Conversation,
            target_comment: None,
        };
        meta = meta
            .child(
                div()
                    .id("cmp-pr")
                    .text_color(hsla(palette.link))
                    .cursor_pointer()
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.navigate(pr_target.clone(), cx)),
                    )
                    .child(format!("#{}", pr.number)),
            )
            .child(pill(
                pr.display_state().to_owned(),
                state_color(palette, pr.display_state()),
            ));
    }
    meta.child(
        bracket_btn("cmp-swap", "swap", palette, false, false, false)
            .on_click(cx.listener(move |this, _, _, cx| this.navigate(swap_target.clone(), cx))),
    )
}

fn render_compare_promote(
    base: &str,
    head: &str,
    ahead_by: u64,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Option<Div> {
    let pair = promotion_pair(base, head)?;
    if ahead_by == 0 {
        return None;
    }
    let label = format!("promote {} → {}…", pair.from, pair.to);
    Some(
        card(palette, true)
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .child(div().text_color(hsla(palette.warn)).child("⛨ protected"))
            .child(
                bracket_btn("cmp-promote", label, palette, false, true, false).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.open_sheet_focus(
                            ActiveSheet::Promote,
                            Some(super::input::InputTarget::PromoteConfirm),
                            cx,
                        );
                    }),
                ),
            ),
    )
}

/// Renders the Branches view (`/{repo}/branches`) with promotion shortcut and protected marks.
#[must_use]
pub(crate) fn render_branches(
    app: &AnvilApp,
    state: &AppState,
    repo: &str,
    palette: &Palette,
    now_secs: i64,
    cx: &mut Context<AnvilApp>,
) -> AnyElement {
    let info = find_repo(state, repo);
    if !state.capabilities.supports_browse() {
        return render_branches_fallback(app, state, info, palette);
    }
    let entry = state.repo(repo).map(|r| &r.branches);
    if let Some(gate) = load_gate(entry, palette) {
        return gate;
    }
    let mut list = entry.and_then(|e| e.data.clone()).unwrap_or_default();
    if list.is_empty() {
        return empty_line("no branches", palette);
    }
    list.sort_by(|a, b| {
        b.default
            .cmp(&a.default)
            .then_with(|| b.timestamp.cmp(&a.timestamp))
    });
    let def_name = list.iter().find(|b| b.default).map(|b| b.name.clone());
    let mut root = div().flex().flex_col().gap(px(6.0));
    if let Some(promo) = promote_shortcut_card(repo, &list, palette, cx) {
        root = root.child(promo);
    }
    for (idx, br) in list.iter().enumerate() {
        root = root.child(render_branch_row(
            app,
            repo,
            br,
            idx,
            def_name.as_deref(),
            palette,
            now_secs,
            cx,
        ));
    }
    root.into_any_element()
}

fn render_branches_fallback(
    app: &AnvilApp,
    state: &AppState,
    info: Option<&anvil_client::RepoInfo>,
    palette: &Palette,
) -> AnyElement {
    let Some(repo_info) = info else {
        return load_gate(Some(&state.repos), palette)
            .unwrap_or_else(|| empty_line("no such repo", palette));
    };
    let mut root = div().flex().flex_col();
    for (idx, name) in repo_info.branches.iter().enumerate() {
        root = root.child(
            list_row(format!("br-s-{idx}"), app.ui.selected_row == idx, palette).child(
                branch_name_marks(name, name == &repo_info.default_branch, palette),
            ),
        );
    }
    root.into_any_element()
}

#[allow(
    clippy::too_many_arguments,
    reason = "branch row needs repo, branch, index, default branch, palette, clock"
)]
fn render_branch_row(
    app: &AnvilApp,
    repo: &str,
    br: &anvil_client::Branch,
    idx: usize,
    def_name: Option<&str>,
    palette: &Palette,
    now_secs: i64,
    cx: &mut Context<AnvilApp>,
) -> gpui::Stateful<Div> {
    let tree_target = Route::tree(repo, &br.name, "");
    let actions = render_branch_actions(repo, br, idx, def_name, palette, cx);
    list_row(format!("br-{idx}"), app.ui.selected_row == idx, palette)
        .on_click(cx.listener(move |this, _, _, cx| this.navigate(tree_target.clone(), cx)))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(branch_name_marks(&br.name, br.default, palette))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(6.0))
                        .text_size(px(11.0))
                        .text_color(hsla(palette.mute))
                        .child(
                            div()
                                .font_family(MONO_FONT)
                                .text_color(hsla(palette.info))
                                .child(short_sha(&br.sha)),
                        )
                        .child(format!(
                            "{} · {} · {}",
                            br.summary,
                            br.author,
                            ago(br.timestamp, now_secs)
                        )),
                ),
        )
        .child(actions)
}

fn render_branch_actions(
    repo: &str,
    br: &anvil_client::Branch,
    idx: usize,
    def_name: Option<&str>,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let log_target = Route::Commits {
        repo: repo.to_owned(),
        git_ref: Some(br.name.clone()),
        skip: 0,
    };
    let mut actions = div().flex().flex_row().items_center().gap(px(8.0));
    if !br.default
        && let Some(def) = def_name
    {
        let cmp_target = Route::Compare {
            repo: repo.to_owned(),
            base: def.to_owned(),
            head: br.name.clone(),
            three_dot: true,
        };
        actions = actions.child(
            div()
                .id(SharedString::from(format!("br-cmp-{idx}")))
                .flex()
                .flex_row()
                .gap(px(4.0))
                .text_size(px(11.0))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| this.navigate(cmp_target.clone(), cx)))
                .child(
                    div()
                        .text_color(hsla(palette.ok))
                        .child(format!("↑{}", br.ahead)),
                )
                .child(
                    div()
                        .text_color(hsla(palette.bad))
                        .child(format!("↓{}", br.behind)),
                ),
        );
    }
    actions.child(
        bracket_btn(format!("br-log-{idx}"), "log", palette, false, false, false)
            .on_click(cx.listener(move |this, _, _, cx| this.navigate(log_target.clone(), cx))),
    )
}

fn find_repo<'a>(state: &'a AppState, repo: &str) -> Option<&'a anvil_client::RepoInfo> {
    state
        .repos
        .data
        .as_deref()
        .and_then(|list| list.iter().find(|r| r.name == repo))
}

fn render_commit_rows(
    app: &AnvilApp,
    repo: &str,
    commits: &[CommitSummary],
    palette: &Palette,
    now_secs: i64,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let mut box_el = div().flex().flex_col();
    let mut last_day = String::new();
    for (idx, c) in commits.iter().enumerate() {
        let d = day(c.author_time);
        if d != last_day {
            box_el = box_el.child(section_heading(d.clone(), palette));
            last_day = d;
        }
        let target = Route::Commit {
            repo: repo.to_owned(),
            sha: c.sha.clone(),
        };
        let short = if c.short_sha.is_empty() {
            short_sha(&c.sha)
        } else {
            c.short_sha.clone()
        };
        box_el = box_el.child(
            list_row(format!("cm-{idx}"), app.ui.selected_row == idx, palette)
                .on_click(cx.listener(move |this, _, _, cx| this.navigate(target.clone(), cx)))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(div().text_size(px(13.0)).child(c.summary.clone()))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(hsla(palette.mute))
                                .child(format!(
                                    "{} · {}",
                                    c.author_name,
                                    ago(c.author_time, now_secs)
                                )),
                        ),
                )
                .child(
                    div()
                        .font_family(MONO_FONT)
                        .text_size(px(12.0))
                        .text_color(hsla(palette.info))
                        .child(short),
                ),
        );
    }
    box_el
}

fn render_pager(
    repo: &str,
    ref_name: &str,
    skip: usize,
    has_more: bool,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let newer_target = Route::Commits {
        repo: repo.to_owned(),
        git_ref: Some(ref_name.to_owned()),
        skip: skip.saturating_sub(COMMITS_PAGE_SIZE),
    };
    let older_target = Route::Commits {
        repo: repo.to_owned(),
        git_ref: Some(ref_name.to_owned()),
        skip: skip + COMMITS_PAGE_SIZE,
    };
    div()
        .flex()
        .flex_row()
        .justify_between()
        .mt(px(8.0))
        .child(if skip > 0 {
            bracket_btn("cm-newer", "newer", palette, false, false, false)
                .on_click(
                    cx.listener(move |this, _, _, cx| this.navigate(newer_target.clone(), cx)),
                )
                .into_any_element()
        } else {
            div().into_any_element()
        })
        .child(if has_more {
            bracket_btn("cm-older", "older", palette, false, false, false)
                .on_click(
                    cx.listener(move |this, _, _, cx| this.navigate(older_target.clone(), cx)),
                )
                .into_any_element()
        } else {
            div().into_any_element()
        })
}

fn branch_name_marks(name: &str, is_default: bool, palette: &Palette) -> Div {
    let mut row = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .text_size(px(13.0))
        .child(div().font_weight(FontWeight::BOLD).child(name.to_owned()));
    if is_default {
        row = row.child(pill("default", hsla(palette.mute)));
    }
    if is_protected_base(name) {
        row = row.child(div().text_color(hsla(palette.warn)).child("⛨"));
    }
    row
}

fn promote_shortcut_card(
    repo: &str,
    branches: &[anvil_client::Branch],
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Option<gpui::Stateful<Div>> {
    if !branches.iter().any(|b| b.name == "staging") {
        return None;
    }
    let base = if branches.iter().any(|b| b.name == "main") {
        "main"
    } else if branches.iter().any(|b| b.name == "master") {
        "master"
    } else {
        return None;
    };
    let target = Route::Compare {
        repo: repo.to_owned(),
        base: base.to_owned(),
        head: "staging".to_owned(),
        three_dot: true,
    };
    Some(
        div()
            .id("br-promote-shortcut")
            .p(px(10.0))
            .rounded(px(8.0))
            .bg(hsla(palette.card))
            .border_1()
            .border_color(hsla(palette.edge))
            .cursor_pointer()
            .flex()
            .flex_row()
            .gap(px(8.0))
            .text_size(px(13.0))
            .on_click(cx.listener(move |this, _, _, cx| this.navigate(target.clone(), cx)))
            .child(div().text_color(hsla(palette.info)).child(base.to_owned()))
            .child("←")
            .child(div().text_color(hsla(palette.info)).child("staging"))
            .child(div().text_color(hsla(palette.mute)).child("compare")),
    )
}

fn draft_promotion(state: &AppState, repo: &str, base: &str, head: &str) -> bool {
    promotion_pair(base, head)
        .and_then(|pair| {
            state
                .repo(repo)
                .and_then(|r| r.prs.open.data.as_deref())
                .and_then(|prs| anvil_client::open_promotion_pr(prs, &pair))
        })
        .is_some_and(|pr| pr.draft)
}
