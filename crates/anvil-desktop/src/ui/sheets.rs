use anvil_client::{
    AppState, CheckRun, PromotionStep, SearchKey, SearchResult, classify_check_state,
    is_protected_base, open_promotion_pr, promotion_pair, sort_checks,
};
use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, SharedString, div, px};

use crate::model::config::{DiffMode, SchemeChoice};
use crate::model::controller::{ActiveSheet, BusyAction};
use crate::model::fmt::short_sha;
use crate::model::keys::HELP_ENTRIES;
use crate::model::route::{PrTab, Route};
use crate::model::theme::{Palette, RgbaColor};

use super::AnvilApp;
use super::input::{InputTarget, text_field_box};
use super::meta::render_search_hits;
use super::style::{MONO_FONT, bracket_btn, card, check_color, empty_line, error_line, hsla, pill};

#[must_use]
pub(crate) fn render_sheet(
    app: &AnvilApp,
    state: &AppState,
    sheet: ActiveSheet,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> AnyElement {
    let body = if app.ui.confirm_close {
        close_prompt(sheet, palette, cx)
    } else {
        match sheet {
            ActiveSheet::PullEditor => super::pr_editor::render(app, state, palette, cx),
            ActiveSheet::Help => render_help_sheet(palette, cx),
            ActiveSheet::Settings => render_settings_sheet(app, palette, cx),
            ActiveSheet::Search => render_search_sheet(app, state, palette, cx),
            ActiveSheet::Merge => render_merge_sheet(app, state, palette, cx),
            ActiveSheet::Promote => render_promote_sheet(app, state, palette, cx),
        }
    };
    let modal = card(palette, false)
        .p(px(anvil_client::presentation::SHEET_SPACE))
        .id("sheet-card")
        .occlude()
        .w_full()
        .max_w(px(620.0))
        .max_h_full()
        .overflow_y_scroll()
        .on_click(|_, _, cx| cx.stop_propagation())
        .child(body);

    div()
        .id("sheet-scrim")
        .occlude()
        .p(px(20.))
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .bg(hsla(RgbaColor::rgba(0x00_00_00, 148)))
        .on_click(cx.listener(|this, _, _, cx| this.close_sheet(cx)))
        .child(modal)
        .into_any_element()
}

fn close_prompt(sheet: ActiveSheet, palette: &Palette, cx: &mut Context<AnvilApp>) -> AnyElement {
    let (question, label) = if sheet == ActiveSheet::PullEditor {
        (
            "Close and reset branch choices? Your text draft will be kept.",
            "Close",
        )
    } else {
        ("Discard the typed confirmation?", "Discard")
    };
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(question)
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(10.))
                .child(
                    bracket_btn("keep-editing", "Keep editing", palette, true, false, false)
                        .on_click(cx.listener(|this, _, _, cx| this.close_sheet(cx))),
                )
                .child(
                    bracket_btn("discard", label, palette, false, true, false).on_click(
                        cx.listener(move |this, _, _, cx| this.close_sheet_if(sheet, cx)),
                    ),
                ),
        )
        .into_any_element()
}

pub(super) fn sheet_header(title: &str, palette: &Palette, cx: &mut Context<AnvilApp>) -> Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .pb(px(8.0))
        .mb(px(10.0))
        .border_b_1()
        .border_color(hsla(palette.line))
        .child(
            div()
                .text_size(px(14.0))
                .font_weight(FontWeight::BOLD)
                .text_color(hsla(palette.fg))
                .child(title.to_owned()),
        )
        .child(
            bracket_btn("sheet-close", "esc", palette, false, false, false)
                .on_click(cx.listener(|this, _, _, cx| this.close_sheet(cx))),
        )
}

fn render_help_sheet(palette: &Palette, cx: &mut Context<AnvilApp>) -> AnyElement {
    let mut rows =
        div()
            .flex()
            .flex_col()
            .gap(px(5.0))
            .child(sheet_header("keyboard shortcuts", palette, cx));
    for (keys, desc) in HELP_ENTRIES {
        rows = rows.child(
            div()
                .flex()
                .flex_row()
                .justify_between()
                .py(px(3.0))
                .border_b_1()
                .border_color(hsla(palette.line))
                .text_size(px(12.0))
                .child(pill(keys, hsla(palette.accent)).font_family(MONO_FONT))
                .child(div().text_color(hsla(palette.fg)).child(desc)),
        );
    }
    rows.into_any_element()
}

fn render_settings_sheet(
    app: &AnvilApp,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> AnyElement {
    let mut col = div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(sheet_header("settings", palette, cx))
        .child(settings_input(
            app,
            "server url",
            &app.settings_url,
            "http://127.0.0.1:4100",
            InputTarget::SettingsUrl,
            false,
            palette,
            cx,
        ))
        .child(settings_input(
            app,
            "bearer token (optional)",
            &app.settings_token,
            "token…",
            InputTarget::SettingsToken,
            true,
            palette,
            cx,
        ))
        .child(
            div().flex().flex_row().justify_end().child(
                bracket_btn("cfg-reconnect", "reconnect", palette, true, false, false)
                    .on_click(cx.listener(|this, _, _, cx| this.apply_server_reconnect(cx))),
            ),
        )
        .child(render_scheme_picker(app.ui.prefs.scheme, palette, cx))
        .child(render_diff_mode_picker(app.ui.prefs.diff, palette, cx))
        .child(settings_input(
            app,
            "collapse diff files over N lines",
            &app.settings_collapse,
            "400",
            InputTarget::SettingsCollapse,
            false,
            palette,
            cx,
        ))
        .child(settings_input(
            app,
            "actor name on comments & merges",
            &app.settings_actor,
            "you",
            InputTarget::SettingsActor,
            false,
            palette,
            cx,
        ))
        .child(render_updates_section(&app.ui.update, palette, cx));
    if let Some(err) = &app.settings_error {
        col = col.child(error_line(err.clone(), palette));
    }
    col.into_any_element()
}

fn render_updates_section(
    state: &crate::model::updater::UpdateState,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let build = crate::model::updater::BuildInfo::current().display_version();
    let header = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .child(
            div()
                .text_size(px(11.0))
                .text_color(hsla(palette.mute))
                .child("app updates"),
        )
        .child(pill(format!("v{build}"), hsla(palette.mute)));
    div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .pt(px(8.0))
        .border_t_1()
        .border_color(hsla(palette.line))
        .child(header)
        .child(render_updates_body(state, palette, cx))
}

fn render_updates_body(
    state: &crate::model::updater::UpdateState,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    use crate::model::updater::UpdateState;

    let check_btn = |id: &'static str, label: &'static str, cx: &mut Context<AnvilApp>| {
        bracket_btn(id, label, palette, false, false, false)
            .on_click(cx.listener(|this, _, _, cx| this.check_for_updates(cx)))
    };
    match state {
        UpdateState::Idle => render_update_row(
            "checks GitHub Releases (jirathip-dev/anvil-ui)",
            hsla(palette.mute),
            Some(check_btn("upd-check", "check for updates", cx)),
        ),
        UpdateState::Checking => {
            render_update_row("checking GitHub Releases…", hsla(palette.mute), None)
        }
        UpdateState::UpToDate { latest_tag } => {
            let text = latest_tag.as_deref().map_or_else(
                || "✓ up to date".to_owned(),
                |t| format!("✓ up to date ({t})"),
            );
            render_update_row(
                &text,
                hsla(palette.ok),
                Some(check_btn("upd-recheck", "check again", cx)),
            )
        }
        UpdateState::Available(update) => render_available_update_row(update, palette, cx),
        UpdateState::Installing { tag, stage } => render_update_row(
            &format!("updating to {tag}: {}", stage.label()),
            hsla(palette.warn),
            None,
        ),
        UpdateState::Restarting { tag } => render_update_row(
            &format!("✓ installed {tag}, relaunching…"),
            hsla(palette.ok),
            None,
        ),
        UpdateState::Error(msg) => div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(error_line(msg.clone(), palette))
            .child(div().flex().flex_row().justify_end().child(check_btn(
                "upd-retry",
                "retry check",
                cx,
            ))),
    }
}

fn render_available_update_row(
    update: &crate::model::updater::AvailableUpdate,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let upd = update.clone();
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(
            div()
                .text_size(px(12.0))
                .text_color(hsla(palette.accent))
                .child(format!("update available: {}", update.tag)),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .gap(px(6.0))
                .child(
                    bracket_btn(
                        "upd-install",
                        "install & relaunch",
                        palette,
                        true,
                        false,
                        false,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.install_update(upd.clone(), cx);
                    })),
                )
                .child(
                    bracket_btn("upd-recheck", "recheck", palette, false, false, false)
                        .on_click(cx.listener(|this, _, _, cx| this.check_for_updates(cx))),
                ),
        )
}

fn render_update_row(text: &str, color: gpui::Hsla, action: Option<gpui::Stateful<Div>>) -> Div {
    let mut row = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(
            div()
                .text_size(px(12.0))
                .text_color(color)
                .child(text.to_owned()),
        );
    if let Some(btn) = action {
        row = row.child(btn);
    }
    row
}

#[allow(clippy::too_many_arguments, reason = "form row for settings sheet")]
fn settings_input(
    app: &AnvilApp,
    label: &str,
    value: &str,
    placeholder: &str,
    target: InputTarget,
    masked: bool,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let focused = app.active_input.as_ref() == Some(&target);
    let id = format!("cfg-{label}");
    div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(
            div()
                .text_size(px(11.0))
                .text_color(hsla(palette.mute))
                .child(label.to_owned()),
        )
        .child(
            text_field_box(id, value, placeholder, focused, false, masked, palette).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.focus_input(target.clone(), cx);
                }),
            ),
        )
}

fn render_scheme_picker(
    current: SchemeChoice,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let mut row = div().flex().flex_row().flex_wrap().gap(px(6.0));
    for choice in SchemeChoice::ALL {
        let label = choice.display_name();
        row = row.child(
            bracket_btn(
                format!("sch-{label}"),
                label,
                palette,
                choice == current,
                false,
                false,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.ui.prefs.scheme = choice;
                this.save_prefs_quiet();
                cx.notify();
            })),
        );
    }
    div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(
            div()
                .text_size(px(11.0))
                .text_color(hsla(palette.mute))
                .child("color scheme"),
        )
        .child(row)
}

fn render_diff_mode_picker(
    current: DiffMode,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(
            div()
                .text_size(px(11.0))
                .text_color(hsla(palette.mute))
                .child("default diff layout"),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .gap(px(6.0))
                .child(
                    bracket_btn(
                        "cfg-unified",
                        DiffMode::Unified.label(),
                        palette,
                        current == DiffMode::Unified,
                        false,
                        false,
                    )
                    .on_click(
                        cx.listener(|this, _, _, cx| this.set_diff_mode(DiffMode::Unified, cx)),
                    ),
                )
                .child(
                    bracket_btn(
                        "cfg-split",
                        DiffMode::Split.label(),
                        palette,
                        current == DiffMode::Split,
                        false,
                        false,
                    )
                    .on_click(
                        cx.listener(|this, _, _, cx| this.set_diff_mode(DiffMode::Split, cx)),
                    ),
                ),
        )
}

fn render_search_sheet_results(
    state: &AppState,
    repo_scope: Option<String>,
    query: &str,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> AnyElement {
    let key = SearchKey {
        repo: repo_scope.clone(),
        query: query.to_owned(),
        git_ref: None,
        limit: None,
    };
    let Some(slot) = state.searches.get(&key) else {
        return empty_line("searching…", palette);
    };
    let Some(res) = slot.data.as_ref() else {
        return slot.error.as_ref().map_or_else(
            || empty_line("searching…", palette),
            |err| error_line(err.clone(), palette).into_any_element(),
        );
    };
    let (files, matches, truncated) = match res {
        SearchResult::Repo(r) => (&r.files[..], &r.matches[..], r.truncated),
        SearchResult::Global(g) => (&g.files[..], &g.matches[..], g.truncated),
    };
    let q_nav = query.to_owned();
    div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(render_search_hits(
            state,
            files,
            matches,
            query,
            truncated,
            Some((8, 20)),
            palette,
            cx,
        ))
        .child(
            div().flex().flex_row().justify_end().child(
                bracket_btn(
                    "search-all-res",
                    "open full results",
                    palette,
                    false,
                    false,
                    false,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.navigate(
                        Route::Search {
                            repo: repo_scope.clone(),
                            query: q_nav.clone(),
                        },
                        cx,
                    );
                })),
            ),
        )
        .into_any_element()
}

fn render_search_sheet(
    app: &AnvilApp,
    state: &AppState,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> AnyElement {
    let repo_scope = app.ui.route().repo().map(str::to_owned);
    let title = repo_scope.as_deref().map_or_else(
        || "search all repositories".to_owned(),
        |r| format!("search {r}"),
    );
    let focused = app.active_input == Some(InputTarget::Search);
    let query = app.ui.search_query.trim().to_owned();
    let input = text_field_box(
        "sheet-search-input",
        &app.ui.search_query,
        "type to search code… (Enter for full results)",
        focused,
        false,
        false,
        palette,
    )
    .on_click(cx.listener(|this, _, _, cx| this.focus_input(InputTarget::Search, cx)));

    let body = if query.is_empty() {
        empty_line("type to search files and code lines", palette)
    } else {
        render_search_sheet_results(state, repo_scope, &query, palette, cx)
    };
    div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(sheet_header(&title, palette, cx))
        .child(input)
        .child(body)
        .into_any_element()
}

#[allow(
    clippy::too_many_arguments,
    reason = "confirm field binds prompt, target, value, and focus"
)]
fn render_confirm_field(
    id: &'static str,
    prompt: String,
    expected: &str,
    value: &str,
    target: InputTarget,
    active: Option<&InputTarget>,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let focused = active == Some(&target);
    div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            div()
                .text_size(px(12.0))
                .text_color(hsla(palette.warn))
                .child(prompt),
        )
        .child(
            text_field_box(id, value, expected, focused, false, false, palette)
                .on_click(cx.listener(move |this, _, _, cx| this.focus_input(target.clone(), cx))),
        )
}

#[allow(
    clippy::too_many_arguments,
    reason = "merge footer binds repo, PR number, base, and button state"
)]
fn render_merge_actions(
    repo: String,
    number: u64,
    base: String,
    protected: bool,
    can_merge: bool,
    busy: bool,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let btn_label = if busy {
        "merging…".to_owned()
    } else if protected {
        format!("merge into {base}")
    } else {
        "merge".to_owned()
    };
    div()
        .flex()
        .flex_row()
        .justify_end()
        .gap(px(8.0))
        .child(
            bracket_btn("merge-cancel", "cancel", palette, false, false, busy)
                .on_click(cx.listener(|this, _, _, cx| this.close_sheet(cx))),
        )
        .child(
            bracket_btn(
                "merge-confirm-btn",
                btn_label,
                palette,
                can_merge,
                protected,
                !can_merge,
            )
            .when(can_merge, |el| {
                el.on_click(cx.listener(move |this, _, _, cx| {
                    this.submit_merge(repo.clone(), number, base.clone(), cx);
                }))
            }),
        )
}

fn render_head_moved_actions(palette: &Palette, cx: &mut Context<AnvilApp>) -> Div {
    div()
        .flex()
        .flex_row()
        .justify_end()
        .gap(px(8.0))
        .child(
            bracket_btn("merge-cancel", "cancel", palette, false, false, false)
                .on_click(cx.listener(|this, _, _, cx| this.close_sheet(cx))),
        )
        .child(
            bracket_btn(
                "merge-load-new",
                "load new commits",
                palette,
                true,
                false,
                false,
            )
            .on_click(cx.listener(|this, _, _, cx| this.load_new_commits(cx))),
        )
}

fn head_checks<'a>(
    state: &'a AppState,
    repo: &str,
    sha: &str,
) -> Option<&'a [anvil_client::CheckRun]> {
    state
        .repo(repo)
        .and_then(|r| r.checks.get(sha))
        .filter(|c| c.error.is_none() && !c.stale)
        .and_then(|c| c.data.as_deref())
}

fn render_merge_sheet(
    app: &AnvilApp,
    state: &AppState,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> AnyElement {
    let Route::PrDetail { repo, number, .. } = app.ui.route() else {
        return empty_line("no active pull request", palette);
    };
    let Some(pr) = state
        .repo(repo)
        .and_then(|r| r.pr_details.get(number))
        .and_then(|d| d.pr.data.as_ref())
    else {
        return empty_line("loading pull request…", palette);
    };
    render_merge_body(app, state, repo, *number, pr, palette, cx)
}

fn render_merge_body(
    app: &AnvilApp,
    state: &AppState,
    repo: &str,
    number: u64,
    pr: &anvil_client::PullRequest,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> AnyElement {
    let Some(pinned) = &app.ui.merge else {
        return empty_line("no active pull request", palette);
    };
    let checks = head_checks(state, repo, &pinned.head_sha);
    let protected = is_protected_base(&pr.base_branch);
    let busy = app.ui.busy == Some(BusyAction::Merge);
    let can_merge =
        pr.can_request_merge() && (!protected || app.ui.typed_confirm == pr.base_branch) && !busy;
    let mut col = div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(sheet_header(&format!("merge #{number}"), palette, cx))
        .child(
            div()
                .text_size(px(13.0))
                .text_color(hsla(palette.fg))
                .child(format!("{} → {}", pr.head_branch, pr.base_branch)),
        )
        .child(render_checks_preview(checks, palette));
    if protected && !pinned.head_moved {
        let prompt = format!(
            "⛨ {} is a protected branch. Type `{}` to confirm:",
            pr.base_branch, pr.base_branch
        );
        col = col.child(render_confirm_field(
            "merge-confirm-input",
            prompt,
            &pr.base_branch,
            &app.ui.typed_confirm,
            InputTarget::MergeConfirm,
            app.active_input.as_ref(),
            palette,
            cx,
        ));
    }
    if let Some(e) = app
        .ui
        .error
        .as_ref()
        .filter(|e| e.action == BusyAction::Merge)
    {
        col = col.child(error_line(e.message.clone(), palette));
    }
    if pinned.head_moved {
        return col
            .child(render_head_moved_actions(palette, cx))
            .into_any_element();
    }
    col.child(render_merge_actions(
        repo.to_owned(),
        number,
        pr.base_branch.clone(),
        protected,
        can_merge,
        busy,
        palette,
        cx,
    ))
    .into_any_element()
}

fn render_promote_actions(
    repo: String,
    spec: String,
    done: bool,
    busy: bool,
    can_go: bool,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    div()
        .flex()
        .flex_row()
        .justify_end()
        .gap(px(8.0))
        .child(
            bracket_btn(
                "promote-cancel",
                if done { "close" } else { "cancel" },
                palette,
                false,
                false,
                busy,
            )
            .on_click(cx.listener(|this, _, _, cx| this.close_sheet(cx))),
        )
        .when(!done, |el| {
            el.child(
                bracket_btn(
                    "promote-go",
                    if busy { "promoting…" } else { "promote" },
                    palette,
                    can_go,
                    true,
                    !can_go,
                )
                .when(can_go, |b| {
                    b.on_click(cx.listener(move |this, _, _, cx| {
                        this.submit_promote(repo.clone(), &spec, cx);
                    }))
                }),
            )
        })
}

fn promote_plan_text(
    state: &AppState,
    repo: &str,
    cmp: &anvil_client::Compare,
    pair: &anvil_client::PromotionPair,
) -> String {
    let existing = state
        .repo(repo)
        .and_then(|r| r.prs.open.data.as_deref())
        .and_then(|prs| open_promotion_pr(prs, pair));
    existing.map_or_else(
        || {
            format!(
                "will open a new PR for {} commits and merge into {}",
                cmp.commits.len(),
                pair.to
            )
        },
        |pr| {
            format!(
                "will reuse open PR #{} and merge into {}",
                pr.number, pair.to
            )
        },
    )
}

fn render_promote_sheet(
    app: &AnvilApp,
    state: &AppState,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> AnyElement {
    let Route::Compare {
        repo,
        base,
        head,
        three_dot,
    } = app.ui.route()
    else {
        return empty_line("no active compare view", palette);
    };
    let spec = format!("{base}{}{head}", if *three_dot { "..." } else { ".." });
    let Some(cmp) = state
        .repo(repo)
        .and_then(|r| r.compares.get(&spec))
        .and_then(|s| s.data.as_ref())
    else {
        return empty_line("loading comparison…", palette);
    };
    let Some(pair) = promotion_pair(&cmp.base, &cmp.head) else {
        return empty_line(
            "promotion is only available for staging → protected base",
            palette,
        );
    };
    if state
        .repo(repo)
        .and_then(|r| r.prs.open.data.as_deref())
        .and_then(|prs| open_promotion_pr(prs, &pair))
        .is_some_and(|pr| pr.draft)
    {
        return empty_line("Mark the draft ready before promoting.", palette);
    }
    render_promote_body(app, state, repo, spec, cmp, &pair, palette, cx)
}

#[allow(
    clippy::too_many_arguments,
    reason = "promote body renders plan, checks, confirm field, progress, and actions"
)]
fn render_promote_body(
    app: &AnvilApp,
    state: &AppState,
    repo: &str,
    spec: String,
    cmp: &anvil_client::Compare,
    pair: &anvil_client::PromotionPair,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> AnyElement {
    let checks = head_checks(state, repo, &cmp.head_sha);
    let busy = app.ui.busy == Some(BusyAction::Promote);
    let done = matches!(
        app.ui.promote.as_ref().map(|p| &p.step),
        Some(PromotionStep::Done { .. })
    );
    let can_go = app.ui.typed_confirm == pair.to && !busy && !done && cmp.ahead_by > 0;
    let plan = promote_plan_text(state, repo, cmp, pair);
    let mut col = div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(sheet_header(
            &format!("promote {} → {}", pair.from, pair.to),
            palette,
            cx,
        ))
        .child(
            div()
                .text_size(px(12.0))
                .text_color(hsla(palette.fg))
                .child(plan),
        )
        .child(render_checks_preview(checks, palette))
        .child(render_confirm_field(
            "promote-confirm-input",
            format!("⛨ Type `{}` to confirm promotion:", pair.to),
            &pair.to,
            &app.ui.typed_confirm,
            InputTarget::PromoteConfirm,
            app.active_input.as_ref(),
            palette,
            cx,
        ));
    if let Some(progress) = &app.ui.promote {
        col = col.child(render_promote_progress(repo, &progress.step, palette, cx));
    }
    if let Some(e) = app
        .ui
        .error
        .as_ref()
        .filter(|e| e.action == BusyAction::Promote)
    {
        col = col.child(error_line(e.message.clone(), palette));
    }
    col.child(render_promote_actions(
        repo.to_owned(),
        spec,
        done,
        busy,
        can_go,
        palette,
        cx,
    ))
    .into_any_element()
}

fn render_promote_progress(
    repo: &str,
    step: &PromotionStep,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    match step {
        PromotionStep::Find => div()
            .text_size(px(12.0))
            .text_color(hsla(palette.mute))
            .child("1/3 checking existing promotion PR…"),
        PromotionStep::Open => div()
            .text_size(px(12.0))
            .text_color(hsla(palette.mute))
            .child("2/3 opening promotion PR…"),
        PromotionStep::Merge { pr_number } => div()
            .text_size(px(12.0))
            .text_color(hsla(palette.warn))
            .child(format!("3/3 merging PR #{pr_number}…")),
        PromotionStep::Done {
            pr_number,
            merge_sha,
        } => {
            let r = repo.to_owned();
            let num = *pr_number;
            let mut done_msg = div()
                .flex()
                .flex_row()
                .items_center()
                .text_color(hsla(palette.ok))
                .child(format!("✓ promoted via PR #{num}"));
            if let Some(sha) = merge_sha.as_deref() {
                done_msg = done_msg
                    .child(" (")
                    .child(div().font_family(MONO_FONT).child(short_sha(sha)))
                    .child(")");
            }
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .text_size(px(12.0))
                .child(done_msg)
                .child(
                    div()
                        .id(SharedString::from("promote-done-pr"))
                        .text_color(hsla(palette.link))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.navigate(
                                Route::PrDetail {
                                    repo: r.clone(),
                                    number: num,
                                    tab: PrTab::Conversation,
                                    target_comment: None,
                                },
                                cx,
                            );
                        }))
                        .child("open PR →"),
                )
        }
    }
}

fn render_checks_preview(checks: Option<&[CheckRun]>, palette: &Palette) -> Div {
    let Some(checks) = checks.filter(|runs| !runs.is_empty()) else {
        return div()
            .text_size(px(11.0))
            .text_color(hsla(palette.mute))
            .child(anvil_client::presentation::check_note(checks));
    };
    let sorted = sort_checks(checks);
    let mut box_el = div().flex().flex_col().gap(px(3.0));
    for run in sorted.iter().take(6) {
        let cls = classify_check_state(&run.state);
        box_el = box_el.child(
            div()
                .flex()
                .flex_row()
                .justify_between()
                .text_size(px(11.0))
                .child(div().text_color(hsla(palette.fg)).child(run.name.clone()))
                .child(pill(run.state.clone(), check_color(palette, cls))),
        );
    }
    box_el
}
