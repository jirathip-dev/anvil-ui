//! Pull Requests list view (`/:repo/pulls`).

use crate::components::{Icon, icon};
use std::collections::BTreeMap;

use anvil_client::{AnvilClient, CheckRun, PrTab, PullRequest, Route, ago, filter_matches};
use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::components::{CheckDots, StateTag};
use crate::state::AppCtx;

const MAX_CHECK_DOT_PRS: usize = 30;

/// Renders `/:repo/pulls` with open/all toggle, filter, and lazy check dots for open PRs.
#[component]
pub fn PrsView(repo: String, all: bool) -> impl IntoView {
    let Some(ctx) = use_context::<AppCtx>() else {
        return view! { <div class="empty">"context unavailable"</div> }.into_any();
    };

    let repo_stored = StoredValue::new(repo.clone());
    let checks_map = RwSignal::new(BTreeMap::<String, Vec<CheckRun>>::new());

    let data = LocalResource::new(move || {
        let _tick = ctx.tick.get();
        let client = ctx.client();
        let r = repo_stored.get_value();
        async move {
            let prs = client.list_prs(&r, !all).await?;
            spawn_check_dots_fetch(client, r, &prs, checks_map);
            Ok::<_, anvil_client::ClientError>(prs)
        }
    });

    let open_href = Route::Prs {
        repo: repo.clone(),
        all: false,
    }
    .to_href();
    let all_href = Route::Prs { repo, all: true }.to_href();

    view! {
        <div class="bar">
            <a class="btn" class:on=!all href=open_href>"Open"</a>
            <a class="btn" class:on=all href=all_href>"All"</a>
            <button type="button" class="new-pr" on:click=move |_| ctx.sheet.set(Some(crate::state::ActiveSheet::NewPull {repo:repo_stored.get_value()}))>{icon(Icon::Plus)}"New PR"</button>
        </div>
        <input
            class="filter"
            type="search"
            placeholder="filter pull requests (f)..."
            prop:value=move || ctx.filter_text.get()
            on:input=move |ev| ctx.filter_text.set(event_target_value(&ev))
        />
        {move || match data.get() {
            None => view! { <div class="empty">"loading pull requests..."</div> }.into_any(),
            Some(Err(err)) => view! { <div class="err">{err.to_string()}</div> }.into_any(),
            Some(Ok(prs)) => render_prs_list(
                &repo_stored.get_value(),
                prs,
                &checks_map.get(),
                &ctx.filter_text.get(),
                ctx.now_secs.get(),
            ),
        }}
    }
    .into_any()
}

fn spawn_check_dots_fetch(
    client: AnvilClient,
    repo: String,
    prs: &[PullRequest],
    checks_map: RwSignal<BTreeMap<String, Vec<CheckRun>>>,
) {
    let shas: Vec<String> = prs
        .iter()
        .filter(|p| p.state == "open" && !p.head_sha.is_empty())
        .take(MAX_CHECK_DOT_PRS)
        .map(|p| p.head_sha.clone())
        .collect();
    if shas.is_empty() {
        return;
    }
    spawn_local(async move {
        let mut map = BTreeMap::new();
        for sha in shas {
            if let Ok(runs) = client.list_checks(&repo, &sha).await
                && !runs.is_empty()
            {
                map.insert(sha, runs);
            }
        }
        let _ = checks_map.try_set(map);
    });
}

fn render_prs_list(
    repo: &str,
    prs: Vec<PullRequest>,
    checks: &BTreeMap<String, Vec<CheckRun>>,
    query: &str,
    now: i64,
) -> AnyView {
    let filtered: Vec<_> = prs
        .into_iter()
        .filter(|p| {
            filter_matches(
                &format!(
                    "#{} {} {} {}",
                    p.number, p.title, p.head_branch, p.base_branch
                ),
                query,
            )
        })
        .collect();
    if filtered.is_empty() {
        return view! { <div class="empty">"no pull requests"</div> }.into_any();
    }
    filtered
        .into_iter()
        .map(|pr| {
            let href = Route::PrDetail {
                repo: repo.to_owned(),
                number: pr.number,
                tab: PrTab::Conversation,
                target_comment: None,
            }
            .to_href();
            let runs = checks.get(&pr.head_sha).cloned().unwrap_or_default();
            let state = pr.display_state().to_owned();
            let open = pr.state=="open";
            let age = ago(pr.updated_at,now);
            let status = anvil_client::summarize_checks(&runs);
            view! {
                <a class="row" href=href>
                    <span class="main">
                        <span class="title-line"><b>{pr.title}</b><StateTag state=state /></span>
                        <span class="facts">
                            <span class="ref">{icon(Icon::Pull)}{format!("#{}",pr.number)}</span>
                            <span class="branch">{icon(Icon::Branch)}{format!("{} → {}",pr.head_branch,pr.base_branch)}</span>
                            {pr.issue.map(|id|view!{<span class="ref">{icon(Icon::Issue)}{format!("#{id}")}</span>})}
                            <span>{age}</span>
                            {(!runs.is_empty()).then(|| view!{
                                {open.then(||view!{<crate::components::Working runs=runs.clone()/>})}
                                <CheckDots checks=runs />
                            })}
                        </span>
                        {(status.bad>0).then(||view!{<span class="ba small">{icon(Icon::Alert)}{format!("{} failed",status.bad)}</span>})}
                    </span>
                </a>
            }
        })
        .collect_view()
        .into_any()
}
