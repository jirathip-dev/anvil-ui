use std::sync::{Arc, Mutex, PoisonError};

use anvil_client::{
    Capabilities, ConnectionState, Route, Section, StreamRefreshTracker, VisibilityStreamAction,
    WebRoute, visibility_stream_action,
};
use leptos::prelude::*;
use leptos::task::spawn_local;
use tokio::sync::watch;

use crate::browser;
use crate::components::{Icon, icon};
use crate::state::{ActiveSheet, AppCtx};
use crate::views::branches::BranchesView;
use crate::views::code::{BlobView, TreeView};
use crate::views::commits::{CommitDetailView, CommitsView, CompareView};
use crate::views::events::EventsView;
use crate::views::issue::IssueDetailView;
use crate::views::issue_new::IssueNewView;
use crate::views::issues::IssuesView;
use crate::views::pr::PrDetailView;
use crate::views::prs::PrsView;
use crate::views::repos::ReposView;
use crate::views::search::SearchView;
use crate::views::settings::SettingsView;
use crate::views::sheets::SheetHost;
use crate::views::stats::{RepoStatsStrip, StatsView};

/// Root Leptos CSR application component mounted into `#app`.
#[component]
pub fn App() -> impl IntoView {
    let ctx = AppCtx::init();
    provide_context(ctx);
    ctx.load_saved();
    install_shell_effects(ctx);
    boot_capabilities(ctx);

    let sse_cancel: StoredValue<Option<watch::Sender<bool>>> = StoredValue::new(None);
    let idle_timer: StoredValue<Option<browser::TimeoutHandle>, LocalStorage> =
        StoredValue::new_local(None);
    restart_sse(ctx, sse_cancel);
    if browser::is_hidden() {
        apply_visibility_change(ctx, sse_cancel, idle_timer, true);
    }

    #[cfg(target_arch = "wasm32")]
    install_web_runtime(ctx, sse_cancel, idle_timer);

    view! {
        <div inert=move || ctx.sheet.get().is_some()>
            <HeaderBar />
            <main>
                <MainContent />
            </main>
        </div>
        <SheetHost />
    }
}

fn install_shell_effects(ctx: AppCtx) {
    Effect::new(move |_| {
        browser::apply_palette(&ctx.palette());
    });
    Effect::new(move |_| {
        let title = match ctx.web_route.get() {
            WebRoute::Known(route) => route.title(),
            WebRoute::RepoRoot { repo } => format!("anvil · {repo}"),
            WebRoute::NotFound { .. } => "anvil · not found".to_owned(),
        };
        browser::set_title(&title);
    });
    Effect::new(move |_| {
        let pending = ctx.target_hash.get();
        let _retry = ctx.scroll_retry().get();
        if pending.is_some() && !ctx.try_consume_anchor(browser::scroll_to_id) {
            browser::schedule_next_frame(move || {
                ctx.try_consume_anchor(browser::scroll_to_id);
            });
        }
    });
}

fn boot_capabilities(ctx: AppCtx) {
    let client = ctx.client();
    let initial_repo = ctx.web_route.get_untracked().repo().map(str::to_owned);
    spawn_local(async move {
        let mut caps = client
            .detect_capabilities_for(initial_repo.as_deref(), None)
            .await;
        ctx.set_caps(caps.clone());
        if !caps.is_listed() && !caps.supports_stats() {
            let cached = ctx.repos_cache.get_untracked();
            let stats = client
                .detect_stats_for(initial_repo.as_deref(), cached.as_deref(), &caps)
                .await;
            caps.settle("stats", stats);
            ctx.set_caps(caps);
        }
        recheck_undecided_capabilities(ctx).await;
    });
}

async fn recheck_undecided_capabilities(ctx: AppCtx) {
    let mut attempt = 0;
    while !ctx.caps.get_untracked().is_settled() {
        let client = ctx.client();
        client.recheck_pause(attempt).await;
        attempt = attempt.saturating_add(1);
        if browser::is_hidden() {
            continue;
        }
        let cached = ctx.repos_cache.get_untracked().unwrap_or_default();
        let known = ctx.caps.get_untracked();
        let next = client.recheck_capabilities(&known, &cached).await;
        ctx.set_caps(next);
    }
}

fn stop_sse(ctx: AppCtx, sse_cancel: StoredValue<Option<watch::Sender<bool>>>) {
    if let Some(tx) = sse_cancel.get_value() {
        let _prev = tx.send_replace(true);
    }
    sse_cancel.set_value(None);
    ctx.conn.set(ConnectionState::Off);
}

fn restart_sse(ctx: AppCtx, sse_cancel: StoredValue<Option<watch::Sender<bool>>>) {
    if let Some(old) = sse_cancel.get_value() {
        let _prev = old.send_replace(true);
    }
    let (tx, rx) = watch::channel(false);
    sse_cancel.set_value(Some(tx));
    let client = ctx.client();
    let tracker = Arc::new(Mutex::new(StreamRefreshTracker::default()));
    let tracker_state = Arc::clone(&tracker);
    spawn_local(async move {
        drop(
            client
                .run_stream(
                    rx,
                    move |st| {
                        tracker_state
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .on_state(st);
                        ctx.conn.set(st);
                    },
                    move |upd| {
                        let refresh = tracker
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .should_refresh(&upd);
                        if refresh {
                            ctx.refresh_soon();
                        }
                    },
                )
                .await,
        );
    });
}

fn apply_visibility_change(
    ctx: AppCtx,
    sse_cancel: StoredValue<Option<watch::Sender<bool>>>,
    idle_timer: StoredValue<Option<browser::TimeoutHandle>, LocalStorage>,
    hidden: bool,
) {
    idle_timer.set_value(None);
    let paused = sse_cancel.get_value().is_none();
    let idle_mins = ctx.prefs.get_untracked().idle_pause_mins;
    match visibility_stream_action(hidden, paused, idle_mins) {
        VisibilityStreamAction::KeepAlive => {
            if !hidden {
                ctx.now_secs.set(browser::now_secs());
            }
        }
        VisibilityStreamAction::SchedulePause { delay_ms } => {
            let handle = browser::set_timeout(delay_ms, move || {
                if browser::is_hidden() && ctx.prefs.get_untracked().idle_pause_mins > 0 {
                    stop_sse(ctx, sse_cancel);
                }
            });
            idle_timer.set_value(Some(handle));
        }
        VisibilityStreamAction::Resume => {
            ctx.now_secs.set(browser::now_secs());
            ctx.bump_tick();
            restart_sse(ctx, sse_cancel);
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn install_web_runtime(
    ctx: AppCtx,
    sse_cancel: StoredValue<Option<watch::Sender<bool>>>,
    idle_timer: StoredValue<Option<browser::TimeoutHandle>, LocalStorage>,
) {
    browser::install_listeners(
        move |p, s, h| ctx.sync_location(&p, &s, &h),
        move |dark| ctx.prefers_dark.set(dark),
        move |wide| ctx.wide.set(wide),
        move |hidden| apply_visibility_change(ctx, sse_cancel, idle_timer, hidden),
        move |href| ctx.navigate_href(&href),
        move |action| ctx.handle_key_action(action),
        move || ctx.cancel_pending_anchor(),
    );
    browser::set_interval(30_000, move || {
        ctx.now_secs.set(browser::now_secs());
    });
}

#[component]
fn HeaderBar() -> impl IntoView {
    let Some(ctx) = use_context::<AppCtx>() else {
        return view! { <header></header> }.into_any();
    };

    view! {
        <header>
            <nav class="global" aria-label="Main">
                {move || {
                    let caps=ctx.caps.get();
                    let route=ctx.web_route.get().resolve(caps.supports_browse());
                    let search=matches!(route,Some(Route::Search{..}));
                    let activity=matches!(route,Some(Route::Events));
                    view! {
                        <NavTab href=Route::Repos.to_href() label="Repos" glyph=Icon::Repo active=!activity && !search badge=None />
                        <NavTab href=Route::Events.to_href() label="Activity" glyph=Icon::Activity active=activity badge=None />
                        {caps.supports_browse().then(|| view! {
                            <NavTab href=Route::Search{repo:None,query:String::new()}.to_href() label="Search" glyph=Icon::Search active=search badge=None />
                        })}
                    }
                }}
            </nav>
            <div class="crumb">
                {move || {
                    let wr=ctx.web_route.get();
                    if let Some(repo)=wr.repo() {
                        let home = Route::repo_home(repo, ctx.caps.get().supports_browse()).to_href();
                        view! { <a href=home title=repo.to_owned()>{repo.to_owned()}</a> }.into_any()
                    } else {
                        let title = match wr {
                            WebRoute::Known(Route::Events) => "Activity",
                            WebRoute::Known(Route::Search{..}) => "Search",
                            WebRoute::NotFound{..} => "Not found",
                            _ => "Repositories",
                        };
                        view! { <span class="phone-title">{title}</span> }.into_any()
                    }
                }}
            </div>
            <span class="tools">
            {move || {
                let (cls, title) = match ctx.conn.get() {
                    ConnectionState::Live => ("live", "Live"),
                    ConnectionState::Reconnecting => ("", "Reconnecting"),
                    ConnectionState::Offline => ("down", "Offline"),
                    ConnectionState::Off => ("", "Paused"),
                };
                view! { <span class="connection" role="status" title=title><span id="dot" class=cls></span><span>{title}</span></span> }
            }}
            {move || {
                (ctx.caps.get().supports_browse() && ctx.web_route.get().repo().is_some()).then(|| view! {
                    <button class="tool" type="button" title="Quick search (/ or ⌘K)" aria-label="Quick search" on:click=move |_|ctx.trigger_search()>{icon(Icon::Search)}</button>
                })
            }}
            <button class="tool" type="button" title="Keyboard shortcuts (?)" aria-label="Keyboard shortcuts" on:click=move |_| ctx.sheet.set(Some(ActiveSheet::Help))>{icon(Icon::Help)}</button>
            <button class="tool" type="button" title="Preferences" aria-label="Preferences" on:click=move |_| ctx.sheet.set(Some(ActiveSheet::Settings))>{icon(Icon::Preferences)}</button>
            </span>
        </header>
        {move || {
            let wr = ctx.web_route.get();
            let repo = wr.repo()?.to_owned();
            let caps = ctx.caps.get();
            let active = wr.resolve(caps.supports_browse()).and_then(|r| r.section());
            browser::schedule_next_frame(browser::reveal_tab);
            Some(view! {
                <nav class="repo-tabs" aria-label="Repository">
                    {render_repo_nav_tabs(ctx, repo, &caps, active)}
                </nav>
            })
        }}
    }.into_any()
}

fn secondary_views(repo: &str, caps: &Capabilities) -> [(bool, Route, &'static str, Icon); 4] {
    [
        (
            caps.supports_browse(),
            Route::Commits {
                repo: repo.to_owned(),
                git_ref: None,
                skip: 0,
            },
            "Commits",
            Icon::Commit,
        ),
        (
            true,
            Route::Branches {
                repo: repo.to_owned(),
            },
            "Branches",
            Icon::Branch,
        ),
        (
            caps.supports_stats(),
            Route::Stats {
                repo: repo.to_owned(),
                git_ref: None,
            },
            "Stats",
            Icon::Stats,
        ),
        (
            true,
            Route::Settings {
                repo: repo.to_owned(),
            },
            "Settings",
            Icon::Settings,
        ),
    ]
}

fn render_repo_nav_tabs(
    ctx: AppCtx,
    repo: String,
    caps: &Capabilities,
    active: Option<Section>,
) -> AnyView {
    let more = secondary_views(&repo, caps);
    let secondary = more.iter().filter(|(show, ..)| *show);
    let selected = secondary
        .clone()
        .any(|(_, route, ..)| route.section() == active);
    let cached = ctx.cached_repo(&repo).filter(|_| !ctx.repos_saved().get());
    let pr_badge = cached
        .as_ref()
        .filter(|r| r.open_prs > 0)
        .map(|r| r.open_prs);
    let issue_badge = cached
        .as_ref()
        .filter(|r| r.open_issues > 0)
        .map(|r| r.open_issues);

    view! {
        {caps.supports_browse().then(|| view! {
            <NavTab href=Route::Tree { repo: repo.clone(), rest: None }.to_href() label="Code" glyph=Icon::Code active=active == Some(Section::Code) badge=None />
        })}
        <NavTab href=Route::Prs { repo: repo.clone(), all: false }.to_href() label="PRs" glyph=Icon::Pull active=active == Some(Section::Prs) badge=pr_badge />
        <NavTab href=Route::Issues { repo: repo.clone(), all: false }.to_href() label="Issues" glyph=Icon::Issue active=active == Some(Section::Issues) badge=issue_badge />
        <span class="more-links">
            {secondary.clone().map(|(_,route,label,glyph)|view!{
                <NavTab href=route.to_href() label=*label glyph=*glyph active=active==route.section() badge=None/>
            }).collect_view()}
        </span>
        <select class="more-views" class:on=selected aria-label="More repository views" on:change=move |ev|ctx.navigate_href(&event_target_value(&ev))>
            <option value="" disabled selected=!selected>"More"</option>
            {secondary.map(|(_,route,label,_)|view!{
                <option value=route.to_href() selected=active==route.section()>{*label}</option>
            }).collect_view()}
        </select>
    }
    .into_any()
}

#[component]
fn NavTab(
    href: String,
    glyph: Icon,
    label: &'static str,
    active: bool,
    badge: Option<u64>,
) -> impl IntoView {
    view! {
        <a href=href title=label class:on=active aria-current=active.then_some("page")>
            {icon(glyph)}
            <span class="t">{label}</span>
            {badge.map(|n| view! { <span class="n">{format!(" {n}")}</span> })}
        </a>
    }
}

#[component]
fn MainContent() -> impl IntoView {
    let Some(ctx) = use_context::<AppCtx>() else {
        return view! { <div class="empty">"context unavailable"</div> }.into_any();
    };

    let page =
        Memo::new(move |_| page_for(ctx.web_route.get(), ctx.caps_ready.get(), &ctx.caps.get()));
    let strip_repo = Memo::new(move |_| match page.get() {
        Page::Shown { route, .. } => stats_strip_repo(&route, ctx.caps.get().supports_stats()),
        _ => None,
    });

    view! {
        {move || strip_repo.get().map(|r| view! { <RepoStatsStrip repo=r /> })}
        {move || match page.get() {
            Page::Waiting => view! { <div class="empty">"loading..."</div> }.into_any(),
            Page::Missing => view! {
                <div class="empty">
                    "not found — "
                    <a href="/">"back to repos"</a>
                </div>
            }
            .into_any(),
            Page::Shown { route, .. } => render_route_body(route),
        }}
    }
    .into_any()
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Page {
    Waiting,
    Missing,
    Shown { route: Route, supported: bool },
}

fn page_for(wr: WebRoute, caps_ready: bool, caps: &Capabilities) -> Page {
    if wr.needs_caps() && !caps_ready {
        return Page::Waiting;
    }
    wr.resolve(caps.supports_browse())
        .map_or(Page::Missing, |route| {
            let supported = match &route {
                Route::Stats { .. } => caps.supports_stats(),
                Route::Search { .. } => caps.supports_browse(),
                other => !other.needs_caps() || caps.supports_browse(),
            };
            Page::Shown { route, supported }
        })
}

fn stats_strip_repo(route: &Route, supports_stats: bool) -> Option<String> {
    if !supports_stats {
        return None;
    }
    match route {
        Route::Tree { repo, .. } => Some(repo.clone()),
        _ => None,
    }
}

fn render_route_body(route: Route) -> AnyView {
    match route {
        Route::Repos => view! { <ReposView /> }.into_any(),
        Route::Events => view! { <EventsView /> }.into_any(),
        Route::Tree { repo, rest } => view! { <TreeView repo=repo rest=rest /> }.into_any(),
        Route::Blob { repo, rest, line } => {
            view! { <BlobView repo=repo rest=rest line=line /> }.into_any()
        }
        Route::Commits {
            repo,
            git_ref,
            skip,
        } => view! { <CommitsView repo=repo git_ref=git_ref skip=skip /> }.into_any(),
        Route::Commit { repo, sha } => view! { <CommitDetailView repo=repo sha=sha /> }.into_any(),
        Route::Compare {
            repo,
            base,
            head,
            three_dot,
        } => view! { <CompareView repo=repo base=base head=head three_dot=three_dot /> }.into_any(),
        Route::Branches { repo } => view! { <BranchesView repo=repo /> }.into_any(),
        Route::Prs { repo, all } => view! { <PrsView repo=repo all=all /> }.into_any(),
        Route::PrDetail {
            repo,
            number,
            tab,
            target_comment,
        } => view! {
            <PrDetailView repo=repo number=number tab=tab target_comment=target_comment />
        }
        .into_any(),
        Route::Issues { repo, all } => view! { <IssuesView repo=repo all=all /> }.into_any(),
        Route::IssueNew { repo } => view! { <IssueNewView repo=repo /> }.into_any(),
        Route::IssueDetail { repo, number } => {
            view! { <IssueDetailView repo=repo number=number /> }.into_any()
        }
        Route::Search { repo, query } => view! { <SearchView repo=repo query=query /> }.into_any(),
        Route::Stats { repo, git_ref } => {
            view! { <StatsView repo=repo git_ref=git_ref /> }.into_any()
        }
        Route::Settings { repo } => view! { <SettingsView repo=repo /> }.into_any(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_waits_only_while_support_is_unknown() {
        let tree = Route::Tree {
            repo: "demo".into(),
            rest: None,
        };
        let (none, browse) = (
            Capabilities::default(),
            Capabilities::new(["browse".to_owned()], true),
        );
        let page = |ready, caps| page_for(WebRoute::Known(tree.clone()), ready, caps);
        assert_eq!(page(false, &none), Page::Waiting);
        assert!(matches!(
            page(true, &browse),
            Page::Shown {
                supported: true,
                ..
            }
        ));
        let mut stats = browse.clone();
        stats.settle("stats", Some(true));
        assert_eq!(page(true, &browse), page(true, &stats));
        assert_ne!(page(true, &browse), page(true, &none));
    }

    #[test]
    fn learning_support_mounts_only_pages_that_need_it_again() {
        let (none, browse) = (
            Capabilities::default(),
            Capabilities::new(["browse".to_owned()], true),
        );
        let stays = |route: Route| {
            let page = |ready, caps| page_for(WebRoute::Known(route.clone()), ready, caps);
            assert!(matches!(page(false, &none), Page::Shown { .. }));
            page(false, &none) == page(true, &browse)
        };
        assert!(stays(Route::Repos));
        assert!(stays(Route::Events));
        assert!(stays(Route::IssueNew {
            repo: "demo".into()
        }));
        assert!(!stays(Route::Search {
            repo: None,
            query: String::new()
        }));
    }
}
