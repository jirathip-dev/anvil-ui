//! Issues list view (`/:repo/issues`).

use anvil_client::{Issue, Route, ago, filter_matches};
use leptos::prelude::*;

use crate::components::{Labels, StateTag};
use crate::state::AppCtx;

/// Renders `/:repo/issues` with open/all toggle, `[new]` button, and live filter.
#[component]
pub fn IssuesView(repo: String, all: bool) -> impl IntoView {
    let Some(ctx) = use_context::<AppCtx>() else {
        return view! { <div class="empty">"context unavailable"</div> }.into_any();
    };

    let repo_stored = StoredValue::new(repo.clone());
    let data = LocalResource::new(move || {
        let _tick = ctx.tick.get();
        let client = ctx.client();
        let r = repo_stored.get_value();
        async move { client.list_issues(&r, !all).await }
    });

    let open_href = Route::Issues {
        repo: repo.clone(),
        all: false,
    }
    .to_href();
    let all_href = Route::Issues {
        repo: repo.clone(),
        all: true,
    }
    .to_href();
    let new_href = Route::IssueNew { repo }.to_href();

    view! {
        <div class="bar">
            <a class="btn" class:on=!all href=open_href>"open"</a>
            <a class="btn" class:on=all href=all_href>"all"</a>
            <span class="grow"></span>
            <a class="btn" href=new_href>"new"</a>
        </div>
        <input
            class="filter"
            type="search"
            placeholder="filter issues (f)..."
            prop:value=move || ctx.filter_text.get()
            on:input=move |ev| ctx.filter_text.set(event_target_value(&ev))
        />
        {move || match data.get() {
            None => view! { <div class="empty">"loading issues..."</div> }.into_any(),
            Some(Err(err)) => view! { <div class="err">{err.to_string()}</div> }.into_any(),
            Some(Ok(issues)) => render_issues_list(
                &repo_stored.get_value(),
                issues,
                &ctx.filter_text.get(),
                ctx.now_secs.get(),
            ),
        }}
    }
    .into_any()
}

fn render_issues_list(repo: &str, issues: Vec<Issue>, query: &str, now: i64) -> AnyView {
    let filtered: Vec<_> = issues
        .into_iter()
        .filter(|i| {
            filter_matches(
                &format!("#{} {} {}", i.number, i.title, i.labels.join(" ")),
                query,
            )
        })
        .collect();
    if filtered.is_empty() {
        return view! { <div class="empty">"no issues"</div> }.into_any();
    }
    filtered
        .into_iter()
        .map(|issue| {
            let href = Route::IssueDetail {
                repo: repo.to_owned(),
                number: issue.number,
            }
            .to_href();
            let sub = format!("#{} · {}", issue.number, ago(issue.updated_at, now));
            view! {
                <a class="row" href=href>
                    <span class="main">
                        <span class="rt">
                            <b>{issue.title}</b>
                            <Labels labels=issue.labels />
                        </span>
                        <span class="rs">{sub}</span>
                    </span>
                    <StateTag state=issue.state />
                </a>
            }
        })
        .collect_view()
        .into_any()
}
