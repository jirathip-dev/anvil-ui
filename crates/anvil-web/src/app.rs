//! Top-level `<App/>` shell: sticky header, section nav, SSE live indicator, capability boot,
//! and route dispatch.

use std::sync::{Arc, Mutex, PoisonError};

use anvil_client::{
    ConnectionState, Route, Section, StreamRefreshTracker, VisibilityStreamAction, WebRoute,
    visibility_stream_action,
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
        <HeaderBar />
        <main>
            <MainContent />
        </main>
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
        ctx.caps.set(caps.clone());
        ctx.caps_ready.set(true);
        if !caps.is_listed() && !caps.supports_stats() {
            let cached = ctx.repos_cache.get_untracked();
            let has_stats = client
                .detect_stats_for(initial_repo.as_deref(), cached.as_deref(), &caps)
                .await;
            if has_stats {
                caps = caps.with("stats");
                ctx.caps.set(caps);
            }
        }
    });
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
                            ctx.bump_tick();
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
    // Always cancel any pending pause timer first.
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
            {move || {
                let (cls, title) = match ctx.conn.get() {
                    ConnectionState::Live => ("live", "Live"),
                    ConnectionState::Reconnecting => ("retry", "Reconnecting"),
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

fn render_repo_nav_tabs(
    ctx: AppCtx,
    repo: String,
    caps: &anvil_client::Capabilities,
    active: Option<Section>,
) -> AnyView {
    let cached = ctx.cached_repo(&repo);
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
        {caps.supports_browse().then(|| view! {
            <NavTab href=Route::Commits { repo: repo.clone(), git_ref: None, skip: 0 }.to_href() label="Commits" glyph=Icon::Commit active=active == Some(Section::Commits) badge=None />
        })}
        <NavTab href=Route::Branches { repo: repo.clone() }.to_href() label="Branches" glyph=Icon::Branch active=active == Some(Section::Branches) badge=None />
        {caps.supports_stats().then(|| view! {
            <NavTab href=Route::Stats { repo: repo.clone(), git_ref: None }.to_href() label="Stats" glyph=Icon::Stats active=active == Some(Section::Stats) badge=None />
        })}
        <NavTab href=Route::Settings { repo }.to_href() label="Settings" glyph=Icon::Settings active=active == Some(Section::Settings) badge=None />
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
        <a href=href class:on=active aria-current=active.then_some("page")>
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

    view! {
        {move || {
            let wr = ctx.web_route.get();
            if wr.needs_caps() && !ctx.caps_ready.get() {
                return view! { <div class="empty">"loading..."</div> }.into_any();
            }
            let caps = ctx.caps.get();
            let Some(route) = wr.resolve(caps.supports_browse()) else {
                return view! {
                    <div class="empty">
                        "not found — "
                        <a href="/">"back to repos"</a>
                    </div>
                }
                .into_any();
            };

            let strip_repo = stats_strip_repo(&route, caps.supports_stats());
            let body = render_route_body(route);
            view! {
                {strip_repo.map(|r| view! { <RepoStatsStrip repo=r /> })}
                {body}
            }
            .into_any()
        }}
    }
    .into_any()
}

fn stats_strip_repo(route: &Route, supports_stats: bool) -> Option<String> {
    if !supports_stats {
        return None;
    }
    match route {
        Route::Tree { repo, .. }
        | Route::Prs { repo, .. }
        | Route::Issues { repo, .. }
        | Route::Commits { repo, .. }
        | Route::Branches { repo } => Some(repo.clone()),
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
