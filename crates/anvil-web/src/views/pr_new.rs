use super::issue_new::render_draft_input;
use crate::components::{Icon, icon, render_composer_body, render_write_preview_tabs};
use crate::state::AppCtx;
use anvil_client::{Branch, ClientError, CreatePrRequest, PrTab, RepoInfo, Route};
use leptos::prelude::*;
use leptos::task::spawn_local;
use std::collections::BTreeSet;

#[derive(Clone, Copy)]
struct Form {
    title: RwSignal<String>,
    body: RwSignal<String>,
    issue: RwSignal<String>,
    head: RwSignal<String>,
    base: RwSignal<String>,
    busy: RwSignal<bool>,
    error: RwSignal<Option<String>>,
}

impl Form {
    fn guard_dismissal(self, ctx: AppCtx) {
        let target = self.base.get_untracked();
        ctx.guard_sheet(move || {
            !self.busy.get_untracked()
                && ((self.head.get_untracked().is_empty() && self.base.get_untracked() == target)
                    || crate::browser::confirm_exit(
                        "Close and reset branch choices? Your text draft will be kept.",
                    ))
        });
    }

    fn request(self, body: &str) -> Result<CreatePrRequest, anvil_client::ClientError> {
        CreatePrRequest::from_fields(
            &self.head.get_untracked(),
            &self.base.get_untracked(),
            &self.title.get_untracked(),
            body,
            &self.issue.get_untracked(),
        )
    }
}

pub(super) fn new_pull(ctx: AppCtx, repo: String) -> AnyView {
    let name = repo.clone();
    let cached = ctx
        .repos_cache
        .get_untracked()
        .and_then(|items| items.into_iter().find(|item| item.name == repo));
    let branches = LocalResource::new(move || {
        let client = ctx.client();
        let repo = name.clone();
        let fallback = cached.clone();
        async move {
            let legacy = client.clone();
            let repos = move || async move {
                let repos = legacy.list_repos().await?;
                let _ = ctx.repos_cache.try_set(Some(repos.clone()));
                Ok(repos)
            };
            branch_choices(&repo, client.list_branches(&repo).await, fallback, repos).await
        }
    });
    view! {
        <h3>{icon(Icon::Pull)}"New PR · "{repo.clone()}</h3>
        {move || match branches.get() {
            Some(Ok((names,base))) if names.len()>=2 => editor(ctx,repo.clone(),names,base),
            Some(Ok(_)) => unavailable(ctx,"A pull request needs two branches.".into()),
            Some(Err(error)) => unavailable(ctx,format!("Branches unavailable · {error}")),
            None => unavailable(ctx,"Loading branches…".into()),
        }}
    }
    .into_any()
}

type BranchChoices = (Vec<String>, String);

async fn branch_choices<F>(
    repo: &str,
    listed: Result<Vec<Branch>, ClientError>,
    cached: Option<RepoInfo>,
    fetch_repos: impl FnOnce() -> F,
) -> Result<BranchChoices, ClientError>
where
    F: Future<Output = Result<Vec<RepoInfo>, ClientError>>,
{
    let err = match listed {
        Ok(items) => {
            let base = items
                .iter()
                .find(|item| item.default)
                .map_or_default(|item| item.name.clone());
            return Ok((items.into_iter().map(|item| item.name).collect(), base));
        }
        Err(err) => err,
    };
    let info = match cached {
        Some(info) => Some(info),
        None => fetch_repos()
            .await
            .ok()
            .and_then(|repos| repos.into_iter().find(|item| item.name == repo)),
    };
    info.map(|info| (info.branches, info.default_branch))
        .ok_or(err)
}

fn unavailable(ctx: AppCtx, message: String) -> AnyView {
    view!{ <p>{message}</p><button type="button" on:click=move |_|ctx.dismiss_sheet()>"Close"</button> }.into_any()
}

fn picker(
    label: &'static str,
    names: Vec<String>,
    selection: RwSignal<String>,
    busy: RwSignal<bool>,
) -> AnyView {
    let selected = selection.get_untracked();
    view! {
        <label>{label}
            <select aria-label=label disabled=move || busy.get() on:change=move |ev|selection.set(event_target_value(&ev))>
                <option value="" selected=selected.is_empty() disabled=true>"Choose branch"</option>
                {names.into_iter().map(|branch|{
                    let active = branch==selected;
                    view!{<option value=branch selected=active>{branch.clone()}</option>}
                }).collect_view()}
            </select>
        </label>
    }
    .into_any()
}

fn editor(ctx: AppCtx, repo: String, branches: Vec<String>, base: String) -> AnyView {
    let key = |field: &str| format!("new-pr-{repo}-{field}");
    let title_key = key("title");
    let body_key = key("body");
    let issue_key = key("issue");
    let form = Form {
        title: RwSignal::new(ctx.read_draft(&title_key)),
        body: RwSignal::new(ctx.read_draft(&body_key)),
        issue: RwSignal::new(ctx.read_draft(&issue_key)),
        head: RwSignal::new(String::new()),
        base: RwSignal::new(if branches.contains(&base) {
            base
        } else {
            String::new()
        }),
        busy: RwSignal::new(false),
        error: RwSignal::new(None),
    };
    form.guard_dismissal(ctx);
    let invalid = Memo::new(move |_| {
        CreatePrRequest::from_fields(
            &form.head.get(),
            &form.base.get(),
            &form.title.get(),
            "",
            &form.issue.get(),
        )
        .err()
        .map(|e| match e {
            anvil_client::ClientError::InvalidInput { message } => message,
            other => other.to_string(),
        })
    });
    let preview = RwSignal::new(false);
    let md_ctx = ctx.md_ctx(Some(&repo), None, "", BTreeSet::new());
    view!{
        <div class="composer pr-form">
            <div class="pr-branches">
                {picker("Target",branches.clone(),form.base,form.busy)}
                {picker("Source",branches,form.head,form.busy)}
            </div>
            {render_draft_input(ctx,form.title,title_key,"Title")}
            {render_draft_input(ctx,form.issue,issue_key,"Linked issue # (optional)")}
            {move || (!form.head.get().is_empty() || !form.issue.get().is_empty()).then(|| invalid.get().map(|message|view!{<p class="wa" role="status">{message}</p>}))}
            {render_write_preview_tabs(preview)}
            {move || render_composer_body(Some(ctx),form.body,preview.get(),&body_key,"Description (Markdown)",&md_ctx)}
            {move || form.error.get().map(|message|view!{<div class="err" role="alert">{message}</div>})}
            <div class="acts">
                <button type="button" on:click=move |_|ctx.dismiss_sheet() disabled=move || form.busy.get()>"Cancel"</button>
                <button type="button" data-submit="1" disabled=move || form.busy.get() || invalid.get().is_some()
                    on:click=move |_|submit(ctx,repo.clone(),form)>
                    {move || if form.busy.get() {"Creating…"}else{"Create PR"}}
                </button>
            </div>
        </div>
    }.into_any()
}

fn submit(ctx: AppCtx, repo: String, form: Form) {
    if form.busy.get_untracked() {
        return;
    }
    let fields = [
        ("title", form.title.get_untracked()),
        ("body", form.body.get_untracked()),
        ("issue", form.issue.get_untracked()),
    ];
    let Ok(req) = form.request(&form.body.get_untracked()) else {
        return;
    };
    form.busy.set(true);
    form.error.set(None);
    let client = ctx.client();
    spawn_local(async move {
        match client.create_pr(&repo, &req).await {
            Ok(pr) => {
                for (field, value) in fields {
                    ctx.clear_draft_if_unchanged(&format!("new-pr-{repo}-{field}"), &value);
                }
                if form.busy.try_get_untracked().is_some() {
                    ctx.sheet.set(None);
                    ctx.navigate_route(&Route::PrDetail {
                        repo,
                        number: pr.number,
                        tab: PrTab::Conversation,
                        target_comment: None,
                    });
                } else {
                    ctx.bump_tick();
                }
            }
            Err(error) => {
                let _ = form.error.try_set(Some(error.to_string()));
                let _ = form.busy.try_set(false);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block_on;
    use std::cell::Cell;

    fn repo(name: &str) -> RepoInfo {
        RepoInfo {
            name: name.into(),
            path: format!("/srv/{name}"),
            default_branch: "staging".into(),
            branches: vec!["staging".into(), "cache".into()],
            open_issues: 0,
            open_prs: 0,
        }
    }

    fn missing() -> ClientError {
        ClientError::Http {
            status: 404,
            message: "not found".into(),
        }
    }

    #[test]
    fn legacy_deep_link_fetches_repos_on_cache_miss() {
        let fetched = Cell::new(0_u32);
        let fetch = || {
            fetched.set(fetched.get() + 1);
            async { Ok(vec![repo("other"), repo("atlas")]) }
        };
        let choices = block_on(branch_choices("atlas", Err(missing()), None, fetch));
        assert_eq!(fetched.get(), 1);
        assert!(matches!(
            choices.as_ref().map(|(names, base)| (names.as_slice(), base.as_str())),
            Ok(([staging, cache], "staging")) if staging == "staging" && cache == "cache"
        ));
    }

    #[test]
    fn cached_repo_skips_fetch_and_unknown_repo_keeps_branch_error() {
        let fetched = Cell::new(0_u32);
        let fetch = || {
            fetched.set(fetched.get() + 1);
            async { Ok(vec![repo("other")]) }
        };
        let cached = block_on(branch_choices(
            "atlas",
            Err(missing()),
            Some(repo("atlas")),
            fetch,
        ));
        assert_eq!(fetched.get(), 0);
        assert!(cached.is_ok());

        let unknown = block_on(branch_choices("atlas", Err(missing()), None, fetch));
        assert_eq!(fetched.get(), 1);
        assert!(matches!(
            unknown,
            Err(ClientError::Http { status: 404, .. })
        ));
    }
}
