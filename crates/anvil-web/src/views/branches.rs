//! Branches view (`/:repo/branches`) with promotion shortcut, ahead/behind compare links, and
//! legacy `RepoInfo.branches` fallback when the server does not advertise `browse`.

use crate::components::{Icon, icon};
use anvil_client::{
    Branch, DEFAULT_PROMOTE_FROM, RepoInfo, Route, ago, is_protected_base, promotion_pair,
    short_sha,
};
use leptos::prelude::*;

use crate::state::AppCtx;

/// Minimal branch entry rendered when the server does not support the `browse` capability.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegacyBranchRow {
    pub name: String,
    pub is_default: bool,
    pub protected: bool,
}

#[derive(Clone)]
enum BranchesData {
    Rich(Vec<Branch>),
    Legacy(Option<Vec<LegacyBranchRow>>),
}

/// Extracts legacy branch rows from `repos` for `repo`, returning `None` if `repo` is not found.
#[must_use]
pub fn legacy_branch_rows(repos: &[RepoInfo], repo: &str) -> Option<Vec<LegacyBranchRow>> {
    let info = repos.iter().find(|r| r.name == repo)?;
    Some(
        info.branches
            .iter()
            .map(|name| LegacyBranchRow {
                name: name.clone(),
                is_default: name == &info.default_branch,
                protected: is_protected_base(name),
            })
            .collect(),
    )
}

/// Sorts rich branch entries with the default branch first, then most recent commit timestamp.
pub fn sort_branches(branches: &mut [Branch]) {
    branches.sort_by(|a, b| {
        b.default
            .cmp(&a.default)
            .then(b.timestamp.cmp(&a.timestamp))
    });
}

/// Renders `/:repo/branches`.
#[component]
pub fn BranchesView(repo: String) -> impl IntoView {
    let Some(ctx) = use_context::<AppCtx>() else {
        return view! { <div class="empty">"context unavailable"</div> }.into_any();
    };

    let repo_stored = StoredValue::new(repo);
    let data = LocalResource::new(move || {
        let _tick = ctx.tick.get();
        let supports_browse = ctx.caps.get().supports_browse();
        let client = ctx.client();
        let r = repo_stored.get_value();
        async move {
            if supports_browse {
                let mut list = client.list_branches(&r).await?;
                sort_branches(&mut list);
                Ok::<_, anvil_client::ClientError>(BranchesData::Rich(list))
            } else {
                let repos = client.list_repos().await?;
                ctx.repos_cache.set(Some(repos.clone()));
                Ok(BranchesData::Legacy(legacy_branch_rows(&repos, &r)))
            }
        }
    });

    view! {
        {move || match data.get() {
            None => view! { <div class="empty">"loading branches..."</div> }.into_any(),
            Some(Err(err)) => view! { <div class="err">{err.to_string()}</div> }.into_any(),
            Some(Ok(BranchesData::Rich(branches))) if branches.is_empty() => {
                view! { <div class="empty">"no branches"</div> }.into_any()
            }
            Some(Ok(BranchesData::Rich(branches))) => {
                render_branch_list(&repo_stored.get_value(), branches, ctx.now_secs.get())
            }
            Some(Ok(BranchesData::Legacy(None))) => {
                view! { <div class="empty">"no such repo"</div> }.into_any()
            }
            Some(Ok(BranchesData::Legacy(Some(rows)))) if rows.is_empty() => {
                view! { <div class="empty">"no branches"</div> }.into_any()
            }
            Some(Ok(BranchesData::Legacy(Some(rows)))) => render_legacy_branch_list(rows),
        }}
    }
    .into_any()
}

fn render_legacy_branch_list(rows: Vec<LegacyBranchRow>) -> AnyView {
    rows.into_iter()
        .map(|row| {
            view! {
                <div class="row">
                    <span class="main">
                        <span class="rt">
                            <b>{row.name}</b>
                            " "
                            {row.is_default.then(|| view! { <span class="tag ok">"default"</span> })}
                            " "
                            {row.protected.then(|| view! { <span class="tag warn">"protected"</span> })}
                        </span>
                    </span>
                </div>
            }
        })
        .collect_view()
        .into_any()
}

fn render_branch_list(repo: &str, branches: Vec<Branch>, now: i64) -> AnyView {
    let default_branch = branches
        .iter()
        .find(|b| b.default)
        .map_or_else(|| "main".to_owned(), |b| b.name.clone());
    let promo = render_promotion_banner(repo, &default_branch, &branches);

    view! {
        {promo}
        {branches
            .into_iter()
            .map(|b| render_branch_row(repo, &default_branch, b, now))
            .collect_view()}
    }
    .into_any()
}

fn render_promotion_banner(
    repo: &str,
    default_branch: &str,
    branches: &[Branch],
) -> Option<AnyView> {
    if !branches.iter().any(|b| b.name == DEFAULT_PROMOTE_FROM) {
        return None;
    }
    let pair = promotion_pair(default_branch, DEFAULT_PROMOTE_FROM)?;
    let cmp_href = Route::Compare {
        repo: repo.to_owned(),
        base: pair.to.clone(),
        head: pair.from.clone(),
        three_dot: true,
    }
    .to_href();
    let label = format!("promote {} → {}", pair.from, pair.to);
    Some(
        view! {
            <a class="card link" href=cmp_href>
                <div class="line">
                    <b>{label}</b>
                    <span class="grow"></span>
                    <span class="m small">"review & promote →"</span>
                </div>
            </a>
        }
        .into_any(),
    )
}

fn render_branch_row(repo: &str, default_branch: &str, b: Branch, now: i64) -> AnyView {
    let code_href = Route::tree(repo, &b.name, "").to_href();
    let log_href = Route::Commits {
        repo: repo.to_owned(),
        git_ref: Some(b.name.clone()),
        skip: 0,
    }
    .to_href();
    let cmp_pair = (!b.default).then(|| {
        let href = Route::Compare {
            repo: repo.to_owned(),
            base: default_branch.to_owned(),
            head: b.name.clone(),
            three_dot: true,
        }
        .to_href();
        (format!("+{} -{}", b.ahead, b.behind), href)
    });
    let sha = short_sha(&b.sha);
    let sub = format!(
        " · {} · {} · {}",
        b.summary,
        b.author,
        ago(b.timestamp, now)
    );
    let protected = is_protected_base(&b.name);

    view! {
        <div class="row">
            <a class="main" href=code_href>
                <span class="rt">
                    <b class="branch">{icon(Icon::Branch)}{b.name}</b>
                    " "
                    {b.default.then(|| view! { <span class="tag ok">"default"</span> })}
                    " "
                    {protected.then(|| view! { <span class="tag warn">"protected"</span> })}
                </span>
                <span class="rs"><span class="sha">{sha}</span>{sub}</span>
            </a>
            {cmp_pair.map(|(ab, href)| view! { <a class="rv ab" href=href>{icon(Icon::Compare)}{ab}</a> })}
            <a class="btn" href=log_href>{icon(Icon::Commit)}"Log"</a>
        </div>
    }
    .into_any()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_repo(name: &str, default_branch: &str, branches: &[&str]) -> RepoInfo {
        RepoInfo {
            name: name.into(),
            path: format!("/repos/{name}"),
            default_branch: default_branch.into(),
            branches: branches.iter().map(|s| (*s).to_owned()).collect(),
            open_prs: 0,
            open_issues: 0,
        }
    }

    #[test]
    fn legacy_branch_rows_maps_repo_info_and_marks_default_and_protected() {
        let repos = vec![sample_repo(
            "anvil-ui",
            "main",
            &["main", "staging", "feat/x"],
        )];

        assert_eq!(legacy_branch_rows(&repos, "missing"), None);
        assert_eq!(
            legacy_branch_rows(&repos, "anvil-ui"),
            Some(vec![
                LegacyBranchRow {
                    name: "main".into(),
                    is_default: true,
                    protected: true,
                },
                LegacyBranchRow {
                    name: "staging".into(),
                    is_default: false,
                    protected: false,
                },
                LegacyBranchRow {
                    name: "feat/x".into(),
                    is_default: false,
                    protected: false,
                },
            ])
        );
    }

    #[test]
    fn sort_branches_places_default_first_then_newest_timestamp() {
        let mut list = vec![
            Branch {
                name: "old".into(),
                sha: "1".into(),
                summary: String::new(),
                author: String::new(),
                timestamp: 100,
                default: false,
                ahead: 0,
                behind: 0,
            },
            Branch {
                name: "main".into(),
                sha: "2".into(),
                summary: String::new(),
                author: String::new(),
                timestamp: 50,
                default: true,
                ahead: 0,
                behind: 0,
            },
            Branch {
                name: "staging".into(),
                sha: "3".into(),
                summary: String::new(),
                author: String::new(),
                timestamp: 200,
                default: false,
                ahead: 0,
                behind: 0,
            },
        ];

        sort_branches(&mut list);
        let names: Vec<&str> = list.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(names, vec!["main", "staging", "old"]);
    }
}
