use anvil_client::{
    Action, AnvilStore, CommitLogKey, EventsKey, FetchTarget, Loadable, Moved, RunningLoads,
    SearchKey,
};

use super::DesktopBackend;
use crate::model::route::{PrTab, Route};

const EVENTS_DASHBOARD_LIMIT: usize = 200;
const EVENTS_FEED_LIMIT: usize = 100;
const COMMITS_PAGE_SIZE: usize = 50;
const PR_CHECKS_PREFETCH_LIMIT: usize = 30;

fn needs_fetch<T>(slot: &Loadable<T>) -> bool {
    (slot.data.is_none() || slot.stale) && !slot.loading
}

fn needs_initial<T>(slot: &Loadable<T>) -> bool {
    slot.data.is_none() && !slot.loading
}

const fn needs_capabilities(route: &Route) -> bool {
    !matches!(route, Route::Repos | Route::Events)
}

impl DesktopBackend {
    pub(crate) fn capabilities_known(&self, route: &Route) {
        if needs_capabilities(route) {
            self.ensure_route_data(route);
        }
    }

    #[cfg(test)]
    pub(crate) async fn loads_idle(&self) {
        self.shown.loads.idle().await;
    }

    #[cfg(test)]
    pub(crate) async fn bootstrap_route(&self, route: &Route) {
        let store = self.store();
        bootstrap_and_fetch(&store, route, &self.shown.loads).await;
    }

    #[cfg(test)]
    pub(crate) async fn fetch_route_now(&self, route: &Route) {
        let store = self.store();
        fetch_route(&store, route).await;
    }
}

pub(super) async fn bootstrap_and_fetch(store: &AnvilStore, route: &Route, loads: &RunningLoads) {
    let known = store.read_state(|s| s.capabilities.clone());
    let page = async {
        let _load = loads.begin();
        fetch_route(store, route).await;
    };
    let support = async {
        store.detect_capabilities().await;
        if needs_capabilities(route) && store.read_state(|s| s.capabilities != known) {
            let _load = loads.begin();
            fetch_route_after_repos(store, route).await;
        }
    };
    tokio::join!(page, support);
}

pub(super) async fn fetch_route(store: &AnvilStore, route: &Route) {
    if matches!(route, Route::Repos) {
        tokio::join!(ensure_repos_loaded(store), ensure_dashboard(store));
    } else {
        ensure_repos_loaded(store).await;
    }
    fetch_route_after_repos(store, route).await;
}

async fn fetch_route_after_repos(store: &AnvilStore, route: &Route) {
    if let Some(repo) = route.repo() {
        store.dispatch(Action::SelectRepo(Some(repo.to_owned())));
        ensure_repo_stats_strip(store, repo).await;
    } else {
        store.dispatch(Action::SelectRepo(None));
    }
    match route {
        Route::Events => ensure_events(store, None, EVENTS_FEED_LIMIT).await,
        Route::Tree { repo, rest } => fetch_tree(store, repo, rest.as_deref()).await,
        Route::Blob { repo, rest, .. } => fetch_blob(store, repo, rest).await,
        Route::Commits {
            repo,
            git_ref,
            skip,
        } => fetch_commits(store, repo, git_ref.as_deref(), *skip).await,
        Route::Commit { repo, sha } => fetch_commit(store, repo, sha).await,
        Route::Compare {
            repo,
            base,
            head,
            three_dot,
        } => fetch_compare(store, repo, base, head, *three_dot).await,
        Route::Branches { repo } => fetch_branches(store, repo).await,
        Route::Prs { repo, all } => fetch_prs(store, repo, !*all).await,
        Route::PrDetail {
            repo, number, tab, ..
        } => fetch_pr_detail(store, repo, *number, *tab).await,
        Route::Issues { repo, all } => fetch_issues(store, repo, !*all).await,
        Route::Repos | Route::IssueNew { .. } => {}
        Route::IssueDetail { repo, number } => {
            fetch_issue_detail(store, repo, *number).await;
            ensure_events(store, Some(repo), anvil_client::PR_TIMELINE_EVENT_LIMIT).await;
        }
        Route::Search { repo, query } => fetch_search(store, repo.as_deref(), query).await,
        Route::Stats { repo, git_ref } => fetch_stats(store, repo, git_ref.as_deref()).await,
        Route::Settings { repo } => fetch_settings(store, repo).await,
    }
}

async fn ensure_repos_loaded(store: &AnvilStore) {
    if store.read_state(|s| needs_fetch(&s.repos)) {
        store.refresh_repos().await.ok();
    }
}

async fn ensure_dashboard(store: &AnvilStore) {
    let failing = async {
        if store.read_state(|s| needs_fetch(&s.failing_prs)) {
            store.refresh_failing_prs().await;
        }
    };
    tokio::join!(ensure_events(store, None, EVENTS_DASHBOARD_LIMIT), failing);
}

async fn ensure_repo_stats_strip(store: &AnvilStore, repo: &str) {
    let (has_stats, default_ref) = store.read_state(|s| {
        let def = crate::model::controller::stats_ref(s, repo, None).map(str::to_owned);
        (s.capabilities.supports_stats(), def)
    });
    if !has_stats {
        return;
    }
    let Some(ref_name) = default_ref else {
        return;
    };
    let needs = store.read_state(|s| {
        s.repo(repo)
            .and_then(|r| r.stats.get(&ref_name))
            .is_none_or(needs_fetch)
    });
    if needs
        && store
            .confirm_code(&FetchTarget::Stats {
                repo: repo.to_owned(),
                git_ref: ref_name.clone(),
            })
            .await
            == Moved::Yes
    {
        store.load_stats(repo, Some(&ref_name)).await.ok();
    }
}

async fn ensure_events(store: &AnvilStore, repo: Option<&str>, limit: usize) {
    let key = EventsKey {
        repo: repo.map(str::to_owned),
        limit,
    };
    let needs = store.read_state(|s| s.events.get(&key).is_none_or(needs_fetch));
    if needs {
        store.refresh_events(repo, limit).await.ok();
    }
}

async fn fetch_tree(store: &AnvilStore, repo: &str, rest: Option<&str>) {
    let resolved = rest
        .map(str::to_owned)
        .or_else(|| resolve_default_branch(store, repo));
    let Some(key) = resolved else { return };
    let needs = store.read_state(|s| {
        s.capabilities.supports_browse()
            && s.repo(repo)
                .and_then(|r| r.trees.get(&key))
                .is_none_or(needs_fetch)
    });
    if needs
        && store
            .confirm_code(&FetchTarget::Tree {
                repo: repo.to_owned(),
                key: key.clone(),
            })
            .await
            == Moved::Yes
    {
        store.load_tree(repo, &key).await.ok();
    }
}

async fn fetch_blob(store: &AnvilStore, repo: &str, rest: &str) {
    let needs = store.read_state(|s| {
        s.capabilities.supports_browse()
            && s.repo(repo)
                .and_then(|r| r.blobs.get(rest))
                .is_none_or(needs_fetch)
    });
    if needs
        && store
            .confirm_code(&FetchTarget::Blob {
                repo: repo.to_owned(),
                key: rest.to_owned(),
            })
            .await
            == Moved::Yes
    {
        store.load_blob(repo, rest).await.ok();
    }
}

async fn fetch_commits(store: &AnvilStore, repo: &str, git_ref: Option<&str>, skip: usize) {
    let resolved = git_ref
        .map(str::to_owned)
        .or_else(|| resolve_default_branch(store, repo));
    let Some(ref_name) = resolved else { return };
    let key = CommitLogKey {
        git_ref: ref_name.clone(),
        skip,
        limit: COMMITS_PAGE_SIZE,
    };
    let needs = store.read_state(|s| {
        s.capabilities.supports_browse()
            && s.repo(repo)
                .and_then(|r| r.commits.get(&key))
                .is_none_or(needs_fetch)
    });
    let target = FetchTarget::Commits {
        repo: repo.to_owned(),
        key,
    };
    if needs && store.confirm_code(&target).await == Moved::Yes {
        store
            .load_commits(repo, &ref_name, skip, COMMITS_PAGE_SIZE)
            .await
            .ok();
    }
}

async fn fetch_commit(store: &AnvilStore, repo: &str, sha: &str) {
    let needs = store.read_state(|s| {
        s.capabilities.supports_browse()
            && s.repo(repo)
                .and_then(|r| r.commit_details.get(sha))
                .is_none_or(needs_initial)
    });
    if needs {
        store.load_commit(repo, sha).await.ok();
    }
}

async fn fetch_compare(store: &AnvilStore, repo: &str, base: &str, head: &str, three_dot: bool) {
    let sep = if three_dot { "..." } else { ".." };
    let key = format!("{base}{sep}{head}");
    let needs_cmp = store.read_state(|s| {
        s.capabilities.supports_browse()
            && s.repo(repo)
                .and_then(|r| r.compares.get(&key))
                .is_none_or(needs_fetch)
    });
    let target = FetchTarget::Compare {
        repo: repo.to_owned(),
        key: key.clone(),
    };
    if needs_cmp && store.confirm_code(&target).await == Moved::Yes {
        store.load_compare(repo, base, head, three_dot).await.ok();
    }
    fetch_prs(store, repo, true).await;
    let head_sha = store.read_state(|s| {
        s.repo(repo)
            .and_then(|r| r.compares.get(&key))
            .and_then(|c| c.data.as_ref())
            .map(|c| c.head_sha.clone())
    });
    if let Some(sha) = head_sha {
        ensure_checks(store, repo, &sha).await;
    }
}

async fn fetch_branches(store: &AnvilStore, repo: &str) {
    let needs = store.read_state(|s| {
        s.capabilities.supports_browse() && s.repo(repo).is_none_or(|r| needs_fetch(&r.branches))
    });
    if needs {
        store.load_branches(repo).await.ok();
    }
}

async fn fetch_prs(store: &AnvilStore, repo: &str, open_only: bool) {
    store.dispatch(Action::SetPrsFilter {
        repo: repo.to_owned(),
        open_only,
    });
    let needs = store.read_state(|s| {
        s.repo(repo)
            .map(|r| r.prs.get(open_only))
            .is_none_or(needs_fetch)
    });
    if needs {
        store.load_prs(repo, open_only).await.ok();
    }
    let shas: Vec<String> = store.read_state(|s| {
        s.repo(repo)
            .and_then(|r| r.prs.get(open_only).data.as_ref())
            .map_or_default(|list| {
                list.iter()
                    .take(PR_CHECKS_PREFETCH_LIMIT)
                    .filter(|p| p.state == "open")
                    .map(|p| p.head_sha.clone())
                    .collect()
            })
    });
    for sha in shas {
        ensure_checks(store, repo, &sha).await;
    }
}

async fn fetch_pr_detail(store: &AnvilStore, repo: &str, number: u64, tab: PrTab) {
    let needs_pr = store.read_state(|s| {
        s.repo(repo)
            .and_then(|r| r.pr_details.get(&number))
            .is_none_or(|d| needs_fetch(&d.pr))
    });
    if needs_pr {
        store.load_pr(repo, number).await.ok();
    }
    let pr_meta = store.read_state(|s| {
        s.repo(repo)
            .and_then(|r| r.pr_details.get(&number))
            .and_then(|d| d.pr.data.as_ref())
            .map(|p| (p.head_sha.clone(), p.issue))
    });
    let Some((sha, linked_issue)) = pr_meta else {
        return;
    };
    ensure_checks(store, repo, &sha).await;
    if tab != PrTab::Checks {
        let needs_comments = store.read_state(|s| {
            s.repo(repo)
                .and_then(|r| r.pr_details.get(&number))
                .is_none_or(|d| needs_fetch(&d.comments))
        });
        if needs_comments {
            store.load_pr_comments(repo, number).await.ok();
        }
    }
    if tab == PrTab::Files {
        let needs_diff = store.read_state(|s| {
            s.repo(repo)
                .and_then(|r| r.pr_details.get(&number))
                .is_none_or(|d| needs_fetch(&d.diff_raw))
        });
        if needs_diff {
            store.load_pr_diff(repo, number).await.ok();
        }
    } else if tab == PrTab::Conversation {
        ensure_events(store, Some(repo), anvil_client::PR_TIMELINE_EVENT_LIMIT).await;
        if let Some(issue_num) = linked_issue {
            ensure_issue_comments(store, repo, issue_num).await;
        }
    }
}

async fn fetch_issues(store: &AnvilStore, repo: &str, open_only: bool) {
    store.dispatch(Action::SetIssuesFilter {
        repo: repo.to_owned(),
        open_only,
    });
    let needs = store.read_state(|s| {
        s.repo(repo)
            .map(|r| r.issues.get(open_only))
            .is_none_or(needs_fetch)
    });
    if needs {
        store.load_issues(repo, open_only).await.ok();
    }
}

async fn fetch_issue_detail(store: &AnvilStore, repo: &str, number: u64) {
    let needs_issue = store.read_state(|s| {
        s.repo(repo)
            .and_then(|r| r.issue_details.get(&number))
            .is_none_or(|d| needs_fetch(&d.issue))
    });
    if needs_issue {
        store.load_issue(repo, number).await.ok();
    }
    ensure_issue_comments(store, repo, number).await;
}

async fn ensure_issue_comments(store: &AnvilStore, repo: &str, number: u64) {
    let needs = store.read_state(|s| {
        s.repo(repo)
            .and_then(|r| r.issue_details.get(&number))
            .is_none_or(|d| needs_fetch(&d.comments))
    });
    if needs {
        store.load_issue_comments(repo, number).await.ok();
    }
}

async fn ensure_checks(store: &AnvilStore, repo: &str, sha: &str) {
    if sha.is_empty() {
        return;
    }
    let needs = store.read_state(|s| {
        s.repo(repo)
            .and_then(|r| r.checks.get(sha))
            .is_none_or(needs_fetch)
    });
    if needs {
        store.load_checks(repo, sha).await.ok();
    }
}

pub(super) async fn fetch_search(store: &AnvilStore, repo: Option<&str>, query: &str) {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return;
    }
    let key = SearchKey {
        repo: repo.map(str::to_owned),
        query: trimmed.to_owned(),
        git_ref: None,
        limit: None,
    };
    let needs = store.read_state(|s| s.searches.get(&key).is_none_or(needs_fetch));
    if !needs {
        return;
    }
    if let Some(repo_name) = repo {
        store.search_repo(repo_name, trimmed, None, None).await.ok();
    } else {
        store.search_all(trimmed, None).await.ok();
    }
}

async fn fetch_stats(store: &AnvilStore, repo: &str, git_ref: Option<&str>) {
    let resolved = store
        .read_state(|s| crate::model::controller::stats_ref(s, repo, git_ref).map(str::to_owned));
    let key = resolved.as_deref().unwrap_or("");
    let needs = store.read_state(|s| {
        s.capabilities.supports_stats()
            && s.repo(repo)
                .and_then(|r| r.stats.get(key))
                .is_none_or(needs_fetch)
    });
    if needs
        && store
            .confirm_code(&FetchTarget::Stats {
                repo: repo.to_owned(),
                git_ref: key.to_owned(),
            })
            .await
            == Moved::Yes
    {
        store.load_stats(repo, resolved.as_deref()).await.ok();
    }
    let commit = store.read_state(|s| {
        s.repo(repo)
            .and_then(|r| r.stats.get(key))
            .and_then(|e| e.data.as_ref())
            .map(|r| r.stats.commit.clone())
    });
    if let Some(sha) = commit {
        ensure_checks(store, repo, &sha).await;
    }
}

async fn fetch_settings(store: &AnvilStore, repo: &str) {
    let needs = store.read_state(|s| {
        s.capabilities.supports_protection()
            && s.repo(repo).is_none_or(|r| needs_fetch(&r.protection))
    });
    if needs {
        store.load_protection(repo).await.ok();
    }
}

fn resolve_default_branch(store: &AnvilStore, repo: &str) -> Option<String> {
    store.read_state(|s| {
        s.repos
            .data
            .as_deref()
            .and_then(|list| list.iter().find(|r| r.name == repo))
            .map(|r| r.default_branch.clone())
    })
}
