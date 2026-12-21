//! Search results page, repository Stats report, and Repo Settings (protection + mirror push).

use anvil_client::{
    AppState, FileHit, LineMatch, SearchKey, SearchResult, StatsReport, classify_check_state,
    parse_leak_hits,
};
use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, SharedString, div, px};

use crate::model::controller::{BusyAction, DoneBanner, default_branch_for, repo_settings_keys};
use crate::model::fmt::{ago, format_count, format_pct, match_segments, short_sha};
use crate::model::route::Route;
use crate::model::theme::Palette;

use super::AnvilApp;
use super::input::{InputTarget, text_field_box};
use super::style::{
    MONO_FONT, bracket_btn, card, check_color, empty_line, error_line, f32_from_pct, hsla,
    load_gate, pill, proportional_bar, ratio_f32, section_heading,
};

/// Renders the full Code Search page (scoped to one repo or all repos).
#[must_use]
pub(crate) fn render_search_page(
    app: &AnvilApp,
    state: &AppState,
    repo: Option<&str>,
    query: &str,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> AnyElement {
    let focused = app.active_input == Some(InputTarget::Search);
    let placeholder = repo.map_or_else(
        || "search code across all repos…".to_owned(),
        |r| format!("search code in {r}…"),
    );
    let input = text_field_box(
        "search-page-input",
        &app.ui.search_query,
        &placeholder,
        focused,
        false,
        false,
        palette,
    )
    .on_click(cx.listener(|this, _, _, cx| {
        this.focus_input(InputTarget::Search, cx);
    }));

    let trimmed = query.trim();
    if trimmed.is_empty() {
        return div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(input)
            .child(empty_line("type a query and press Enter", palette))
            .into_any_element();
    }

    let key = SearchKey {
        repo: repo.map(str::to_owned),
        query: trimmed.to_owned(),
        git_ref: None,
        limit: None,
    };
    let slot = state.searches.get(&key);
    if let Some(gated) = load_gate(slot, palette) {
        return div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(input)
            .child(gated)
            .into_any_element();
    }
    let Some(result) = slot.and_then(|s| s.data.as_ref()) else {
        return empty_line("no results", palette);
    };

    let (files, matches, truncated) = match result {
        SearchResult::Repo(r) => (&r.files[..], &r.matches[..], r.truncated),
        SearchResult::Global(g) => (&g.files[..], &g.matches[..], g.truncated),
    };
    let body = render_search_hits(state, files, matches, trimmed, truncated, None, palette, cx);
    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(input)
        .child(body)
        .into_any_element()
}

/// Shared search results renderer used by both the full Search page and the Search modal sheet.
#[must_use]
#[allow(
    clippy::too_many_arguments,
    reason = "shared between full search page and bounded modal"
)]
pub(crate) fn render_search_hits(
    state: &AppState,
    files: &[FileHit],
    matches: &[LineMatch],
    query: &str,
    truncated: bool,
    cap: Option<(usize, usize)>,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let (file_cap, line_cap) = cap.unwrap_or((files.len(), matches.len()));
    let mut root = div().flex().flex_col().gap(px(8.0));
    if files.is_empty() && matches.is_empty() {
        return root.child(empty_line("no matches", palette));
    }
    let summary = format!(
        "{} files · {} line matches{}",
        files.len(),
        matches.len(),
        if truncated { " (truncated)" } else { "" }
    );
    root = root.child(
        div()
            .text_size(px(12.0))
            .text_color(hsla(palette.mute))
            .child(summary),
    );
    if !files.is_empty() {
        root = root.child(section_heading("files", palette));
        for (i, hit) in files.iter().take(file_cap).enumerate() {
            root = root.child(render_file_hit(state, hit, i, palette, cx));
        }
    }
    if !matches.is_empty() {
        root = root.child(section_heading("matches", palette));
        for (i, m) in matches.iter().take(line_cap).enumerate() {
            root = root.child(render_line_match(state, m, query, i, palette, cx));
        }
    }
    root
}

fn render_file_hit(
    state: &AppState,
    hit: &FileHit,
    idx: usize,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> gpui::Stateful<Div> {
    let repo = hit.repo.clone();
    let default_ref = state
        .repos
        .data
        .as_deref()
        .and_then(|rs| default_branch_for(rs, &hit.repo))
        .unwrap_or_else(|| "main".to_owned());
    let rest = format!("{default_ref}/{}", hit.path);
    div()
        .id(SharedString::from(format!("fhit-{idx}")))
        .px(px(8.0))
        .py(px(4.0))
        .rounded(px(4.0))
        .cursor_pointer()
        .text_size(px(12.0))
        .text_color(hsla(palette.link))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.navigate(
                Route::Blob {
                    repo: repo.clone(),
                    rest: rest.clone(),
                    line: None,
                },
                cx,
            );
        }))
        .child(format!("{}/{}", hit.repo, hit.path))
}

fn render_line_match(
    state: &AppState,
    m: &LineMatch,
    query: &str,
    idx: usize,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> gpui::Stateful<Div> {
    let repo = m.repo.clone();
    let default_ref = state
        .repos
        .data
        .as_deref()
        .and_then(|rs| default_branch_for(rs, &m.repo))
        .unwrap_or_else(|| "main".to_owned());
    let rest = format!("{default_ref}/{}", m.path);
    let line_no = m.line;
    let mut text_row = div()
        .flex()
        .flex_row()
        .flex_wrap()
        .font_family(MONO_FONT)
        .text_size(px(12.0));
    for (seg, is_hit) in match_segments(m.text.trim(), query) {
        if is_hit {
            text_row = text_row.child(
                div()
                    .px(px(2.0))
                    .rounded(px(2.0))
                    .bg(hsla(palette.mark_bg))
                    .text_color(hsla(palette.fg))
                    .child(seg),
            );
        } else {
            text_row = text_row.child(div().text_color(hsla(palette.fg)).child(seg));
        }
    }

    div()
        .id(SharedString::from(format!("lhit-{idx}")))
        .px(px(8.0))
        .py(px(5.0))
        .rounded(px(4.0))
        .border_b_1()
        .border_color(hsla(palette.line))
        .cursor_pointer()
        .on_click(cx.listener(move |this, _, _, cx| {
            this.navigate(
                Route::Blob {
                    repo: repo.clone(),
                    rest: rest.clone(),
                    line: Some(line_no),
                },
                cx,
            );
        }))
        .child(
            div()
                .flex()
                .flex_row()
                .text_size(px(11.0))
                .text_color(hsla(palette.link))
                .child(format!("{}/{}", m.repo, m.path))
                .child(div().font_family(MONO_FONT).child(format!(":L{line_no}"))),
        )
        .child(text_row)
}

/// Renders the repository Stats page (languages, LOC breakdown, quality ratchets/baselines,
/// checks, largest files, and 14-day hotspots).
#[must_use]
pub(crate) fn render_stats(
    state: &AppState,
    repo: &str,
    git_ref: Option<&str>,
    palette: &Palette,
    now_secs: i64,
    cx: &mut Context<AnvilApp>,
) -> AnyElement {
    let key = git_ref.unwrap_or("");
    let slot = state.repo(repo).and_then(|r| r.stats.get(key));
    if let Some(gated) = load_gate(slot, palette) {
        return gated;
    }
    let Some(report) = slot.and_then(|s| s.data.as_ref()) else {
        return empty_line("no stats available", palette);
    };

    let header = render_stats_header(repo, report, palette, now_secs, cx);
    let langs = render_stats_languages(report, palette);
    let loc = render_stats_loc(report, palette);
    let quality = render_stats_quality(report, palette);
    let files = render_stats_files(repo, report, palette, now_secs, cx);

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(header)
        .child(langs)
        .child(loc)
        .child(quality)
        .child(files)
        .into_any_element()
}

fn render_stats_header(
    repo: &str,
    report: &StatsReport,
    palette: &Palette,
    now_secs: i64,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let r_code = repo.to_owned();
    let g_ref = report.git_ref.clone();
    let check_cls = classify_check_state(&report.checks.state);
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .pb(px(8.0))
        .border_b_1()
        .border_color(hsla(palette.line))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .text_size(px(12.0))
                .child(pill(report.git_ref.clone(), hsla(palette.accent)))
                .child(
                    div()
                        .font_family(MONO_FONT)
                        .text_color(hsla(palette.info))
                        .child(short_sha(&report.stats.commit)),
                )
                .child(div().text_color(hsla(palette.mute)).child(format!(
                    "· {} files · {} loc · computed {}",
                    format_count(report.stats.files),
                    format_count(report.stats.loc.total_loc),
                    ago(report.computed_at, now_secs)
                ))),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(pill(
                    format!("checks: {}", report.checks.state),
                    check_color(palette, check_cls),
                ))
                .child(
                    bracket_btn("stats-code", "code", palette, false, false, false).on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.navigate(
                                Route::Tree {
                                    repo: r_code.clone(),
                                    rest: Some(g_ref.clone()),
                                },
                                cx,
                            );
                        }),
                    ),
                ),
        )
}

fn render_stats_languages(report: &StatsReport, palette: &Palette) -> Div {
    let bar_items: Vec<(f32, crate::model::theme::RgbaColor)> = report
        .stats
        .languages
        .iter()
        .enumerate()
        .map(|(i, l)| (f32_from_pct(l.loc_pct), palette.stat_color(i)))
        .collect();
    let mut box_el = div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(section_heading("languages", palette))
        .child(proportional_bar(&bar_items, palette));
    for (i, lang) in report.stats.languages.iter().take(12).enumerate() {
        box_el = box_el.child(
            div()
                .flex()
                .flex_row()
                .justify_between()
                .text_size(px(12.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .w(px(8.0))
                                .h(px(8.0))
                                .rounded(px(2.0))
                                .bg(hsla(palette.stat_color(i))),
                        )
                        .child(lang.language.clone()),
                )
                .child(div().text_color(hsla(palette.mute)).child(format!(
                    "{} · {} loc · {} files",
                    format_pct(lang.loc_pct),
                    format_count(lang.loc),
                    format_count(lang.files)
                ))),
        );
    }
    box_el
}

fn render_stats_loc(report: &StatsReport, palette: &Palette) -> Div {
    let loc = &report.stats.loc;
    let total = loc.total_loc.max(1);
    let bar_items = [
        (ratio_f32(loc.prod_loc, total), palette.accent),
        (ratio_f32(loc.test_loc, total), palette.ok),
        (ratio_f32(loc.docs_loc, total), palette.info),
        (ratio_f32(loc.config_loc, total), palette.warn),
    ];
    div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(section_heading("lines", palette))
        .child(proportional_bar(&bar_items, palette))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(12.0))
                .text_size(px(12.0))
                .text_color(hsla(palette.mute))
                .child(format!("prod {}", format_count(loc.prod_loc)))
                .child(format!("test {}", format_count(loc.test_loc)))
                .child(format!("docs {}", format_count(loc.docs_loc)))
                .child(format!("config {}", format_count(loc.config_loc)))
                .child(pill(
                    format!("test {} of code", format_pct(loc.test_pct)),
                    hsla(palette.ok),
                )),
        )
}

fn render_stats_quality(report: &StatsReport, palette: &Palette) -> Div {
    let gk = &report.stats.gatekeeper;
    if gk.ratchets.is_empty() && gk.baselines.is_empty() {
        return div();
    }
    let mut row = div().flex().flex_row().flex_wrap().gap(px(10.0));
    for r in &gk.ratchets {
        let ceiling = r
            .ceiling
            .map_or_else(|| "—".to_owned(), |c| format!("{c:.2}"));
        row = row.child(
            card(palette, false)
                .min_w(px(180.0))
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(hsla(palette.mute))
                        .child(r.name.clone()),
                )
                .child(
                    div()
                        .text_size(px(14.0))
                        .font_weight(FontWeight::BOLD)
                        .child(format!("ceiling {ceiling}")),
                ),
        );
    }
    for b in &gk.baselines {
        row = row.child(
            card(palette, false)
                .min_w(px(180.0))
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(hsla(palette.mute))
                        .child(b.name.clone()),
                )
                .child(
                    div()
                        .text_size(px(14.0))
                        .font_weight(FontWeight::BOLD)
                        .child(format!("{} entries", b.count)),
                ),
        );
    }
    div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(section_heading("quality", palette))
        .child(row)
}

fn stats_file_row(
    id: String,
    repo: &str,
    git_ref: &str,
    path: &str,
    meta: String,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> gpui::Stateful<Div> {
    let r = repo.to_owned();
    let rest = format!("{git_ref}/{path}");
    div()
        .id(SharedString::from(id))
        .flex()
        .flex_row()
        .justify_between()
        .text_size(px(12.0))
        .cursor_pointer()
        .on_click(cx.listener(move |this, _, _, cx| {
            this.navigate(
                Route::Blob {
                    repo: r.clone(),
                    rest: rest.clone(),
                    line: None,
                },
                cx,
            );
        }))
        .child(div().text_color(hsla(palette.link)).child(path.to_owned()))
        .child(div().text_color(hsla(palette.mute)).child(meta))
}

fn render_stats_files(
    repo: &str,
    report: &StatsReport,
    palette: &Palette,
    now_secs: i64,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let mut left = div()
        .flex_1()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(section_heading("largest files", palette));
    for (i, f) in report.stats.largest_files.iter().take(10).enumerate() {
        let meta = format!("{} loc", format_count(f.loc));
        left = left.child(stats_file_row(
            format!("st-lg-{i}"),
            repo,
            &report.git_ref,
            &f.path,
            meta,
            palette,
            cx,
        ));
    }

    let mut right = div()
        .flex_1()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(section_heading("hotspots (14d)", palette));
    for (i, h) in report.stats.hotspots_14d.iter().take(10).enumerate() {
        let meta = format!(
            "{} commits · {}",
            h.commits,
            ago(h.last_commit_time, now_secs)
        );
        right = right.child(stats_file_row(
            format!("st-hs-{i}"),
            repo,
            &report.git_ref,
            &h.path,
            meta,
            palette,
            cx,
        ));
    }

    div()
        .flex()
        .flex_row()
        .items_start()
        .gap(px(16.0))
        .child(left)
        .child(right)
}

/// Renders the Repo Settings view: branch protection (when supported) + leak-checked mirror push.
#[must_use]
pub(crate) fn render_settings(
    app: &AnvilApp,
    state: &AppState,
    repo: &str,
    palette: &Palette,
    now_secs: i64,
    cx: &mut Context<AnvilApp>,
) -> AnyElement {
    let (branches_k, checks_k, mirror_url_k, mirror_br_k) = repo_settings_keys(repo);
    let mut root = div().flex().flex_col().gap(px(16.0)).max_w(px(720.0));
    if state.capabilities.supports_protection() {
        root = root.child(render_protection_card(
            app,
            state,
            repo,
            &branches_k,
            &checks_k,
            palette,
            now_secs,
            cx,
        ));
    }
    root = root.child(render_mirror_card(
        app,
        state,
        repo,
        &mirror_url_k,
        &mirror_br_k,
        palette,
        cx,
    ));
    root.into_any_element()
}

fn protection_status_note(info: Option<(Option<i64>, bool)>, now_secs: i64) -> String {
    info.map_or_else(
        || "loading protection settings…".to_owned(),
        |(updated_at, owner_token_set)| {
            let upd = updated_at.map_or_else(
                || "never updated".to_owned(),
                |ts| format!("updated {}", ago(ts, now_secs)),
            );
            let tok = if owner_token_set {
                "owner token configured"
            } else {
                "no owner token"
            };
            format!("{upd} · {tok}")
        },
    )
}

fn render_protection_footer(
    repo: &str,
    busy: bool,
    saved: bool,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let r_save = repo.to_owned();
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_end()
        .gap(px(10.0))
        .when(saved, |el| {
            el.child(
                div()
                    .text_size(px(12.0))
                    .text_color(hsla(palette.ok))
                    .child("✓ saved"),
            )
        })
        .child(
            bracket_btn(
                "prot-save",
                if busy { "saving…" } else { "save" },
                palette,
                !busy,
                false,
                busy,
            )
            .when(!busy, |el| {
                el.on_click(cx.listener(move |this, _, _, cx| {
                    this.submit_protection(r_save.clone(), cx);
                }))
            }),
        )
}

fn draft_or(app: &AnvilApp, key: &str, fallback: impl FnOnce() -> String) -> String {
    if app.ui.drafts.contains_key(key) {
        app.ui.draft(key).to_owned()
    } else {
        fallback()
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "protection card binds two draft keys and server state"
)]
fn render_protection_card(
    app: &AnvilApp,
    state: &AppState,
    repo: &str,
    branches_k: &str,
    checks_k: &str,
    palette: &Palette,
    now_secs: i64,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let prot = state.repo(repo).and_then(|r| r.protection.data.as_ref());
    let branches_val = draft_or(app, branches_k, || {
        prot.map_or_else(String::new, |p| p.protected_branches.join(", "))
    });
    let checks_val = draft_or(app, checks_k, || {
        prot.map_or_else(String::new, |p| p.require_checks.join(", "))
    });
    let reject_co = app
        .ui
        .protect_reject_co_authored
        .unwrap_or_else(|| prot.is_some_and(|p| p.reject_co_authored_by));
    let busy = app.ui.busy == Some(BusyAction::ProtectionSave);
    let saved = app.ui.done == Some(DoneBanner::ProtectionSaved);
    let err = app
        .ui
        .error
        .as_ref()
        .filter(|e| e.action == BusyAction::ProtectionSave);
    let status_note =
        protection_status_note(prot.map(|p| (p.updated_at, p.owner_token_set)), now_secs);

    let mut box_el = card(palette, false)
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(section_heading("branch protection", palette))
        .child(
            div()
                .text_size(px(11.0))
                .text_color(hsla(palette.mute))
                .child(status_note),
        )
        .child(settings_field(
            app,
            "protected branches (comma/space separated)",
            branches_k,
            &branches_val,
            palette,
            cx,
        ))
        .child(settings_field(
            app,
            "required checks (comma/space separated)",
            checks_k,
            &checks_val,
            palette,
            cx,
        ))
        .child(render_protection_coauth_toggle(reject_co, palette, cx));
    if let Some(e) = err {
        box_el = box_el.child(error_line(e.message.clone(), palette));
    }
    box_el.child(render_protection_footer(repo, busy, saved, palette, cx))
}

fn render_protection_coauth_toggle(
    reject_co: bool,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let label = if reject_co {
        "✓ reject co-authored-by"
    } else {
        "  reject co-authored-by"
    };
    div().flex().flex_row().items_center().gap(px(8.0)).child(
        bracket_btn("prot-coauth", label, palette, reject_co, false, false).on_click(cx.listener(
            move |this, _, _, cx| {
                this.ui.protect_reject_co_authored = Some(!reject_co);
                cx.notify();
            },
        )),
    )
}

fn render_mirror_footer(
    repo: &str,
    busy: bool,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let r_push = repo.to_owned();
    div().flex().flex_row().justify_end().child(
        bracket_btn(
            "mirror-push",
            if busy { "pushing…" } else { "push" },
            palette,
            !busy,
            false,
            busy,
        )
        .when(!busy, |el| {
            el.on_click(cx.listener(move |this, _, _, cx| {
                this.submit_mirror_push(r_push.clone(), cx);
            }))
        }),
    )
}

fn render_mirror_card(
    app: &AnvilApp,
    state: &AppState,
    repo: &str,
    url_k: &str,
    branch_k: &str,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let url_val = app.ui.draft(url_k).to_owned();
    let br_val = draft_or(app, branch_k, || {
        state
            .repos
            .data
            .as_deref()
            .and_then(|rs| default_branch_for(rs, repo))
            .unwrap_or_else(|| "main".to_owned())
    });
    let busy = app.ui.busy == Some(BusyAction::MirrorPush);
    let err = app
        .ui
        .error
        .as_ref()
        .filter(|e| e.action == BusyAction::MirrorPush);

    let mut box_el = card(palette, false)
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(section_heading("mirror push", palette))
        .child(
            div()
                .text_size(px(11.0))
                .text_color(hsla(palette.mute))
                .child("secret leak check runs before every push (always enforced)"),
        )
        .child(settings_field(
            app,
            "remote url",
            url_k,
            &url_val,
            palette,
            cx,
        ))
        .child(settings_field(
            app, "branch", branch_k, &br_val, palette, cx,
        ));

    if let Some(DoneBanner::MirrorPushed { branch, sha }) = &app.ui.done {
        box_el = box_el.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .text_size(px(12.0))
                .text_color(hsla(palette.ok))
                .child(format!("✓ pushed {branch} ("))
                .child(div().font_family(MONO_FONT).child(short_sha(sha)))
                .child(") — leak check passed"),
        );
    }
    if let Some(e) = err {
        box_el = box_el.child(render_mirror_error(&e.message, palette));
    }
    box_el.child(render_mirror_footer(repo, busy, palette, cx))
}

fn render_mirror_error(message: &str, palette: &Palette) -> Div {
    let Some(hits) = parse_leak_hits(message) else {
        return error_line(message.to_owned(), palette);
    };
    let mut box_el = card(palette, true).flex().flex_col().gap(px(4.0)).child(
        div()
            .text_size(px(12.0))
            .font_weight(FontWeight::BOLD)
            .text_color(hsla(palette.bad))
            .child("push refused — potential secret leak detected:"),
    );
    for hit in hits {
        box_el = box_el.child(
            div()
                .text_size(px(11.0))
                .text_color(hsla(palette.warn))
                .child(format!("• {hit}")),
        );
    }
    box_el
}

fn settings_field(
    app: &AnvilApp,
    label: &str,
    key: &str,
    value: &str,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let target = InputTarget::Draft {
        key: key.to_owned(),
        multiline: false,
    };
    let focused = app.active_input.as_ref() == Some(&target);
    let k_owned = key.to_owned();
    let v_owned = value.to_owned();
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
            text_field_box(
                format!("sf-{key}"),
                value,
                label,
                focused,
                false,
                false,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.ui.drafts.contains_key(&k_owned) {
                    this.ui.set_draft(k_owned.clone(), v_owned.clone());
                }
                this.focus_input(target.clone(), cx);
            })),
        )
}
