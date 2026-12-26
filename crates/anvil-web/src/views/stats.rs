use crate::components::{Icon, icon};
use anvil_client::{
    Branch, ChecksSummary, ClientError, FileLoc, GatekeeperBaselines, Hotspot, LocSummary, Route,
    StatsReport, ago, bar_segments, format_count, format_size, format_stats_pct,
    normalize_languages, normalize_loc_split, plural, short_sha,
};
use leptos::prelude::*;

use crate::components::{RefPicker, StatsBar};
use crate::marks::StateTag;
use crate::state::AppCtx;

async fn load_stats(
    ctx: AppCtx,
    repo: String,
    git_ref: Option<String>,
    followed: StoredValue<Option<String>>,
) -> Result<StatsReport, ClientError> {
    let report = ctx.client().get_stats(&repo, git_ref.as_deref()).await?;
    if git_ref.is_none() {
        followed.try_set_value(Some(report.git_ref.clone()));
    }
    Ok(report)
}

/// Compact language bar strip shown atop repo views when `/stats` is supported.
#[component]
pub fn RepoStatsStrip(repo: String) -> impl IntoView {
    let Some(ctx) = use_context::<AppCtx>() else {
        return view! { <div></div> }.into_any();
    };
    let repo_stored = StoredValue::new(repo);
    let reload = RwSignal::new(0);
    let followed = ctx.follow_default(reload, repo_stored.get_value());
    let data = ctx.code_resource(
        reload,
        move || load_stats(ctx, repo_stored.get_value(), None, followed),
        move |report| {
            let (client, r) = (ctx.client(), repo_stored.get_value());
            async move {
                client
                    .has_moved(&r, &report.git_ref, &report.stats.commit)
                    .await
            }
        },
    );
    view! {
        {move || data.get().and_then(Result::ok).and_then(|report| render_stats_strip(&repo_stored.get_value(), &report))}
    }
    .into_any()
}

fn render_stats_strip(repo: &str, report: &StatsReport) -> Option<AnyView> {
    let langs = normalize_languages(&report.stats.languages);
    if langs.is_empty() {
        return None;
    }
    let segs = bar_segments(langs.iter().map(|l| (l.name.as_str(), l.pct, l.cls)));
    let href = Route::Stats {
        repo: repo.to_owned(),
        git_ref: None,
    }
    .to_href();
    let summary = format!(
        "{} lines · {} files",
        format_count(report.stats.loc.total_loc),
        format_count(report.stats.files)
    );
    Some(
        view! {
            <a class="strip" href=href title="open code stats">
                <StatsBar segments=segs aria_label="languages" />
                <div class="sl">
                    {langs
                        .into_iter()
                        .take(5)
                        .map(|l| {
                            let dot = format!("sd k-{}", l.cls);
                            let lbl = format!("{} {}", l.name, format_stats_pct(l.pct));
                            view! { <span><i class=dot></i>{lbl}</span> }
                        })
                        .collect_view()}
                    <span class="grow"></span>
                    <span>{summary}</span>
                </div>
            </a>
        }
        .into_any(),
    )
}

/// Renders `/:repo/stats[/:ref]` with languages, prod/test/docs/config split, gatekeeper quality ratchets/baselines, checks summary, largest files, and 14-day hotspots.
#[component]
pub fn StatsView(repo: String, git_ref: Option<String>) -> impl IntoView {
    let Some(ctx) = use_context::<AppCtx>() else {
        return view! { <div class="empty">"context unavailable"</div> }.into_any();
    };
    if !ctx.caps.get_untracked().supports_stats() {
        return view! { <div class="empty">"code stats are not enabled on this server"</div> }
            .into_any();
    }
    let repo_stored = StoredValue::new(repo);
    let ref_stored = StoredValue::new(git_ref);
    let reload = RwSignal::new(0);
    let followed = ctx.follow_default(reload, repo_stored.get_value());
    let data = ctx.code_resource(
        reload,
        move || {
            load_stats(
                ctx,
                repo_stored.get_value(),
                ref_stored.get_value(),
                followed,
            )
        },
        move |report| {
            let (client, r) = (ctx.client(), repo_stored.get_value());
            async move {
                client
                    .stats_changed(
                        &r,
                        &report.git_ref,
                        &report.stats.commit,
                        &report.checks.runs,
                    )
                    .await
            }
        },
    );
    let branches = ctx.ref_choices(repo_stored.get_value());
    view! {
        {move || match data.get() {
            None => view! { <div class="empty">"loading stats..."</div> }.into_any(),
            Some(Err(err)) => view! { <div class="err">{err.to_string()}</div> }.into_any(),
            Some(Ok(report)) => {
                render_stats_report(ctx, &repo_stored.get_value(), report, branches)
            }
        }}
    }
    .into_any()
}

fn render_stats_report(
    ctx: AppCtx,
    repo: &str,
    report: StatsReport,
    branches: Signal<Vec<Branch>>,
) -> AnyView {
    let current_ref = report.git_ref.clone();
    let now = ctx.now_secs.get();
    let r_pick = repo.to_owned();
    let on_pick = Callback::new(move |next_ref: String| {
        ctx.navigate_route(&Route::Stats {
            repo: r_pick.clone(),
            git_ref: Some(next_ref),
        });
    });
    let commit_href = Route::Commit {
        repo: repo.to_owned(),
        sha: report.stats.commit.clone(),
    }
    .to_href();
    let summary = format!(
        "{} · {} · computed {}",
        plural(report.stats.files, "file"),
        plural(report.stats.loc.total_loc, "line"),
        ago(report.computed_at, now)
    );
    let langs_sec = render_languages_section(&report.stats.languages);
    let loc_sec = render_loc_split_section(&report.stats.loc);
    let quality_sec = render_quality_section(&report.checks, &report.stats.gatekeeper);
    let largest_sec = render_largest_files_section(repo, &current_ref, report.stats.largest_files);
    let hotspots_sec = render_hotspots_section(repo, &current_ref, report.stats.hotspots_14d, now);

    view! {
        <div class="bar">
            <RefPicker branches=branches current=current_ref on_pick=on_pick />
            <a class="sha" href=commit_href>{short_sha(&report.stats.commit)}</a>
            <span class="m small">{summary}</span>
        </div>
        {langs_sec}
        {loc_sec}
        {quality_sec}
        {largest_sec}
        {hotspots_sec}
    }
    .into_any()
}

fn render_languages_section(raw_langs: &[anvil_client::LanguageStat]) -> AnyView {
    let langs = normalize_languages(raw_langs);
    if langs.is_empty() {
        return view! { <h2 class="day">"languages"</h2><div class="empty">"no language data"</div> }.into_any();
    }
    let segs = bar_segments(langs.iter().map(|l| (l.name.as_str(), l.pct, l.cls)));
    view! {
        <h2 class="day">"languages"</h2>
        <StatsBar segments=segs aria_label="language breakdown" />
        <table class="st">
            <thead>
                <tr><th>"language"</th><th>"files"</th><th>"loc"</th><th>"bytes"</th><th>"share"</th></tr>
            </thead>
            <tbody>
                {langs
                    .into_iter()
                    .map(|l| {
                        let dot = format!("sd k-{}", l.cls);
                        view! {
                            <tr>
                                <td><i class=dot></i>{l.name}</td>
                                <td>{format_count(l.files)}</td>
                                <td>{format_count(l.loc)}</td>
                                <td>{format_size(l.bytes)}</td>
                                <td>{format_stats_pct(l.pct)}</td>
                            </tr>
                        }
                    })
                    .collect_view()}
            </tbody>
        </table>
    }
    .into_any()
}

fn render_loc_split_section(loc: &LocSummary) -> AnyView {
    let (split_parts, test_pct) = normalize_loc_split(loc);
    let segs = bar_segments(split_parts.iter().map(|p| (p.name, p.pct, p.cls)));
    view! {
        <h2 class="day">"lines"</h2>
        <StatsBar segments=segs aria_label="production vs test vs docs vs config" />
        <div class="sl">
            {split_parts
                .into_iter()
                .map(|p| {
                    let dot = format!("sd k-{}", p.cls);
                    let lbl = format!("{} {} ({})", p.name, format_count(p.loc), format_stats_pct(p.pct));
                    view! { <span><i class=dot></i>{lbl}</span> }
                })
                .collect_view()}
            {test_pct.map(|tp| view! { <span class="tag">{format!("test {}", format_stats_pct(tp))}</span> })}
        </div>
    }
    .into_any()
}

fn render_quality_section(checks: &ChecksSummary, gk: &GatekeeperBaselines) -> Option<AnyView> {
    if gk.ratchets.is_empty() && gk.baselines.is_empty() && checks.total == 0 {
        return None;
    }
    let checks_card = (checks.total > 0).then(|| {
        let state = checks.state.clone();
        let label = format!("{}/{} pass", checks.passed, checks.total);
        view! {
            <div class="card">
                <span class="m small">"checks"</span>
                <b>{label}</b>
                <StateTag state=state />
            </div>
        }
    });
    let ratchet_cards = gk
        .ratchets
        .iter()
        .map(|rat| {
            let val = rat.ceiling.map_or_else(|| "—".to_owned(), format_stats_pct);
            view! {
                <div class="card">
                    <span class="m small">{rat.name.clone()}</span>
                    <b>{val}</b>
                    <span class="m small">{rat.path.clone()}</span>
                </div>
            }
        })
        .collect_view();
    let baseline_cards = gk
        .baselines
        .iter()
        .map(|base| {
            view! {
                <div class="card">
                    <span class="m small">{base.name.clone()}</span>
                    <b>{format_count(base.count)}</b>
                    <span class="m small">{base.path.clone()}</span>
                </div>
            }
        })
        .collect_view();
    Some(
        view! {
            <h2 class="day">{icon(Icon::Stats)}"Quality & checks"</h2>
            <div class="qc">{checks_card}{ratchet_cards}{baseline_cards}</div>
        }
        .into_any(),
    )
}

fn render_largest_files_section(repo: &str, git_ref: &str, files: Vec<FileLoc>) -> Option<AnyView> {
    if files.is_empty() {
        return None;
    }
    Some(
        view! {
            <h2 class="day">"largest files"</h2>
            <table class="st">
                <thead>
                    <tr><th>"file"</th><th>"lang"</th><th>"loc"</th><th>"prod"</th><th>"test"</th></tr>
                </thead>
                <tbody>
                    {files
                        .into_iter()
                        .take(15)
                        .map(|f| {
                            let href = Route::blob(repo, git_ref, &f.path, None).to_href();
                            view! {
                                <tr>
                                    <td><a href=href>{f.path}</a></td>
                                    <td class="m">{f.language}</td>
                                    <td>{format_count(f.loc)}</td>
                                    <td>{format_count(f.prod_loc)}</td>
                                    <td>{format_count(f.test_loc)}</td>
                                </tr>
                            }
                        })
                        .collect_view()}
                </tbody>
            </table>
        }
        .into_any(),
    )
}

fn render_hotspots_section(
    repo: &str,
    git_ref: &str,
    hotspots: Vec<Hotspot>,
    now: i64,
) -> Option<AnyView> {
    if hotspots.is_empty() {
        return None;
    }
    Some(
        view! {
            <h2 class="day">"14-day hotspots"</h2>
            <table class="st">
                <thead>
                    <tr><th>"file"</th><th>"commits"</th><th>"last change"</th></tr>
                </thead>
                <tbody>
                    {hotspots
                        .into_iter()
                        .take(15)
                        .map(|h| {
                            let href = Route::blob(repo, git_ref, &h.path, None).to_href();
                            view! {
                                <tr>
                                    <td><a href=href>{h.path}</a></td>
                                    <td>{format_count(h.commits)}</td>
                                    <td class="m">{ago(h.last_commit_time, now)}</td>
                                </tr>
                            }
                        })
                        .collect_view()}
                </tbody>
            </table>
        }
        .into_any(),
    )
}
