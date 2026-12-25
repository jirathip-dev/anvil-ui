use anvil_client::{AppState, ConnectionState, StatsReport};
use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, SharedString, div, px};

use crate::model::controller::{ActiveSheet, MoreTabs};
use crate::model::fmt::format_pct;
use crate::model::route::{Route, Section};
use crate::model::theme::Palette;

use super::AnvilApp;
use super::style::{Icon, bracket_btn, glyph, hsla, pill, proportional_bar, tool};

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
        .py(px(8.0))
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
    let search = matches!(app.ui.route(), Route::Search { .. });
    let activity = matches!(app.ui.route(), Route::Events);
    let mut crumb = history_buttons(app, palette, cx)
        .child(tab_item(
            "tab-repos",
            "Repos",
            None,
            !activity && !search,
            Route::Repos,
            palette,
            cx,
        ))
        .child(tab_item(
            "tab-events",
            "Activity",
            None,
            activity,
            Route::Events,
            palette,
            cx,
        ));
    if has_browse {
        crumb = crumb.child(tab_item(
            "tab-search",
            "Search",
            None,
            search,
            Route::Search {
                repo: None,
                query: String::new(),
            },
            palette,
            cx,
        ));
    }

    if let Some(repo_name) = repo {
        let target = Route::repo_home(repo_name.clone(), has_browse);
        crumb = crumb
            .child(div().mx(px(8.)).w(px(1.)).h(px(18.)).bg(hsla(palette.edge)))
            .child(
                div()
                    .id("crumb-repo")
                    .font_weight(FontWeight::BOLD)
                    .text_color(hsla(palette.fg))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| this.navigate(target.clone(), cx)))
                    .truncate()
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
                    .text_size(px(12.0))
                    .text_color(hsla(dot_color))
                    .child(dot_label),
            ),
    );
    if let Some(update_pill) = render_header_update_pill(app, palette, cx) {
        controls = controls.child(update_pill);
    }
    if has_browse && app.ui.route().repo().is_some() {
        controls = controls.child(
            tool("hdr-search", Icon::Search, "Quick search (/)", palette)
                .on_click(cx.listener(|this, _, _, cx| this.trigger_search(cx))),
        );
    }
    controls
        .flex_shrink_0()
        .child(
            tool("hdr-help", Icon::Help, "Keyboard shortcuts (?)", palette)
                .on_click(cx.listener(|this, _, _, cx| this.toggle_sheet(ActiveSheet::Help, cx))),
        )
        .child(
            tool("hdr-settings", Icon::Preferences, "Preferences", palette).on_click(
                cx.listener(|this, _, _, cx| this.toggle_sheet(ActiveSheet::Settings, cx)),
            ),
        )
}

pub(crate) const COMPACT_TABS_WIDTH: f32 = 760.0;

type TabSpec = (&'static str, &'static str, Option<u64>, Section, Route);

#[must_use]
pub(crate) fn render_tabs(
    app: &AnvilApp,
    state: &AppState,
    palette: &Palette,
    compact: bool,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let Some(repo) = app.ui.route().repo().map(str::to_owned) else {
        return div();
    };
    let active = app.ui.route().section();
    let (primary, more) = partition_tabs(repo_tab_specs(&repo, state), compact);
    let mut bar = tab_row(palette)
        .px(px(16.0))
        .py(px(6.0))
        .border_b_1()
        .border_color(hsla(palette.line))
        .when(compact, Div::justify_between);
    bar = add_tabs(bar, primary, active, palette, cx);
    if more.is_empty() {
        return bar;
    }
    let current = more
        .iter()
        .find(|spec| active == Some(spec.3))
        .map(|spec| spec.1);
    let open = app.ui.more_tabs == MoreTabs::Open;
    bar = bar.child(more_toggle(current, open, palette, cx));
    if !open {
        return bar;
    }
    let drawer = tab_row(palette)
        .id("tab-more-list")
        .px(px(16.0))
        .py(px(6.0))
        .border_b_1()
        .border_color(hsla(palette.line));
    div()
        .w_full()
        .flex()
        .flex_col()
        .child(bar)
        .child(add_tabs(drawer, more, active, palette, cx))
}

fn tab_row(palette: &Palette) -> Div {
    div()
        .w_full()
        .bg(hsla(palette.bg))
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(6.0))
}

fn add_tabs<E: ParentElement>(
    mut row: E,
    specs: Vec<TabSpec>,
    active: Option<Section>,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> E {
    for (id, label, badge, section, target) in specs {
        row = row.child(tab_item(
            id,
            label,
            badge,
            active == Some(section),
            target,
            palette,
            cx,
        ));
    }
    row
}

pub(crate) fn partition_tabs(specs: Vec<TabSpec>, compact: bool) -> (Vec<TabSpec>, Vec<TabSpec>) {
    if !compact {
        return (specs, Vec::new());
    }
    specs
        .into_iter()
        .partition(|spec| matches!(spec.3, Section::Code | Section::Prs | Section::Issues))
}

fn more_toggle(
    current: Option<&'static str>,
    open: bool,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> gpui::Stateful<Div> {
    let caret = if open { "\u{25B4}" } else { "\u{25BE}" };
    tab_base("tab-more", current.is_some(), palette)
        .on_click(cx.listener(|this, _, _, cx| {
            this.ui.more_tabs.toggle();
            cx.notify();
        }))
        .child(current.unwrap_or("More"))
        .child(caret)
}

fn repo_tab_specs(
    repo: &str,
    state: &AppState,
) -> Vec<(&'static str, &'static str, Option<u64>, Section, Route)> {
    let info = state
        .repos
        .data
        .as_deref()
        .filter(|_| !state.repos_saved)
        .and_then(|list| list.iter().find(|r| r.name == repo));
    let open_prs = info.map(|r| r.open_prs).filter(|&n| n > 0);
    let open_issues = info.map(|r| r.open_issues).filter(|&n| n > 0);
    let browse = state.capabilities.supports_browse();
    let has_stats = state.capabilities.supports_stats();
    let items: [(&str, &str, Option<u64>, Section, bool); 7] = [
        ("tab-code", "Code", None, Section::Code, browse),
        ("tab-prs", "PRs", open_prs, Section::Prs, true),
        ("tab-issues", "Issues", open_issues, Section::Issues, true),
        ("tab-commits", "Commits", None, Section::Commits, browse),
        ("tab-branches", "Branches", None, Section::Branches, true),
        ("tab-stats", "Stats", None, Section::Stats, has_stats),
        ("tab-settings", "Settings", None, Section::Settings, true),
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

#[must_use]
pub(crate) fn render_stats_strip(
    app: &AnvilApp,
    state: &AppState,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> AnyElement {
    if !state.capabilities.supports_stats() || !matches!(app.ui.route(), Route::Tree { .. }) {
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
    crate::model::controller::stats_slot(state, repo, None)?
        .data
        .as_ref()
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
    let icon = match target.section() {
        Some(Section::Repos) => Icon::Repo,
        Some(Section::Events) => Icon::Activity,
        Some(Section::Code) => Icon::Code,
        Some(Section::Prs) => Icon::Pull,
        Some(Section::Issues) => Icon::Issue,
        Some(Section::Commits) => Icon::Commit,
        Some(Section::Branches) => Icon::Branch,
        Some(Section::Stats) => Icon::Stats,
        Some(Section::Settings) => Icon::Settings,
        None => Icon::Search,
    };
    let fg = hsla(if active { palette.link } else { palette.mute });
    tab_base(id, active, palette)
        .on_click(cx.listener(move |this, _, _, cx| this.navigate(target.clone(), cx)))
        .child(glyph(icon, fg, 16.))
        .child(label)
        .when_some(badge, |el, n| {
            el.child(div().text_size(px(12.)).child(n.to_string()))
        })
}

fn tab_base(id: &'static str, active: bool, palette: &Palette) -> gpui::Stateful<Div> {
    let fg = hsla(if active { palette.link } else { palette.mute });
    let hover = hsla(palette.card);
    div()
        .id(SharedString::from(id))
        .px(px(10.))
        .h(px(32.))
        .rounded(px(8.))
        .when(active, |el| el.bg(hsla(palette.link.with_alpha(0x20))))
        .hover(move |el| el.bg(hover))
        .cursor_pointer()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .text_color(fg)
        .text_size(px(14.))
        .font_weight(FontWeight::MEDIUM)
}

const fn connection_indicator(
    state: ConnectionState,
    palette: &Palette,
) -> (crate::model::theme::RgbaColor, &'static str) {
    match state {
        ConnectionState::Live => (palette.ok, "Live"),
        ConnectionState::Reconnecting => (palette.warn, "Reconnecting"),
        ConnectionState::Offline => (palette.bad, "Offline"),
        ConnectionState::Off => (palette.mute, "Paused"),
    }
}

fn f32_pct(v: f64) -> f32 {
    if !v.is_finite() || v <= 0.0 {
        return 0.0;
    }
    let clamped = v.min(100.0);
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

fn history_buttons(app: &AnvilApp, palette: &Palette, cx: &mut Context<AnvilApp>) -> Div {
    div()
        .min_w_0()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(4.))
        .text_size(px(14.))
        .child(
            tool("nav-back", Icon::Back, "Back", palette)
                .when(!app.ui.history.can_go_back(), |el| {
                    el.opacity(0.4).cursor_default()
                })
                .on_click(cx.listener(|this, _, _, cx| this.go_back(cx))),
        )
        .child(
            tool("nav-fwd", Icon::Forward, "Forward", palette)
                .when(!app.ui.history.can_go_forward(), |el| {
                    el.opacity(0.4).cursor_default()
                })
                .on_click(cx.listener(|this, _, _, cx| this.go_forward(cx))),
        )
}

#[cfg(test)]
mod tests {
    use anvil_client::{AppState, Capabilities};

    use super::{COMPACT_TABS_WIDTH, Section, partition_tabs, repo_tab_specs};

    fn sections(specs: &[super::TabSpec]) -> Vec<Section> {
        specs.iter().map(|spec| spec.3).collect()
    }

    #[test]
    fn compact_repo_tabs_move_secondary_views_into_more() {
        let state = AppState {
            capabilities: Capabilities::new(["repos", "issues", "prs", "browse", "stats"], true),
            ..AppState::default()
        };
        let specs = repo_tab_specs("anvil", &state);
        let (wide, none) = partition_tabs(specs.clone(), false);
        assert_eq!(wide.len(), 7);
        assert_eq!(none.len(), 0);
        let (primary, more) = partition_tabs(specs, true);
        assert_eq!(
            sections(&primary),
            [Section::Code, Section::Prs, Section::Issues]
        );
        assert_eq!(
            sections(&more),
            [
                Section::Commits,
                Section::Branches,
                Section::Stats,
                Section::Settings
            ]
        );
        assert!((COMPACT_TABS_WIDTH - 760.0).abs() < f32::EPSILON);
    }
}
