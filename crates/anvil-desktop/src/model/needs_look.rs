use std::collections::BTreeMap;

use anvil_client::{AppState, FailingPr, NeedsLook, RepoInfo};

use super::controller::FailingRows;
use super::fmt::filter_matches;
use super::route::Route;

pub(crate) fn needs_look(state: &AppState, shown: FailingRows) -> Option<NeedsLook<'_>> {
    anvil_client::needs_look(
        state.failing_prs.data.as_deref()?,
        shown == FailingRows::All,
    )
}

pub(crate) fn selectable_pulls<'a>(
    state: &'a AppState,
    filter: &str,
    shown: FailingRows,
) -> &'a [FailingPr] {
    if filter.trim().is_empty() {
        needs_look(state, shown).map_or(&[], |look| look.rows)
    } else {
        &[]
    }
}

pub(crate) fn sorted_repos(state: &AppState) -> (Vec<RepoInfo>, BTreeMap<String, i64>) {
    let repos = state.repos.data.as_deref().unwrap_or(&[]);
    let activity = state.repo_activity();
    let mut sorted = repos.to_vec();
    sorted.sort_by(|a, b| {
        activity
            .get(&b.name)
            .copied()
            .unwrap_or(0)
            .cmp(&activity.get(&a.name).copied().unwrap_or(0))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    (sorted, activity)
}

pub(crate) fn repo_page_target(
    state: &AppState,
    query: &str,
    shown: FailingRows,
    idx: usize,
) -> Option<Route> {
    let pulls = selectable_pulls(state, query, shown);
    if let Some(pr) = pulls.get(idx) {
        return Some(pr.route());
    }
    let has_browse = state.capabilities.supports_browse();
    let (repos, _) = sorted_repos(state);
    repos
        .iter()
        .filter(|r| filter_matches(&r.name, query))
        .nth(idx.checked_sub(pulls.len())?)
        .map(|r| Route::repo_home(&r.name, has_browse))
}
