use super::{AppState, Effect, PrDetailState, pr_detail_entry, repo_mut, upsert_comment};
use crate::models::{IssueComment, PullRequest};

pub(super) fn reduce_pr_mutated(
    state: &mut AppState,
    repo: String,
    pr: PullRequest,
    fx: &mut Vec<Effect>,
) -> bool {
    let number = pr.number;
    let repo_state = repo_mut(state, repo.clone());
    pr_detail_entry(repo_state, number).pr.set_fresh(pr);
    repo_state
        .pr_details
        .evict_unpinned(PrDetailState::is_loading);
    repo_state.prs.mark_stale();
    let open_only = repo_state.prs_open_only;
    state.repos.mark_stale();
    state.failing_prs.mark_stale();
    state.mark_events_stale();
    fx.push(Effect::RefreshPrs { repo, open_only });
    fx.push(Effect::RefreshRepos);
    true
}

pub(super) fn reduce_pr_comment_added(
    state: &mut AppState,
    repo: String,
    number: u64,
    comment: IssueComment,
    fx: &mut Vec<Effect>,
) -> bool {
    let repo_state = repo_mut(state, repo.clone());
    let detail = pr_detail_entry(repo_state, number);
    if let Some(list) = detail.comments.data.as_mut() {
        upsert_comment(list, comment);
    }
    detail.comments.mark_stale();
    detail.pr.mark_stale();
    state.mark_events_stale();
    fx.push(Effect::RefreshEvents { repo: Some(repo) });
    true
}

pub(super) fn reduce_pr_head_changed(state: &mut AppState, repo: String, number: u64) -> bool {
    state.failing_prs.mark_stale();
    let repo_state = repo_mut(state, repo);
    repo_state.prs.mark_stale();
    let detail = pr_detail_entry(repo_state, number);
    detail.pr.mark_stale();
    detail.diff_raw.mark_stale();
    detail.comments.mark_stale();
    true
}

pub(super) fn reduce_pr_merged(
    state: &mut AppState,
    repo: String,
    pr: PullRequest,
    fx: &mut Vec<Effect>,
) -> bool {
    let number = pr.number;
    let repo_state = repo_mut(state, repo.clone());
    repo_state.mark_mutable_stale();
    pr_detail_entry(repo_state, number).pr.set_fresh(pr);
    repo_state
        .pr_details
        .evict_unpinned(PrDetailState::is_loading);
    let open_only = repo_state.prs_open_only;
    state.repos.mark_stale();
    state.failing_prs.mark_stale();
    state.mark_events_stale();
    for (key, entry) in state.searches.iter_mut() {
        if key.repo.is_none() || key.repo.as_deref() == Some(repo.as_str()) {
            entry.mark_stale();
        }
    }
    fx.push(Effect::RefreshPrs {
        repo: repo.clone(),
        open_only,
    });
    fx.push(Effect::RefreshRepos);
    fx.push(Effect::RefreshEvents { repo: Some(repo) });
    true
}
