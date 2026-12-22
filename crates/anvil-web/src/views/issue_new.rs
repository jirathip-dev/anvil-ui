//! New Issue creation view (`/:repo/issues/new`).

use crate::components::{Icon, icon};
use std::collections::BTreeSet;

use anvil_client::{CreateIssueRequest, Route, parse_labels};
use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::components::{render_composer_body, render_write_preview_tabs};
use crate::state::AppCtx;

#[derive(Clone, Copy)]
struct NewIssueSignals {
    title: RwSignal<String>,
    body: RwSignal<String>,
    labels: RwSignal<String>,
    busy: RwSignal<bool>,
    err: RwSignal<Option<String>>,
}

/// Session draft keys for creating a new issue in `repo`.
#[must_use]
pub fn new_issue_draft_keys(repo: &str) -> (String, String, String) {
    (
        format!("new-issue-title-{repo}"),
        format!("new-issue-body-{repo}"),
        format!("new-issue-labels-{repo}"),
    )
}

fn clear_new_issue_drafts(ctx: AppCtx, keys: StoredValue<(String, String, String)>) {
    let (tk, bk, lk) = keys.get_value();
    ctx.clear_draft(&tk);
    ctx.clear_draft(&bk);
    ctx.clear_draft(&lk);
}

pub(super) fn render_draft_input(
    ctx: AppCtx,
    signal: RwSignal<String>,
    draft_key: String,
    placeholder: &'static str,
) -> AnyView {
    view! {
        <input
            class="filter"
            type="text"
            placeholder=placeholder
            aria-label=placeholder
            prop:value=move || signal.get()
            on:input=move |ev| {
                let v = event_target_value(&ev);
                signal.set(v.clone());
                ctx.write_draft(&draft_key, &v);
            }
        />
    }
    .into_any()
}

/// Renders `/:repo/issues/new` with title, markdown body (write/preview + draft), and labels.
#[component]
pub fn IssueNewView(repo: String) -> impl IntoView {
    let Some(ctx) = use_context::<AppCtx>() else {
        return view! { <div class="empty">"context unavailable"</div> }.into_any();
    };

    let (tk, bk, lk) = new_issue_draft_keys(&repo);
    let sig = NewIssueSignals {
        title: RwSignal::new(ctx.read_draft(&tk)),
        body: RwSignal::new(ctx.read_draft(&bk)),
        labels: RwSignal::new(ctx.read_draft(&lk)),
        busy: RwSignal::new(false),
        err: RwSignal::new(Option::<String>::None),
    };
    let preview = RwSignal::new(false);
    let cancel_href = Route::Issues {
        repo: repo.clone(),
        all: false,
    }
    .to_href();
    let md_ctx = ctx.md_ctx(Some(&repo), None, "", BTreeSet::new());
    let keys = StoredValue::new((tk.clone(), bk.clone(), lk.clone()));
    let r_sub = repo.clone();
    let submit = move |_| submit_new_issue(ctx, r_sub.clone(), keys, sig);
    let on_cancel = move |_| clear_new_issue_drafts(ctx, keys);

    view! {
        <h1 class="title">{icon(Icon::Issue)}"New issue"</h1>
        <div class="composer">
            {render_draft_input(ctx, sig.title, tk, "title")}
            {render_write_preview_tabs(preview)}
            {move || render_composer_body(Some(ctx), sig.body, preview.get(), &bk, "description (markdown supported)...", &md_ctx)}
            {render_draft_input(ctx, sig.labels, lk, "labels (comma separated, e.g. bug, ui)")}
            {move || sig.err.get().map(|e| view! { <div class="err">{e}</div> })}
            <div class="acts">
                <a class="btn" href=cancel_href on:click=on_cancel>"cancel"</a>
                <button
                    type="button"
                    data-submit="1"
                    disabled=move || sig.busy.get() || sig.title.get().trim().is_empty()
                    on:click=submit
                >
                    "create issue"
                </button>
            </div>
        </div>
    }
    .into_any()
}

fn submit_new_issue(
    ctx: AppCtx,
    repo: String,
    keys: StoredValue<(String, String, String)>,
    sig: NewIssueSignals,
) {
    let t = sig.title.get_untracked();
    if t.trim().is_empty() || sig.busy.get_untracked() {
        return;
    }
    let req = CreateIssueRequest {
        title: t,
        body: sig.body.get_untracked(),
        labels: parse_labels(&sig.labels.get_untracked()),
    };
    let (tk, bk, lk) = keys.get_value();
    let client = ctx.client();
    sig.busy.set(true);
    sig.err.set(None);
    spawn_local(async move {
        match client.create_issue(&repo, &req).await {
            Ok(created) => {
                ctx.clear_draft(&tk);
                ctx.clear_draft(&bk);
                ctx.clear_draft(&lk);
                ctx.bump_tick();
                ctx.navigate_route(&Route::IssueDetail {
                    repo,
                    number: created.number,
                });
            }
            Err(e) => {
                let _ = sig.err.try_set(Some(e.to_string()));
                let _ = sig.busy.try_set(false);
            }
        }
    });
}
