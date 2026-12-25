use super::{AppState, BoundedCache, FetchTarget, Loadable, RepoState};
use crate::models::CheckRun;

pub(super) struct ShownCode {
    pub(super) version: u64,
    pub(super) tips: Vec<(String, String)>,
    pub(super) runs: Option<Vec<CheckRun>>,
}

fn shown<K: Ord, T>(
    cache: &BoundedCache<K, Loadable<T>>,
    key: &K,
    read: impl FnOnce(&T) -> (Vec<(String, String)>, Option<Vec<CheckRun>>),
) -> Option<ShownCode> {
    let slot = cache.peek(key).filter(|slot| slot.error.is_none())?;
    let (tips, runs) = read(slot.data.as_ref()?);
    Some(ShownCode {
        version: slot.version,
        tips,
        runs,
    })
}

fn tip(git_ref: &str, commit: &str) -> (String, String) {
    (git_ref.to_owned(), commit.to_owned())
}

pub(super) fn repo_of(target: &FetchTarget) -> Option<&str> {
    match target {
        FetchTarget::Tree { repo, .. }
        | FetchTarget::Blob { repo, .. }
        | FetchTarget::Commits { repo, .. }
        | FetchTarget::Compare { repo, .. }
        | FetchTarget::Stats { repo, .. } => Some(repo),
        _ => None,
    }
}

pub(super) fn shown_code(state: &AppState, target: &FetchTarget) -> Option<ShownCode> {
    let r = state.repo(repo_of(target)?)?;
    match target {
        FetchTarget::Tree { key, .. } => {
            shown(&r.trees, key, |t| (vec![tip(&t.git_ref, &t.commit)], None))
        }
        FetchTarget::Blob { key, .. } => {
            shown(&r.blobs, key, |b| (vec![tip(&b.git_ref, &b.commit)], None))
        }
        FetchTarget::Commits { key, .. } => shown(&r.commits, key, |log| {
            (vec![tip(&log.git_ref, &log.commit)], None)
        }),
        FetchTarget::Compare { key, .. } => shown(&r.compares, key, |c| {
            (
                vec![tip(&c.base, &c.base_sha), tip(&c.head, &c.head_sha)],
                None,
            )
        }),
        FetchTarget::Stats { git_ref, .. } => shown(&r.stats, git_ref, |s| {
            (
                vec![tip(&s.git_ref, &s.stats.commit)],
                Some(s.checks.runs.clone()),
            )
        }),
        _ => None,
    }
}

pub(super) fn confirm(state: &mut AppState, target: &FetchTarget, version: u64) -> bool {
    fn slot<K: Ord, T>(cache: &mut BoundedCache<K, Loadable<T>>, key: &K, version: u64) -> bool {
        cache
            .peek_mut(key)
            .is_some_and(|slot| slot.confirm(version))
    }
    let in_repo = |r: &mut RepoState| match target {
        FetchTarget::Tree { key, .. } => slot(&mut r.trees, key, version),
        FetchTarget::Blob { key, .. } => slot(&mut r.blobs, key, version),
        FetchTarget::Commits { key, .. } => slot(&mut r.commits, key, version),
        FetchTarget::Compare { key, .. } => slot(&mut r.compares, key, version),
        FetchTarget::Stats { git_ref, .. } => slot(&mut r.stats, git_ref, version),
        _ => false,
    };
    repo_of(target)
        .and_then(|repo| state.repo_states.get_mut(repo))
        .is_some_and(in_repo)
}

impl<T> Loadable<T> {
    /// Marks the data fresh again without a reload, unless a tick or fetch came after `seen_version`.
    pub fn confirm(&mut self, seen_version: u64) -> bool {
        let same = self.stale && self.version == seen_version && !self.loading;
        if same && self.data.is_some() {
            self.stale = false;
            return true;
        }
        false
    }
}
