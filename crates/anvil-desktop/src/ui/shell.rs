//! Top chrome: sticky header, breadcrumb, live SSE status dot, section tab bar, and stats strip.

use anvil_client::{AppState, ConnectionState, StatsReport};
use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, SharedString, div, px};

use crate::model::controller::ActiveSheet;
use crate::model::fmt::format_pct;
use crate::model::route::{Route, Section};
use crate::model::theme::Palette;

use super::AnvilApp;
use super::style::{bracket_btn, hsla, pill, proportional_bar};

/// Renders the sticky top bar (`anvil / {repo}`, back/forward, live dot, search, help, settings).
#[must_use]
pub(crate) fn render_header(
    app: &AnvilApp,
    state: &AppState,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let has_browse = state.capabilities.supports_browse();
    div()
        .w_full()
        .px(px(16.0))
        .py(px(10.0))
        .bg(hsla(palette.bg))
        .border_b_1()
        .border_color(hsla(palette.line))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .child(render_header_crumb(app, has_browse, palette, cx))
        .child(render_header_controls(app, state, has_browse, palette, cx))
}

fn render_header_crumb(
    app: &AnvilApp,
    has_browse: bool,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let repo = app.ui.route().repo().map(str::to_owned);
    let mut crumb = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .text_size(px(13.0))
        .child(
            bracket_btn(
                "nav-back",
                "←",
                palette,
                false,
                false,
                !app.ui.history.can_go_back(),
            )
            .on_click(cx.listener(|this, _, _, cx| this.go_back(cx))),
        )
        .child(
            bracket_btn(
                "nav-fwd",
                "→",
                palette,
                false,
                false,
                !app.ui.history.can_go_forward(),
            )
            .on_click(cx.listener(|this, _, _, cx| this.go_forward(cx))),
        )
        .child(
            div()
                .id("crumb-root")
                .ml(px(4.0))
                .text_color(hsla(palette.accent))
                .font_weight(FontWeight::BOLD)
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| this.navigate(Route::Repos, cx)))
                .child("anvil"),
        );

    if let Some(repo_name) = repo {
        let target = Route::repo_home(repo_name.clone(), has_browse);
        crumb = crumb
            .child(div().text_color(hsla(palette.mute)).child("/"))
            .child(
                div()
                    .id("crumb-repo")
                    .font_weight(FontWeight::BOLD)
                    .text_color(hsla(palette.fg))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| this.navigate(target.clone(), cx)))
                    .child(repo_name),
            );
    }
    crumb
}

fn render_header_update_pill(
    app: &AnvilApp,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Option<gpui::Stateful<Div>> {
    use crate::model::updater::UpdateState;
    let label = match &app.ui.update {
        UpdateState::Available(u) => format!("update {}", u.tag),
        UpdateState::Installing { stage, .. } => format!("update: {}", stage.label()),
        UpdateState::Restarting { .. } => "relaunching…".to_owned(),
        _ => return None,
    };
    Some(
        bracket_btn("hdr-update", label, palette, true, false, false).on_click(
            cx.listener(|this, _, _, cx| this.open_sheet_focus(ActiveSheet::Settings, None, cx)),
        ),
    )
}

fn render_header_controls(
    app: &AnvilApp,
    state: &AppState,
    has_browse: bool,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let (dot_color, dot_label) = connection_indicator(state.connection, palette);
    let mut controls = div().flex().flex_row().items_center().gap(px(6.0)).child(
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(5.0))
            .mr(px(6.0))
            .child(div().size(px(8.0)).rounded(px(4.0)).bg(hsla(dot_color)))
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(hsla(palette.mute))
                    .child(dot_label),
            ),
    );
    if let Some(update_pill) = render_header_update_pill(app, palette, cx) {
        controls = controls.child(update_pill);
    }
    if has_browse {
        controls = controls.child(
            bracket_btn(
                "hdr-search",
                "/",
                palette,
                app.ui.sheet == Some(ActiveSheet::Search),
                false,
                false,
            )
            .on_click(cx.listener(|this, _, _, cx| this.open_search_sheet(cx))),
        );
    }
    controls
        .child(
            bracket_btn(
                "hdr-help",
                "?",
                palette,
                app.ui.sheet == Some(ActiveSheet::Help),
                false,
                false,
            )
            .on_click(cx.listener(|this, _, _, cx| this.toggle_sheet(ActiveSheet::Help, cx))),
        )
        .child(
            bracket_btn(
                "hdr-settings",
                "⚙",
                palette,
                app.ui.sheet == Some(ActiveSheet::Settings),
                false,
                false,
            )
            .on_click(cx.listener(|this, _, _, cx| this.toggle_sheet(ActiveSheet::Settings, cx))),
        )
}

/// Renders the section tab row (global `[repos] [events]` or repo tabs).
#[must_use]
pub(crate) fn render_tabs(
    app: &AnvilApp,
    state: &AppState,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let active = app.ui.route().section();
    let mut bar = div()
        .w_full()
        .px(px(16.0))
        .py(px(6.0))
        .bg(hsla(palette.bg))
        .border_b_1()
        .border_color(hsla(palette.line))
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(6.0));

    let Some(repo) = app.ui.route().repo().map(str::to_owned) else {
        return bar
            .child(tab_item(
                "tab-repos",
                "repos",
                None,
                active == Some(Section::Repos),
                Route::Repos,
                palette,
                cx,
            ))
            .child(tab_item(
                "tab-events",
                "events",
                None,
                active == Some(Section::Events),
                Route::Events,
                palette,
                cx,
            ));
    };

    for (id, label, badge, section, target) in repo_tab_specs(&repo, state) {
        bar = bar.child(tab_item(
            id,
            label,
            badge,
            active == Some(section),
            target,
            palette,
            cx,
        ));
    }
    bar
}

fn repo_tab_specs(
    repo: &str,
    state: &AppState,
) -> Vec<(&'static str, &'static str, Option<u64>, Section, Route)> {
    let info = state
        .repos
        .data
        .as_deref()
        .and_then(|list| list.iter().find(|r| r.name == repo));
    let open_prs = info.map(|r| r.open_prs).filter(|&n| n > 0);
    let open_issues = info.map(|r| r.open_issues).filter(|&n| n > 0);
    let browse = state.capabilities.supports_browse();
    let has_stats = state.capabilities.supports_stats();
    let items: [(&str, &str, Option<u64>, Section, bool); 7] = [
        ("tab-code", "code", None, Section::Code, browse),
        ("tab-prs", "prs", open_prs, Section::Prs, true),
        ("tab-issues", "issues", open_issues, Section::Issues, true),
        ("tab-commits", "commits", None, Section::Commits, browse),
        ("tab-branches", "branches", None, Section::Branches, true),
        ("tab-stats", "stats", None, Section::Stats, has_stats),
        ("tab-settings", "settings", None, Section::Settings, true),
    ];
    items
        .into_iter()
        .filter(|(_, _, _, _, enabled)| *enabled)
        .map(|(id, label, badge, section, _)| {
            (id, label, badge, section, repo_tab_route(repo, section))
        })
        .collect()
}

fn repo_tab_route(repo: &str, section: Section) -> Route {
    let r = repo.to_owned();
    match section {
        Section::Code => Route::Tree {
            repo: r,
            rest: None,
        },
        Section::Prs => Route::Prs {
            repo: r,
            all: false,
        },
        Section::Issues => Route::Issues {
            repo: r,
            all: false,
        },
        Section::Commits => Route::Commits {
            repo: r,
            git_ref: None,
            skip: 0,
        },
        Section::Branches => Route::Branches { repo: r },
        Section::Stats => Route::Stats {
            repo: r,
            git_ref: None,
        },
        Section::Settings | Section::Repos | Section::Events => Route::Settings { repo: r },
    }
}

/// Renders the thin language stats strip under the tab bar on repo pages (except Stats itself).
#[must_use]
pub(crate) fn render_stats_strip(
    app: &AnvilApp,
    state: &AppState,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> AnyElement {
    if !state.capabilities.supports_stats() || matches!(app.ui.route(), Route::Stats { .. }) {
        return div().into_any_element();
    }
    let Some(repo) = app.ui.route().repo() else {
        return div().into_any_element();
    };
    let Some(report) = repo_default_stats(state, repo).filter(|r| !r.stats.languages.is_empty())
    else {
        return div().into_any_element();
    };
    let segments: Vec<(f32, _)> = report
        .stats
        .languages
        .iter()
        .enumerate()
        .map(|(i, l)| (f32_pct(l.loc_pct), palette.stat_color(i)))
        .collect();
    let repo_owned = repo.to_owned();
    div()
        .id("stats-strip")
        .w_full()
        .mb(px(12.0))
        .p(px(8.0))
        .rounded(px(6.0))
        .bg(hsla(palette.card))
        .border_1()
        .border_color(hsla(palette.line))
        .cursor_pointer()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.navigate(
                Route::Stats {
                    repo: repo_owned.clone(),
                    git_ref: None,
                },
                cx,
            );
        }))
        .child(proportional_bar(&segments, palette))
        .child(render_stats_strip_legend(report, palette))
        .into_any_element()
}

fn repo_default_stats<'a>(state: &'a AppState, repo: &str) -> Option<&'a StatsReport> {
    let def = state
        .repos
        .data
        .as_deref()?
        .iter()
        .find(|r| r.name == repo)?
        .default_branch
        .as_str();
    state.repo(repo)?.stats.get(def)?.data.as_ref()
}

fn render_stats_strip_legend(report: &StatsReport, palette: &Palette) -> Div {
    let mut top = div().flex().flex_row().items_center().gap(px(10.0));
    for (i, lang) in report.stats.languages.iter().take(3).enumerate() {
        top = top.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .child(
                    div()
                        .size(px(7.0))
                        .rounded(px(4.0))
                        .bg(hsla(palette.stat_color(i))),
                )
                .child(format!("{} {}", lang.language, format_pct(lang.loc_pct))),
        );
    }
    let mut legend = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .text_size(px(11.0))
        .child(top);
    let loc = &report.stats.loc;
    let code_total = loc.prod_loc.saturating_add(loc.test_loc);
    if code_total > 0 {
        let test_pct = ratio_pct(loc.test_loc, code_total);
        legend = legend.child(pill(
            format!(
                "prod {} / test {}",
                format_pct(100.0 - test_pct),
                format_pct(test_pct)
            ),
            hsla(palette.mute),
        ));
    }
    legend
}

fn tab_item(
    id: &'static str,
    label: &'static str,
    badge: Option<u64>,
    active: bool,
    target: Route,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> gpui::Stateful<Div> {
    let fg = if active {
        hsla(palette.bg)
    } else {
        hsla(palette.accent)
    };
    let bg = if active {
        hsla(palette.accent)
    } else {
        hsla(crate::model::theme::RgbaColor::rgba(0, 0))
    };
    let mut el = div()
        .id(SharedString::from(id))
        .px(px(8.0))
        .py(px(3.0))
        .rounded(px(4.0))
        .bg(bg)
        .text_color(fg)
        .text_size(px(12.0))
        .cursor_pointer()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(4.0))
        .on_click(cx.listener(move |this, _, _, cx| this.navigate(target.clone(), cx)))
        .child(format!("[{label}]"));
    if let Some(count) = badge {
        let badge_color = if active {
            hsla(palette.bg)
        } else {
            hsla(palette.bad)
        };
        el = el.child(
            div()
                .font_weight(FontWeight::BOLD)
                .text_color(badge_color)
                .child(count.to_string()),
        );
    }
    el
}

const fn connection_indicator(
    state: ConnectionState,
    palette: &Palette,
) -> (crate::model::theme::RgbaColor, &'static str) {
    match state {
        ConnectionState::Live => (palette.ok, "live"),
        ConnectionState::Reconnecting => (palette.warn, "reconnecting"),
        ConnectionState::Offline => (palette.bad, "offline"),
        ConnectionState::Off => (palette.mute, "paused"),
    }
}

fn f32_pct(v: f64) -> f32 {
    if !v.is_finite() || v <= 0.0 {
        return 0.0;
    }
    let clamped = v.min(100.0);
    // Avoid `as` casts by formatting with fixed precision and parsing as f32.
    format!("{clamped:.2}").parse::<f32>().unwrap_or(0.0)
}

fn ratio_pct(part: u64, total: u64) -> f64 {
    if total == 0 {
        return 0.0;
    }
    let p = f64::from(u32::try_from(part.min(u64::from(u32::MAX))).unwrap_or(u32::MAX));
    let t = f64::from(u32::try_from(total.min(u64::from(u32::MAX))).unwrap_or(u32::MAX));
    (p / t) * 100.0
}
