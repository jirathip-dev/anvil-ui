//! Repositories landing view (`/`).

use crate::components::{Icon, icon};
use std::collections::BTreeMap;

use anvil_client::{RepoInfo, Route, ago, filter_matches, last_activity};
use leptos::prelude::*;

use crate::state::AppCtx;

/// Renders the `/` repositories list sorted by most recent activity, with live filtering.
#[component]
pub fn ReposView() -> impl IntoView {
    let Some(ctx) = use_context::<AppCtx>() else {
        return view! { <div class="empty">"context unavailable"</div> }.into_any();
    };

    let data = LocalResource::new(move || {
        let _tick = ctx.tick.get();
        let client = ctx.client();
        async move {
            let (repos_res, events_res) =
                tokio::join!(client.list_repos(), client.list_events(None, 200));
            let repos = repos_res?;
            ctx.repos_cache.set(Some(repos.clone()));
            let events = events_res.unwrap_or_default();
            Ok::<_, anvil_client::ClientError>((repos, last_activity(&events)))
        }
    });

    view! {
        <input
            class="filter"
            type="search"
            placeholder="filter repos (f)..."
            prop:value=move || ctx.filter_text.get()
            on:input=move |ev| ctx.filter_text.set(event_target_value(&ev))
        />
        {move || match data.get() {
            None => view! { <div class="empty">"loading repos..."</div> }.into_any(),
            Some(Err(err)) => view! { <div class="err">{err.to_string()}</div> }.into_any(),
            Some(Ok((repos, activity))) => render_repos_list(
                repos,
                &activity,
                &ctx.filter_text.get(),
                ctx.now_secs.get(),
                ctx.caps.get().supports_browse(),
            ),
        }}
    }
    .into_any()
}

fn render_repos_list(
    mut repos: Vec<RepoInfo>,
    activity: &BTreeMap<String, i64>,
    query: &str,
    now: i64,
    has_browse: bool,
) -> AnyView {
    repos.sort_by(|a, b| {
        let ta = activity.get(&a.name).copied().unwrap_or(0);
        let tb = activity.get(&b.name).copied().unwrap_or(0);
        tb.cmp(&ta).then_with(|| a.name.cmp(&b.name))
    });
    let filtered: Vec<_> = repos
        .into_iter()
        .filter(|r| filter_matches(&format!("{} {}", r.name, r.default_branch), query))
        .collect();
    if filtered.is_empty() {
        return view! { <div class="empty">"no matching repositories"</div> }.into_any();
    }
    filtered
        .into_iter()
        .map(|r| {
            let href = Route::repo_home(&r.name, has_browse).to_href();
            let last = activity.get(&r.name).map(|&ts| ago(ts, now));
            view! {
                <a class="row" href=href>
                    <span class="main">
                        <span class="rt"><b>{r.name}</b></span>
                        <span class="facts">
                            {(!r.default_branch.is_empty()).then(||view!{<span class="branch">{icon(Icon::Branch)}{r.default_branch}</span>})}
                            <span title="Open pull requests">{icon(Icon::Pull)}{format!("{} {}",r.open_prs,if r.open_prs==1 {"PR"}else{"PRs"})}</span>
                            <span title="Open issues">{icon(Icon::Issue)}{format!("{} {}",r.open_issues,if r.open_issues==1 {"issue"}else{"issues"})}</span>
                        </span>
                    </span>
                    {last.map(|t| view! { <span class="rv">{t}</span> })}
                </a>
            }
        })
        .collect_view()
        .into_any()
}
