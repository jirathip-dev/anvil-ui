use super::{
    AppState, BoundedCache, FetchTarget, IssueDetailState, Loadable, PrDetailState, RepoState,
    is_loadable_loading,
};

fn cancel_cached<K, T>(cache: &mut BoundedCache<K, Loadable<T>>, key: &K, version: u64) -> bool
where
    K: Ord + Clone,
{
    let cancelled = cache
        .peek_mut(key)
        .is_some_and(|slot| slot.cancel_load(version));
    if cancelled {
        cache.evict_unpinned(is_loadable_loading);
    }
    cancelled
}

fn cancel_repo(state: &mut AppState, repo: &str, f: impl FnOnce(&mut RepoState) -> bool) -> bool {
    state.repo_states.get_mut(repo).is_some_and(f)
}

fn cancel_issue_detail<T>(
    state: &mut AppState,
    repo: &str,
    number: u64,
    version: u64,
    pick: impl FnOnce(&mut IssueDetailState) -> &mut Loadable<T>,
) -> bool {
    cancel_repo(state, repo, |r| {
        let cancelled = r
            .issue_details
            .peek_mut(&number)
            .is_some_and(|d| pick(d).cancel_load(version));
        if cancelled {
            r.issue_details.evict_unpinned(IssueDetailState::is_loading);
        }
        cancelled
    })
}

fn cancel_pr_detail<T>(
    state: &mut AppState,
    repo: &str,
    number: u64,
    version: u64,
    pick: impl FnOnce(&mut PrDetailState) -> &mut Loadable<T>,
) -> bool {
    cancel_repo(state, repo, |r| {
        let cancelled = r
            .pr_details
            .peek_mut(&number)
            .is_some_and(|d| pick(d).cancel_load(version));
        if cancelled {
            r.pr_details.evict_unpinned(PrDetailState::is_loading);
        }
        cancelled
    })
}

pub(super) fn cancel_fetch(state: &mut AppState, target: &FetchTarget, version: u64) -> bool {
    match target {
        FetchTarget::Repos => state.repos.cancel_load(version),
        FetchTarget::FailingPrs => state.failing_prs.cancel_load(version),
        FetchTarget::Events { key } => cancel_cached(&mut state.events, key, version),
        FetchTarget::Search { key } => cancel_cached(&mut state.searches, key, version),
        FetchTarget::Branches { repo } => {
            cancel_repo(state, repo, |r| r.branches.cancel_load(version))
        }
        FetchTarget::Issues { repo, open_only } => cancel_repo(state, repo, |r| {
            r.issues.get_mut(*open_only).cancel_load(version)
        }),
        FetchTarget::IssueDetail { repo, number } => {
            cancel_issue_detail(state, repo, *number, version, |d| &mut d.issue)
        }
        FetchTarget::IssueComments { repo, number } => {
            cancel_issue_detail(state, repo, *number, version, |d| &mut d.comments)
        }
        FetchTarget::Prs { repo, open_only } => cancel_repo(state, repo, |r| {
            r.prs.get_mut(*open_only).cancel_load(version)
        }),
        FetchTarget::PrDetail { repo, number } => {
            cancel_pr_detail(state, repo, *number, version, |d| &mut d.pr)
        }
        FetchTarget::PrDiff { repo, number } => {
            cancel_pr_detail(state, repo, *number, version, |d| &mut d.diff_raw)
        }
        FetchTarget::PrComments { repo, number } => {
            cancel_pr_detail(state, repo, *number, version, |d| &mut d.comments)
        }
        FetchTarget::Checks { repo, sha } => {
            cancel_repo(state, repo, |r| cancel_cached(&mut r.checks, sha, version))
        }
        FetchTarget::Protection { repo } => {
            cancel_repo(state, repo, |r| r.protection.cancel_load(version))
        }
        FetchTarget::Tree { repo, key } => {
            cancel_repo(state, repo, |r| cancel_cached(&mut r.trees, key, version))
        }
        FetchTarget::Blob { repo, key } => {
            cancel_repo(state, repo, |r| cancel_cached(&mut r.blobs, key, version))
        }
        FetchTarget::Commits { repo, key } => {
            cancel_repo(state, repo, |r| cancel_cached(&mut r.commits, key, version))
        }
        FetchTarget::CommitDetail { repo, sha } => cancel_repo(state, repo, |r| {
            cancel_cached(&mut r.commit_details, sha, version)
        }),
        FetchTarget::Compare { repo, key } => cancel_repo(state, repo, |r| {
            cancel_cached(&mut r.compares, key, version)
        }),
        FetchTarget::Stats { repo, git_ref } => cancel_repo(state, repo, |r| {
            cancel_cached(&mut r.stats, git_ref, version)
        }),
    }
}
