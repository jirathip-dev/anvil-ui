use crate::components::{Icon, icon};
use anvil_client::{Issue, Route, ago, filter_matches};
use leptos::prelude::*;

use crate::components::WorkRow;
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
        <div class="bar work-bar">
            <a class="btn" class:on=!all href=open_href>"Open"</a>
            <a class="btn" class:on=all href=all_href>"All"</a>
            <span class="grow"></span>
            <a class="btn primary" href=new_href>{icon(Icon::Plus)}"New issue"</a>
        </div>
        <input
            class="filter"
            type="search"
            aria-label="Filter issues" placeholder="Filter issues"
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
            let age = ago(issue.updated_at, now);
            let labels = anvil_client::presentation::label_caption(&issue.labels);
            let glyph = if issue.state == "closed" { Icon::Check } else { Icon::Issue };
            view! {
                <WorkRow href=href glyph=glyph number=issue.number title=issue.title state=issue.state age=age>
                    <span class="clip">{labels.names}</span>
                    {labels.more.map(|count| view! { <span class="count">{count}</span> })}
                </WorkRow>
            }
        })
        .collect_view()
        .into_any()
}
