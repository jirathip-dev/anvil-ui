//! Deterministic stale-while-revalidate state reducer (`AppState`, `Action`, `Effect`, `reduce`)
//! and async [`AnvilStore`] coordinator shared by native GPUI and `SwiftUI` clients.

mod cache;
mod store;

use std::collections::BTreeMap;

pub use cache::{
    BoundedCache, CommitLogKey, DEFAULT_CACHE_CAP, DEFAULT_PR_DIFF_CACHE_CAP, EventsKey,
    FilteredList, Loadable, PrDiffCache, SearchKey,
};
pub use store::AnvilStore;

use crate::diff::{DiffFile, parse_diff};
use crate::models::{
    Blob, Branch, BranchProtection, Capabilities, CheckRun, CommitDetail, CommitLog, Compare,
    ForgeEvent, GlobalSearch, Issue, IssueComment, PullRequest, RepoInfo, RepoSearch, StatsReport,
    Tree,
};
use crate::sse::{ConnectionState, StreamUpdate};

/// Cached detail state for one issue.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IssueDetailState {
    pub issue: Loadable<Issue>,
    pub comments: Loadable<Vec<IssueComment>>,
}

impl IssueDetailState {
    const fn is_loading(&self) -> bool {
        self.issue.loading || self.comments.loading
    }
}

/// Cached detail state for one pull request, including its parsed unified diff and comments.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PrDetailState {
    pub pr: Loadable<PullRequest>,
    pub diff_raw: Loadable<String>,
    pub diff_files: Vec<DiffFile>,
    pub comments: Loadable<Vec<IssueComment>>,
}

impl PrDetailState {
    const fn is_loading(&self) -> bool {
        self.pr.loading || self.diff_raw.loading || self.comments.loading
    }
}

/// Cached state for one repository, with dynamic browse/detail maps capped at [`DEFAULT_CACHE_CAP`].
#[derive(Debug, Clone, PartialEq)]
pub struct RepoState {
    pub branches: Loadable<Vec<Branch>>,
    pub issues: FilteredList<Issue>,
    pub issues_open_only: bool,
    pub prs: FilteredList<PullRequest>,
    pub prs_open_only: bool,
    pub protection: Loadable<BranchProtection>,
    pub issue_details: BoundedCache<u64, IssueDetailState>,
    pub pr_details: BoundedCache<u64, PrDetailState>,
    pub checks: BoundedCache<String, Loadable<Vec<CheckRun>>>,
    pub trees: BoundedCache<String, Loadable<Tree>>,
    pub blobs: BoundedCache<String, Loadable<Blob>>,
    pub commits: BoundedCache<CommitLogKey, Loadable<CommitLog>>,
    pub commit_details: BoundedCache<String, Loadable<CommitDetail>>,
    pub compares: BoundedCache<String, Loadable<Compare>>,
    pub stats: BoundedCache<String, Loadable<StatsReport>>,
}

impl Default for RepoState {
    fn default() -> Self {
        Self {
            branches: Loadable::default(),
            issues: FilteredList::default(),
            issues_open_only: true,
            prs: FilteredList::default(),
            prs_open_only: true,
            protection: Loadable::default(),
            issue_details: BoundedCache::new(),
            pr_details: BoundedCache::new(),
            checks: BoundedCache::new(),
            trees: BoundedCache::new(),
            blobs: BoundedCache::new(),
            commits: BoundedCache::new(),
            commit_details: BoundedCache::new(),
            compares: BoundedCache::new(),
            stats: BoundedCache::new(),
        }
    }
}

impl RepoState {
    /// Active issue list matching `issues_open_only`.
    #[must_use]
    pub const fn active_issues(&self) -> &Loadable<Vec<Issue>> {
        self.issues.get(self.issues_open_only)
    }

    /// Active PR list matching `prs_open_only`.
    #[must_use]
    pub const fn active_prs(&self) -> &Loadable<Vec<PullRequest>> {
        self.prs.get(self.prs_open_only)
    }

    /// Marks every mutable cached entry inside this repo stale (commit details stay immutable).
    pub fn mark_mutable_stale(&mut self) {
        self.branches.mark_stale();
        self.issues.mark_stale();
        self.prs.mark_stale();
        self.protection.mark_stale();
        for detail in self.issue_details.values_mut() {
            detail.issue.mark_stale();
            detail.comments.mark_stale();
        }
        for detail in self.pr_details.values_mut() {
            detail.pr.mark_stale();
            detail.diff_raw.mark_stale();
            detail.comments.mark_stale();
        }
        for entry in self.checks.values_mut() {
            entry.mark_stale();
        }
        for entry in self.trees.values_mut() {
            entry.mark_stale();
        }
        for entry in self.blobs.values_mut() {
            entry.mark_stale();
        }
        for entry in self.commits.values_mut() {
            entry.mark_stale();
        }
        for entry in self.compares.values_mut() {
            entry.mark_stale();
        }
        for entry in self.stats.values_mut() {
            entry.mark_stale();
        }
    }
}

/// Active code search result (single-repo or global).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchResult {
    Repo(RepoSearch),
    Global(GlobalSearch),
}

/// Complete client-side forge state reduced from HTTP responses, writes, and SSE stream events.
#[derive(Debug, Clone, PartialEq)]
pub struct AppState {
    pub revision: u64,
    pub connection: ConnectionState,
    pub capabilities: Capabilities,
    pub stream_ticks: u64,
    pub has_connected_stream: bool,
    pub selected_repo: Option<String>,
    pub repos: Loadable<Vec<RepoInfo>>,
    pub events: BoundedCache<EventsKey, Loadable<Vec<ForgeEvent>>>,
    pub active_global_events_key: Option<EventsKey>,
    pub repo_states: BTreeMap<String, RepoState>,
    pub searches: BoundedCache<SearchKey, Loadable<SearchResult>>,
    pub active_search_key: Option<SearchKey>,
    pub last_error: Option<String>,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            revision: 0,
            connection: ConnectionState::Off,
            capabilities: Capabilities::default(),
            stream_ticks: 0,
            has_connected_stream: false,
            selected_repo: None,
            repos: Loadable::default(),
            events: BoundedCache::new(),
            active_global_events_key: None,
            repo_states: BTreeMap::new(),
            searches: BoundedCache::new(),
            active_search_key: None,
            last_error: None,
        }
    }
}

impl AppState {
    /// Marks every cached event feed stale.
    pub fn mark_events_stale(&mut self) {
        for entry in self.events.values_mut() {
            entry.mark_stale();
        }
    }

    /// Marks every non-immutable cached entry stale across the entire state tree.
    pub fn mark_all_mutable_stale(&mut self) {
        self.repos.mark_stale();
        self.mark_events_stale();
        for entry in self.searches.values_mut() {
            entry.mark_stale();
        }
        for repo in self.repo_states.values_mut() {
            repo.mark_mutable_stale();
        }
    }

    /// Returns a reference to one repo's cached state if present.
    #[must_use]
    pub fn repo(&self, name: &str) -> Option<&RepoState> {
        self.repo_states.get(name)
    }

    /// Returns the most recently requested global (cross-repo) event feed, if any.
    #[must_use]
    pub fn global_events(&self) -> Option<&Loadable<Vec<ForgeEvent>>> {
        self.active_global_events_key
            .as_ref()
            .and_then(|key| self.events.get(key))
    }

    /// Returns the cached event feed for `(repo, limit)` if present.
    ///
    /// Empty `repo` (`Some("")`) is normalized to `None` to match [`AnvilStore::refresh_events`].
    #[must_use]
    pub fn events_for(
        &self,
        repo: Option<&str>,
        limit: usize,
    ) -> Option<&Loadable<Vec<ForgeEvent>>> {
        let key = EventsKey {
            repo: repo.filter(|r| !r.is_empty()).map(str::to_owned),
            limit,
        };
        self.events.get(&key)
    }

    /// Returns the active (most recently initiated) search slot, if any.
    #[must_use]
    pub fn active_search(&self) -> Option<&Loadable<SearchResult>> {
        self.active_search_key
            .as_ref()
            .and_then(|key| self.searches.get(key))
    }
}

/// Target slice for [`Action::FetchStarted`] and [`Action::FetchCancelled`] transitions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchTarget {
    Repos,
    Events { key: EventsKey },
    Branches { repo: String },
    Issues { repo: String, open_only: bool },
    IssueDetail { repo: String, number: u64 },
    IssueComments { repo: String, number: u64 },
    Prs { repo: String, open_only: bool },
    PrDetail { repo: String, number: u64 },
    PrDiff { repo: String, number: u64 },
    PrComments { repo: String, number: u64 },
    Checks { repo: String, sha: String },
    Protection { repo: String },
    Tree { repo: String, key: String },
    Blob { repo: String, key: String },
    Commits { repo: String, key: CommitLogKey },
    CommitDetail { repo: String, sha: String },
    Compare { repo: String, key: String },
    Stats { repo: String, git_ref: String },
    Search { key: SearchKey },
}

/// Inputs accepted by the pure state reducer [`reduce`].
#[derive(Debug, Clone)]
pub enum Action {
    ConnectionChanged(ConnectionState),
    CapabilitiesDetected(Capabilities),
    StreamUpdateReceived(StreamUpdate),
    SelectRepo(Option<String>),
    SetIssuesFilter {
        repo: String,
        open_only: bool,
    },
    SetPrsFilter {
        repo: String,
        open_only: bool,
    },
    FetchStarted {
        target: FetchTarget,
    },
    FetchCancelled {
        target: FetchTarget,
        version: u64,
    },
    ReposLoaded {
        version: u64,
        result: Result<Vec<RepoInfo>, String>,
    },
    EventsLoaded {
        key: EventsKey,
        version: u64,
        result: Result<Vec<ForgeEvent>, String>,
    },
    BranchesLoaded {
        repo: String,
        version: u64,
        result: Result<Vec<Branch>, String>,
    },
    IssuesLoaded {
        repo: String,
        open_only: bool,
        version: u64,
        result: Result<Vec<Issue>, String>,
    },
    IssueDetailLoaded {
        repo: String,
        number: u64,
        version: u64,
        result: Result<Issue, String>,
    },
    IssueCommentsLoaded {
        repo: String,
        number: u64,
        version: u64,
        result: Result<Vec<IssueComment>, String>,
    },
    PrsLoaded {
        repo: String,
        open_only: bool,
        version: u64,
        result: Result<Vec<PullRequest>, String>,
    },
    PrDetailLoaded {
        repo: String,
        number: u64,
        version: u64,
        result: Result<PullRequest, String>,
    },
    PrDiffLoaded {
        repo: String,
        number: u64,
        version: u64,
        result: Result<String, String>,
    },
    PrCommentsLoaded {
        repo: String,
        number: u64,
        version: u64,
        result: Result<Vec<IssueComment>, String>,
    },
    ChecksLoaded {
        repo: String,
        sha: String,
        version: u64,
        result: Result<Vec<CheckRun>, String>,
    },
    ProtectionLoaded {
        repo: String,
        version: u64,
        result: Result<BranchProtection, String>,
    },
    TreeLoaded {
        repo: String,
        key: String,
        version: u64,
        result: Result<Tree, String>,
    },
    BlobLoaded {
        repo: String,
        key: String,
        version: u64,
        result: Result<Blob, String>,
    },
    CommitsLoaded {
        repo: String,
        key: CommitLogKey,
        version: u64,
        result: Result<CommitLog, String>,
    },
    CommitDetailLoaded {
        repo: String,
        sha: String,
        version: u64,
        result: Result<CommitDetail, String>,
    },
    CompareLoaded {
        repo: String,
        key: String,
        version: u64,
        result: Result<Compare, String>,
    },
    StatsLoaded {
        repo: String,
        git_ref: String,
        version: u64,
        result: Result<StatsReport, String>,
    },
    SearchLoaded {
        key: SearchKey,
        version: u64,
        result: Result<SearchResult, String>,
    },
    IssueMutated {
        repo: String,
        issue: Issue,
    },
    IssueCommentAdded {
        repo: String,
        number: u64,
        comment: IssueComment,
    },
    PrMutated {
        repo: String,
        pr: PullRequest,
    },
    PrCommentAdded {
        repo: String,
        number: u64,
        comment: IssueComment,
    },
    PrMerged {
        repo: String,
        pr: PullRequest,
    },
    ProtectionUpdated {
        repo: String,
        protection: BranchProtection,
    },
    MirrorPushed {
        repo: String,
        branch: String,
        sha: String,
    },
    ErrorRaised(String),
    ClearError,
}

/// Advisory follow-up refresh hints returned by [`reduce`] and [`AnvilStore::dispatch`].
///
/// [`AnvilStore`]'s high-level async mutation and stream methods (and `anvil-ffi`) intentionally do
/// **not** auto-execute these effects in the background — they mark affected cached entries stale,
/// bump [`AppState::revision`], and notify subscribers so the host shell (GPUI / `SwiftUI`) decides
/// which active views to refetch. Shells driving [`reduce`] or [`AnvilStore::dispatch`] directly
/// can inspect the returned `Vec<Effect>` to schedule targeted reloads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    RefreshActive,
    RefreshRepos,
    RefreshEvents { repo: Option<String> },
    RefreshIssues { repo: String, open_only: bool },
    RefreshPrs { repo: String, open_only: bool },
}

/// Pure deterministic state transition function.
///
/// Only bumps [`AppState::revision`] when the action actually mutates state (no-op actions such as
/// rejected late replies, unknown SSE events, or redundant cancels leave `revision` unchanged).
pub fn reduce(state: &mut AppState, action: Action) -> Vec<Effect> {
    let mut effects = Vec::new();
    if apply_action(state, action, &mut effects) {
        state.revision = state.revision.saturating_add(1);
    }
    effects
}

fn apply_action(s: &mut AppState, action: Action, fx: &mut Vec<Effect>) -> bool {
    match action {
        Action::ConnectionChanged(next) => replace_if_changed(&mut s.connection, next),
        Action::CapabilitiesDetected(caps) => replace_if_changed(&mut s.capabilities, caps),
        Action::StreamUpdateReceived(u) => reduce_stream_update(s, &u, fx),
        Action::SelectRepo(repo) => replace_if_changed(&mut s.selected_repo, repo),
        Action::SetIssuesFilter { repo, open_only } => set_issues_filter(s, repo, open_only, fx),
        Action::SetPrsFilter { repo, open_only } => set_prs_filter(s, repo, open_only, fx),
        Action::FetchStarted { target } => begin_fetch(s, &target) > 0,
        Action::FetchCancelled { target, version } => cancel_fetch(s, &target, version),
        Action::ErrorRaised(msg) => replace_if_changed(&mut s.last_error, Some(msg)),
        Action::ClearError => s.last_error.take().is_some(),
        other => apply_core_load(s, other, fx),
    }
}

fn apply_core_load(s: &mut AppState, action: Action, fx: &mut Vec<Effect>) -> bool {
    match action {
        Action::ReposLoaded { version, result } => {
            load_slot(s, |st| &mut st.repos, version, result)
        }
        Action::EventsLoaded {
            key,
            version,
            result,
        } => apply_events_load(s, key, version, result),
        Action::BranchesLoaded {
            repo,
            version,
            result,
        } => load_slot(s, |st| &mut repo_mut(st, repo).branches, version, result),
        Action::IssuesLoaded {
            repo,
            open_only,
            version,
            result,
        } => load_slot(
            s,
            |st| repo_mut(st, repo).issues.get_mut(open_only),
            version,
            result,
        ),
        Action::IssueDetailLoaded {
            repo,
            number,
            version,
            result,
        } => apply_issue_detail_slot(s, &repo, number, version, result, |d| &mut d.issue),
        Action::IssueCommentsLoaded {
            repo,
            number,
            version,
            result,
        } => apply_issue_detail_slot(s, &repo, number, version, result, |d| &mut d.comments),
        other => apply_pr_load(s, other, fx),
    }
}

fn apply_pr_load(s: &mut AppState, action: Action, fx: &mut Vec<Effect>) -> bool {
    match action {
        Action::PrsLoaded {
            repo,
            open_only,
            version,
            result,
        } => load_slot(
            s,
            |st| repo_mut(st, repo).prs.get_mut(open_only),
            version,
            result,
        ),
        Action::PrDetailLoaded {
            repo,
            number,
            version,
            result,
        } => apply_pr_detail_slot(s, &repo, number, version, result, |d| &mut d.pr),
        Action::PrDiffLoaded {
            repo,
            number,
            version,
            result,
        } => apply_pr_diff_load(s, &repo, number, version, result),
        Action::PrCommentsLoaded {
            repo,
            number,
            version,
            result,
        } => apply_pr_detail_slot(s, &repo, number, version, result, |d| &mut d.comments),
        Action::ChecksLoaded {
            repo,
            sha,
            version,
            result,
        } => load_repo_cache(s, &repo, &sha, version, result, |r| &mut r.checks),
        Action::ProtectionLoaded {
            repo,
            version,
            result,
        } => load_slot(s, |st| &mut repo_mut(st, repo).protection, version, result),
        other => apply_browse_load(s, other, fx),
    }
}

fn apply_browse_load(s: &mut AppState, action: Action, fx: &mut Vec<Effect>) -> bool {
    match action {
        Action::TreeLoaded {
            repo,
            key,
            version,
            result,
        } => load_repo_cache(s, &repo, &key, version, result, |r| &mut r.trees),
        Action::BlobLoaded {
            repo,
            key,
            version,
            result,
        } => load_repo_cache(s, &repo, &key, version, result, |r| &mut r.blobs),
        Action::CommitsLoaded {
            repo,
            key,
            version,
            result,
        } => load_repo_cache(s, &repo, &key, version, result, |r| &mut r.commits),
        Action::CommitDetailLoaded {
            repo,
            sha,
            version,
            result,
        } => load_repo_cache(s, &repo, &sha, version, result, |r| &mut r.commit_details),
        Action::CompareLoaded {
            repo,
            key,
            version,
            result,
        } => load_repo_cache(s, &repo, &key, version, result, |r| &mut r.compares),
        Action::StatsLoaded {
            repo,
            git_ref,
            version,
            result,
        } => load_repo_cache(s, &repo, &git_ref, version, result, |r| &mut r.stats),
        Action::SearchLoaded {
            key,
            version,
            result,
        } => apply_search_load(s, key, version, result),
        other => apply_mutation(s, other, fx),
    }
}

fn apply_mutation(s: &mut AppState, action: Action, fx: &mut Vec<Effect>) -> bool {
    match action {
        Action::IssueMutated { repo, issue } => reduce_issue_mutated(s, repo, issue, fx),
        Action::IssueCommentAdded {
            repo,
            number,
            comment,
        } => reduce_issue_comment_added(s, repo, number, comment, fx),
        Action::PrMutated { repo, pr } => reduce_pr_mutated(s, repo, pr, fx),
        Action::PrCommentAdded {
            repo,
            number,
            comment,
        } => reduce_pr_comment_added(s, repo, number, comment, fx),
        Action::PrMerged { repo, pr } => reduce_pr_merged(s, repo, pr, fx),
        Action::ProtectionUpdated { repo, protection } => {
            reduce_protection_updated(s, repo, protection, fx)
        }
        Action::MirrorPushed { repo, .. } => {
            s.mark_events_stale();
            fx.push(Effect::RefreshEvents { repo: Some(repo) });
            true
        }
        _ => false,
    }
}

fn replace_if_changed<T: PartialEq>(slot: &mut T, next: T) -> bool {
    if *slot == next {
        return false;
    }
    *slot = next;
    true
}

fn set_issues_filter(
    state: &mut AppState,
    repo: String,
    open_only: bool,
    fx: &mut Vec<Effect>,
) -> bool {
    let entry = state.repo_states.entry(repo.clone()).or_default();
    entry.issues_open_only = open_only;
    entry.issues.get_mut(open_only).mark_stale();
    fx.push(Effect::RefreshIssues { repo, open_only });
    true
}

fn set_prs_filter(
    state: &mut AppState,
    repo: String,
    open_only: bool,
    fx: &mut Vec<Effect>,
) -> bool {
    let entry = state.repo_states.entry(repo.clone()).or_default();
    entry.prs_open_only = open_only;
    entry.prs.get_mut(open_only).mark_stale();
    fx.push(Effect::RefreshPrs { repo, open_only });
    true
}

fn reduce_protection_updated(
    state: &mut AppState,
    repo: String,
    protection: BranchProtection,
    fx: &mut Vec<Effect>,
) -> bool {
    repo_mut(state, repo.clone())
        .protection
        .set_fresh(protection);
    state.mark_events_stale();
    fx.push(Effect::RefreshEvents { repo: Some(repo) });
    true
}

fn reduce_stream_update(state: &mut AppState, update: &StreamUpdate, fx: &mut Vec<Effect>) -> bool {
    match update {
        StreamUpdate::Init => {
            // First `init` on startup does not force an invalidation; a reconnect `init` does
            // because ticks may have been missed while disconnected (matches docs/architecture.md §5).
            if state.has_connected_stream {
                state.mark_all_mutable_stale();
                fx.push(Effect::RefreshActive);
            } else {
                state.has_connected_stream = true;
            }
            true
        }
        StreamUpdate::Tick => {
            state.has_connected_stream = true;
            state.stream_ticks = state.stream_ticks.saturating_add(1);
            state.mark_all_mutable_stale();
            fx.push(Effect::RefreshActive);
            true
        }
        StreamUpdate::Unknown { .. } => false,
    }
}

const fn is_loadable_loading<T>(slot: &Loadable<T>) -> bool {
    slot.loading
}

fn load_slot<T>(
    state: &mut AppState,
    slot: impl FnOnce(&mut AppState) -> &mut Loadable<T>,
    version: u64,
    result: Result<T, String>,
) -> bool {
    let err_msg = result.as_ref().err().cloned();
    let applied = slot(state).apply_result(version, result);
    if applied && let Some(err) = err_msg {
        state.last_error = Some(err);
    }
    applied
}

fn load_repo_cache<K, T>(
    state: &mut AppState,
    repo: &str,
    key: &K,
    version: u64,
    result: Result<T, String>,
    pick: impl FnOnce(&mut RepoState) -> &mut BoundedCache<K, Loadable<T>>,
) -> bool
where
    K: Ord + Clone,
{
    apply_cached_load(
        state,
        |s| s.repo_states.get_mut(repo).map(pick),
        key,
        version,
        result,
        true,
    )
}

fn apply_cached_load<K, T>(
    state: &mut AppState,
    cache_mut: impl FnOnce(&mut AppState) -> Option<&mut BoundedCache<K, Loadable<T>>>,
    key: &K,
    version: u64,
    result: Result<T, String>,
    record_error: bool,
) -> bool
where
    K: Ord + Clone,
{
    let err_msg = result.as_ref().err().cloned();
    let Some(cache) = cache_mut(state) else {
        return false;
    };
    let Some(slot) = cache.peek_mut(key) else {
        return false;
    };
    if !slot.apply_result(version, result) {
        return false;
    }
    cache.touch(key);
    cache.evict_unpinned(is_loadable_loading);
    if record_error && let Some(err) = err_msg {
        state.last_error = Some(err);
    }
    true
}

fn apply_events_load(
    state: &mut AppState,
    key: EventsKey,
    version: u64,
    result: Result<Vec<ForgeEvent>, String>,
) -> bool {
    let applied = apply_cached_load(state, |s| Some(&mut s.events), &key, version, result, true);
    if applied && key.repo.is_none() && state.active_global_events_key.is_none() {
        state.active_global_events_key = Some(key);
    }
    applied
}

fn apply_search_load(
    state: &mut AppState,
    key: SearchKey,
    version: u64,
    result: Result<SearchResult, String>,
) -> bool {
    let is_active =
        state.active_search_key.is_none() || state.active_search_key.as_ref() == Some(&key);
    let applied = apply_cached_load(
        state,
        |s| Some(&mut s.searches),
        &key,
        version,
        result,
        is_active,
    );
    if applied && state.active_search_key.is_none() {
        state.active_search_key = Some(key);
    }
    applied
}

fn repo_mut(state: &mut AppState, repo: String) -> &mut RepoState {
    state.repo_states.entry(repo).or_default()
}

fn issue_detail_entry(repo_state: &mut RepoState, number: u64) -> &mut IssueDetailState {
    repo_state.issue_details.get_or_insert_with(
        number,
        IssueDetailState::default,
        IssueDetailState::is_loading,
    )
}

fn pr_detail_entry(repo_state: &mut RepoState, number: u64) -> &mut PrDetailState {
    repo_state.pr_details.get_or_insert_with(
        number,
        PrDetailState::default,
        PrDetailState::is_loading,
    )
}

fn apply_issue_detail_slot<T>(
    state: &mut AppState,
    repo: &str,
    number: u64,
    version: u64,
    result: Result<T, String>,
    pick: impl FnOnce(&mut IssueDetailState) -> &mut Loadable<T>,
) -> bool {
    let err_msg = result.as_ref().err().cloned();
    let Some(repo_state) = state.repo_states.get_mut(repo) else {
        return false;
    };
    let Some(detail) = repo_state.issue_details.peek_mut(&number) else {
        return false;
    };
    if !pick(detail).apply_result(version, result) {
        return false;
    }
    repo_state.issue_details.touch(&number);
    repo_state
        .issue_details
        .evict_unpinned(IssueDetailState::is_loading);
    if let Some(err) = err_msg {
        state.last_error = Some(err);
    }
    true
}

fn apply_pr_detail_slot<T>(
    state: &mut AppState,
    repo: &str,
    number: u64,
    version: u64,
    result: Result<T, String>,
    pick: impl FnOnce(&mut PrDetailState) -> &mut Loadable<T>,
) -> bool {
    let err_msg = result.as_ref().err().cloned();
    let Some(repo_state) = state.repo_states.get_mut(repo) else {
        return false;
    };
    let Some(detail) = repo_state.pr_details.peek_mut(&number) else {
        return false;
    };
    if !pick(detail).apply_result(version, result) {
        return false;
    }
    repo_state.pr_details.touch(&number);
    repo_state
        .pr_details
        .evict_unpinned(PrDetailState::is_loading);
    if let Some(err) = err_msg {
        state.last_error = Some(err);
    }
    true
}

fn apply_pr_diff_load(
    state: &mut AppState,
    repo: &str,
    number: u64,
    version: u64,
    result: Result<String, String>,
) -> bool {
    let is_ok = result.is_ok();
    let err_msg = result.as_ref().err().cloned();
    let Some(repo_state) = state.repo_states.get_mut(repo) else {
        return false;
    };
    let Some(detail) = repo_state.pr_details.peek_mut(&number) else {
        return false;
    };
    if !detail.diff_raw.apply_result(version, result) {
        return false;
    }
    if is_ok && let Some(raw) = detail.diff_raw.data.as_deref() {
        detail.diff_files = parse_diff(raw);
    }
    repo_state.pr_details.touch(&number);
    repo_state
        .pr_details
        .evict_unpinned(PrDetailState::is_loading);
    if let Some(err) = err_msg {
        state.last_error = Some(err);
    }
    true
}

fn upsert_comment(list: &mut Vec<IssueComment>, comment: IssueComment) {
    if let Some(existing) = list.iter_mut().find(|c| c.id == comment.id) {
        *existing = comment;
    } else {
        list.push(comment);
    }
}

fn reduce_issue_mutated(
    state: &mut AppState,
    repo: String,
    issue: Issue,
    fx: &mut Vec<Effect>,
) -> bool {
    let number = issue.number;
    let repo_state = repo_mut(state, repo.clone());
    issue_detail_entry(repo_state, number)
        .issue
        .set_fresh(issue);
    repo_state
        .issue_details
        .evict_unpinned(IssueDetailState::is_loading);
    repo_state.issues.mark_stale();
    let open_only = repo_state.issues_open_only;
    state.repos.mark_stale();
    state.mark_events_stale();
    fx.push(Effect::RefreshIssues { repo, open_only });
    fx.push(Effect::RefreshRepos);
    true
}

fn reduce_issue_comment_added(
    state: &mut AppState,
    repo: String,
    number: u64,
    comment: IssueComment,
    fx: &mut Vec<Effect>,
) -> bool {
    let repo_state = repo_mut(state, repo.clone());
    let detail = issue_detail_entry(repo_state, number);
    if let Some(list) = detail.comments.data.as_mut() {
        upsert_comment(list, comment);
    }
    detail.comments.mark_stale();
    detail.issue.mark_stale();
    state.mark_events_stale();
    fx.push(Effect::RefreshEvents { repo: Some(repo) });
    true
}

fn reduce_pr_mutated(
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
    state.mark_events_stale();
    fx.push(Effect::RefreshPrs { repo, open_only });
    fx.push(Effect::RefreshRepos);
    true
}

fn reduce_pr_comment_added(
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

fn reduce_pr_merged(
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

fn begin_cached_load<K, T>(
    cache: &mut BoundedCache<K, Loadable<T>>,
    key: K,
    create: impl FnOnce() -> Loadable<T>,
) -> u64
where
    K: Ord + Clone,
{
    let current = cache.peek(&key).map_or(0, |s| s.version);
    let version = cache.next_version(current);
    cache
        .get_or_insert_with(key, create, is_loadable_loading)
        .begin_load_with(version)
}

fn begin_events_load(state: &mut AppState, key: &EventsKey) -> u64 {
    if key.repo.is_none() {
        state.active_global_events_key = Some(key.clone());
    }
    begin_cached_load(&mut state.events, key.clone(), Loadable::default)
}

fn begin_search_load(state: &mut AppState, key: &SearchKey) -> u64 {
    state.active_search_key = Some(key.clone());
    begin_cached_load(&mut state.searches, key.clone(), Loadable::default)
}

fn begin_repo_default<K, T>(
    state: &mut AppState,
    repo: &str,
    key: &K,
    pick: impl FnOnce(&mut RepoState) -> &mut BoundedCache<K, Loadable<T>>,
) -> u64
where
    K: Ord + Clone,
{
    begin_cached_load(
        pick(repo_mut(state, repo.to_owned())),
        key.clone(),
        Loadable::default,
    )
}

fn begin_commit_detail(state: &mut AppState, repo: &str, sha: &str) -> u64 {
    let cache = &mut repo_mut(state, repo.to_owned()).commit_details;
    begin_cached_load(cache, sha.to_owned(), Loadable::immutable)
}

fn begin_issue_slot(state: &mut AppState, repo: &str, number: u64, is_issue: bool) -> u64 {
    let repo_state = repo_mut(state, repo.to_owned());
    let current = repo_state.issue_details.peek(&number).map_or(0, |d| {
        if is_issue {
            d.issue.version
        } else {
            d.comments.version
        }
    });
    let version = repo_state.issue_details.next_version(current);
    let entry = issue_detail_entry(repo_state, number);
    if is_issue {
        entry.issue.begin_load_with(version)
    } else {
        entry.comments.begin_load_with(version)
    }
}

#[derive(Clone, Copy)]
enum PrSlot {
    Pr,
    Diff,
    Comments,
}

fn begin_pr_slot(state: &mut AppState, repo: &str, number: u64, slot: PrSlot) -> u64 {
    let repo_state = repo_mut(state, repo.to_owned());
    let current = repo_state
        .pr_details
        .peek(&number)
        .map_or(0, |d| match slot {
            PrSlot::Pr => d.pr.version,
            PrSlot::Diff => d.diff_raw.version,
            PrSlot::Comments => d.comments.version,
        });
    let version = repo_state.pr_details.next_version(current);
    let entry = pr_detail_entry(repo_state, number);
    match slot {
        PrSlot::Pr => entry.pr.begin_load_with(version),
        PrSlot::Diff => entry.diff_raw.begin_load_with(version),
        PrSlot::Comments => entry.comments.begin_load_with(version),
    }
}

pub(crate) fn begin_fetch(s: &mut AppState, target: &FetchTarget) -> u64 {
    use FetchTarget as F;
    match target {
        F::Repos => s.repos.begin_load(),
        F::Events { key } => begin_events_load(s, key),
        F::Search { key } => begin_search_load(s, key),
        F::Branches { repo } => repo_mut(s, repo.clone()).branches.begin_load(),
        F::Issues { repo, open_only } => repo_mut(s, repo.clone())
            .issues
            .get_mut(*open_only)
            .begin_load(),
        F::IssueDetail { repo, number } => begin_issue_slot(s, repo, *number, true),
        F::IssueComments { repo, number } => begin_issue_slot(s, repo, *number, false),
        F::Prs { repo, open_only } => repo_mut(s, repo.clone())
            .prs
            .get_mut(*open_only)
            .begin_load(),
        F::PrDetail { repo, number } => begin_pr_slot(s, repo, *number, PrSlot::Pr),
        F::PrDiff { repo, number } => begin_pr_slot(s, repo, *number, PrSlot::Diff),
        F::PrComments { repo, number } => begin_pr_slot(s, repo, *number, PrSlot::Comments),
        F::Checks { repo, sha } => begin_repo_default(s, repo, sha, |r| &mut r.checks),
        F::Protection { repo } => repo_mut(s, repo.clone()).protection.begin_load(),
        F::Tree { repo, key } => begin_repo_default(s, repo, key, |r| &mut r.trees),
        F::Blob { repo, key } => begin_repo_default(s, repo, key, |r| &mut r.blobs),
        F::Commits { repo, key } => begin_repo_default(s, repo, key, |r| &mut r.commits),
        F::CommitDetail { repo, sha } => begin_commit_detail(s, repo, sha),
        F::Compare { repo, key } => begin_repo_default(s, repo, key, |r| &mut r.compares),
        F::Stats { repo, git_ref } => begin_repo_default(s, repo, git_ref, |r| &mut r.stats),
    }
}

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

fn cancel_fetch(state: &mut AppState, target: &FetchTarget, version: u64) -> bool {
    match target {
        FetchTarget::Repos => state.repos.cancel_load(version),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{CommitSummary, DiffStats};

    #[test]
    fn stale_while_revalidate_keeps_entry_stale_when_tick_bumps_version_mid_flight() {
        let mut state = AppState::default();
        let started_version = begin_fetch(&mut state, &FetchTarget::Repos);
        assert!(state.repos.loading);

        let effects = reduce(&mut state, Action::StreamUpdateReceived(StreamUpdate::Tick));
        assert_eq!(effects, vec![Effect::RefreshActive]);
        assert_eq!(state.stream_ticks, 1);

        let _ = reduce(
            &mut state,
            Action::ReposLoaded {
                version: started_version,
                result: Ok(vec![RepoInfo {
                    name: "anvil".into(),
                    path: "/forge/anvil.git".into(),
                    default_branch: "main".into(),
                    branches: vec!["main".into()],
                    open_issues: 1,
                    open_prs: 0,
                }]),
            },
        );
        assert!(!state.repos.loading);
        assert_eq!(state.repos.data.as_ref().map(Vec::len), Some(1));
        assert!(state.repos.stale);
    }

    #[test]
    fn reconnect_init_marks_mutable_state_stale_but_keeps_immutable_commits_fresh() {
        let mut state = AppState::default();
        assert_eq!(
            reduce(&mut state, Action::StreamUpdateReceived(StreamUpdate::Init)),
            Vec::new()
        );

        let commit = CommitDetail {
            commit: CommitSummary {
                sha: "deadbeef".into(),
                short_sha: "deadbee".into(),
                parents: Vec::new(),
                author_name: "a".into(),
                author_email: "a@b".into(),
                author_time: 1,
                committer_name: "a".into(),
                committer_email: "a@b".into(),
                committer_time: 1,
                summary: "init".into(),
                body: String::new(),
            },
            files: Vec::new(),
            stats: DiffStats::default(),
            diff: String::new(),
            diff_truncated: false,
        };
        let v_commit = begin_fetch(
            &mut state,
            &FetchTarget::CommitDetail {
                repo: "demo".into(),
                sha: "deadbeef".into(),
            },
        );
        let _ = reduce(
            &mut state,
            Action::CommitDetailLoaded {
                repo: "demo".into(),
                sha: "deadbeef".into(),
                version: v_commit,
                result: Ok(commit),
            },
        );
        let v_repos = begin_fetch(&mut state, &FetchTarget::Repos);
        let _ = reduce(
            &mut state,
            Action::ReposLoaded {
                version: v_repos,
                result: Ok(Vec::new()),
            },
        );
        assert!(!state.repos.stale);

        let effects = reduce(&mut state, Action::StreamUpdateReceived(StreamUpdate::Init));
        assert_eq!(effects, vec![Effect::RefreshActive]);
        assert!(state.repos.stale);
        let stored = state
            .repo("demo")
            .and_then(|r| r.commit_details.get("deadbeef"));
        assert!(stored.is_some_and(|c| !c.stale && c.immutable));
    }

    #[test]
    fn pr_diff_loaded_parses_unified_diff_automatically() {
        let mut state = AppState::default();
        let ver = begin_fetch(
            &mut state,
            &FetchTarget::PrDiff {
                repo: "demo".into(),
                number: 7,
            },
        );
        let raw = "diff --git a/a.txt b/a.txt\n--- a/a.txt\n+++ b/a.txt\n@@ -1 +1 @@\n-old\n+new\n";
        let _ = reduce(
            &mut state,
            Action::PrDiffLoaded {
                repo: "demo".into(),
                number: 7,
                version: ver,
                result: Ok(raw.into()),
            },
        );
        let detail = state.repo("demo").and_then(|r| r.pr_details.get(&7));
        assert_eq!(detail.map(|d| d.diff_files.len()), Some(1));
        assert_eq!(
            detail
                .and_then(|d| d.diff_files.first())
                .map(|f| (f.additions, f.deletions)),
            Some((1, 1))
        );
    }

    #[test]
    fn fetch_cancelled_clears_loading_and_rejects_superseded_error() {
        let mut state = AppState::default();
        let v1 = begin_fetch(&mut state, &FetchTarget::Repos);
        assert!(state.repos.loading);

        let _ = reduce(
            &mut state,
            Action::FetchCancelled {
                target: FetchTarget::Repos,
                version: v1,
            },
        );
        assert!(!state.repos.loading);

        // Overlapping fetches: v2 superseded by v3; late v2 error must not set last_error.
        let v2 = begin_fetch(&mut state, &FetchTarget::Repos);
        let v3 = begin_fetch(&mut state, &FetchTarget::Repos);
        let _ = reduce(
            &mut state,
            Action::ReposLoaded {
                version: v3,
                result: Ok(Vec::new()),
            },
        );
        let _ = reduce(
            &mut state,
            Action::ReposLoaded {
                version: v2,
                result: Err("stale failure".into()),
            },
        );
        assert_eq!(state.last_error, None);
        assert!(!state.repos.stale);
    }

    fn test_blob(name: &str, content: &str) -> Blob {
        Blob {
            git_ref: "main".into(),
            commit: "abc".into(),
            path: name.into(),
            name: name.into(),
            sha: "def".into(),
            size: 1,
            binary: false,
            too_large: false,
            lines: Some(1),
            content: Some(content.into()),
        }
    }

    fn start_blob(state: &mut AppState, key: &str) -> u64 {
        begin_fetch(
            state,
            &FetchTarget::Blob {
                repo: "demo".into(),
                key: key.into(),
            },
        )
    }

    fn finish_blob(state: &mut AppState, key: &str, version: u64, content: &str) {
        let _ = reduce(
            state,
            Action::BlobLoaded {
                repo: "demo".into(),
                key: key.into(),
                version,
                result: Ok(test_blob(key, content)),
            },
        );
    }

    #[test]
    fn repo_blob_cache_enforces_default_cap_of_200() {
        let mut state = AppState::default();
        for i in 0..225usize {
            let key = format!("main/file-{i}.rs");
            let v = start_blob(&mut state, &key);
            finish_blob(&mut state, &key, v, "x");
        }
        let repo = state.repo("demo");
        assert_eq!(repo.map(|r| r.blobs.len()), Some(DEFAULT_CACHE_CAP));
        assert!(repo.is_some_and(|r| !r.blobs.contains_key("main/file-0.rs")));
        assert!(repo.is_some_and(|r| r.blobs.contains_key("main/file-224.rs")));
    }

    fn state_with_evicted_key_k() -> (AppState, u64) {
        let mut state = AppState::default();
        let old_v1 = start_blob(&mut state, "K");
        let v2 = start_blob(&mut state, "K");
        finish_blob(&mut state, "K", v2, "v2");

        for i in 0..DEFAULT_CACHE_CAP {
            let key = format!("o{i}");
            let v = start_blob(&mut state, &key);
            finish_blob(&mut state, &key, v, "x");
        }
        assert!(
            state
                .repo("demo")
                .is_some_and(|r| !r.blobs.contains_key("K"))
        );
        (state, old_v1)
    }

    #[test]
    fn evicted_key_reopened_rejects_ancient_in_flight_reply() {
        let (mut state, old_v1) = state_with_evicted_key_k();

        let new_v = start_blob(&mut state, "K");
        assert!(new_v > old_v1);
        finish_blob(&mut state, "K", new_v, "fresh");
        finish_blob(&mut state, "K", old_v1, "ANCIENT");

        let content = state
            .repo("demo")
            .and_then(|r| r.blobs.get("K"))
            .and_then(|e| e.data.as_ref())
            .and_then(|b| b.content.as_deref());
        assert_eq!(content, Some("fresh"));
    }

    #[test]
    fn late_superseded_reply_for_evicted_key_drops_without_inserting_phantom() {
        let (mut state, v1) = state_with_evicted_key_k();
        assert!(
            state
                .repo("demo")
                .is_some_and(|r| r.blobs.contains_key("o0"))
        );

        finish_blob(&mut state, "K", v1, "late");

        let repo = state.repo("demo");
        assert!(repo.is_some_and(|r| !r.blobs.contains_key("K")));
        assert!(repo.is_some_and(|r| r.blobs.contains_key("o0")));
        assert_eq!(repo.map(|r| r.blobs.len()), Some(DEFAULT_CACHE_CAP));
    }

    #[test]
    fn reading_cached_blob_marks_it_recent_and_avoids_eviction() {
        let mut state = AppState::default();
        let v0 = start_blob(&mut state, "on-screen");
        finish_blob(&mut state, "on-screen", v0, "visible");

        for i in 0..DEFAULT_CACHE_CAP {
            if i == DEFAULT_CACHE_CAP - 1 {
                // Reading via immutable `get` refreshes recency before the cap overflows.
                assert!(
                    state
                        .repo("demo")
                        .and_then(|r| r.blobs.get("on-screen"))
                        .is_some()
                );
            }
            let key = format!("other-{i}");
            let v = start_blob(&mut state, &key);
            finish_blob(&mut state, &key, v, "x");
        }
        let repo = state.repo("demo");
        assert!(repo.is_some_and(|r| r.blobs.contains_key("on-screen")));
        assert!(repo.is_some_and(|r| !r.blobs.contains_key("other-0")));
    }

    #[test]
    fn events_for_normalizes_empty_repo_to_global_scope() {
        let mut state = AppState::default();
        let key = EventsKey {
            repo: None,
            limit: 50,
        };
        let v = begin_fetch(&mut state, &FetchTarget::Events { key: key.clone() });
        let _ = reduce(
            &mut state,
            Action::EventsLoaded {
                key,
                version: v,
                result: Ok(Vec::new()),
            },
        );
        assert!(state.events_for(None, 50).is_some());
        assert!(state.events_for(Some(""), 50).is_some());
    }

    fn test_comment(id: i64, number: u64, body: &str) -> IssueComment {
        IssueComment {
            id,
            repo: "demo".into(),
            number,
            author: "alice".into(),
            body: body.into(),
            created_at: 10,
            file_path: None,
            line: None,
            side: None,
        }
    }

    #[test]
    fn optimistic_issue_comment_added_deduplicates_by_id() {
        let mut state = AppState::default();
        let v_issue = begin_fetch(
            &mut state,
            &FetchTarget::IssueComments {
                repo: "demo".into(),
                number: 4,
            },
        );
        let _ = reduce(
            &mut state,
            Action::IssueCommentsLoaded {
                repo: "demo".into(),
                number: 4,
                version: v_issue,
                result: Ok(vec![test_comment(10, 4, "first")]),
            },
        );
        let _ = reduce(
            &mut state,
            Action::IssueCommentAdded {
                repo: "demo".into(),
                number: 4,
                comment: test_comment(10, 4, "first-updated"),
            },
        );
        let _ = reduce(
            &mut state,
            Action::IssueCommentAdded {
                repo: "demo".into(),
                number: 4,
                comment: test_comment(11, 4, "second"),
            },
        );
        let issue_bodies: Option<Vec<&str>> = state
            .repo("demo")
            .and_then(|r| r.issue_details.peek(&4))
            .and_then(|d| d.comments.data.as_ref())
            .map(|list| list.iter().map(|c| c.body.as_str()).collect());
        assert_eq!(issue_bodies, Some(vec!["first-updated", "second"]));
    }

    #[test]
    fn optimistic_pr_comment_added_deduplicates_by_id() {
        let mut state = AppState::default();
        let v_pr = begin_fetch(
            &mut state,
            &FetchTarget::PrComments {
                repo: "demo".into(),
                number: 9,
            },
        );
        let _ = reduce(
            &mut state,
            Action::PrCommentsLoaded {
                repo: "demo".into(),
                number: 9,
                version: v_pr,
                result: Ok(vec![test_comment(20, 9, "pr-first")]),
            },
        );
        let _ = reduce(
            &mut state,
            Action::PrCommentAdded {
                repo: "demo".into(),
                number: 9,
                comment: test_comment(20, 9, "pr-first-updated"),
            },
        );
        let _ = reduce(
            &mut state,
            Action::PrCommentAdded {
                repo: "demo".into(),
                number: 9,
                comment: test_comment(21, 9, "pr-second"),
            },
        );
        let pr_bodies: Option<Vec<&str>> = state
            .repo("demo")
            .and_then(|r| r.pr_details.peek(&9))
            .and_then(|d| d.comments.data.as_ref())
            .map(|list| list.iter().map(|c| c.body.as_str()).collect());
        assert_eq!(pr_bodies, Some(vec!["pr-first-updated", "pr-second"]));
    }

    #[test]
    fn rejected_late_reply_and_cancel_do_not_promote_lru_recency() {
        let mut state = AppState::default();
        repo_mut(&mut state, "demo".into()).blobs = BoundedCache::with_cap(2);

        let v1_old = start_blob(&mut state, "old");
        let v2_old = start_blob(&mut state, "old");
        finish_blob(&mut state, "old", v2_old, "v2");
        let v_screen = start_blob(&mut state, "on-screen");
        finish_blob(&mut state, "on-screen", v_screen, "visible");

        // Rejected late reply for "old" must not bump revision or promote "old" over "on-screen".
        let rev_before = state.revision;
        finish_blob(&mut state, "old", v1_old, "late");
        assert_eq!(state.revision, rev_before);

        let v_third = start_blob(&mut state, "third");
        finish_blob(&mut state, "third", v_third, "new");
        let repo = state.repo("demo");
        assert!(repo.is_some_and(|r| !r.blobs.contains_key("old")));
        assert!(repo.is_some_and(|r| r.blobs.contains_key("on-screen")));
        assert!(repo.is_some_and(|r| r.blobs.contains_key("third")));

        // Cancel on an older entry must not promote it ahead of a newer entry either.
        let mut cancel_state = AppState::default();
        repo_mut(&mut cancel_state, "demo".into()).blobs = BoundedCache::with_cap(2);
        let v_cancel = start_blob(&mut cancel_state, "cancelled");
        let v_active = start_blob(&mut cancel_state, "active");
        finish_blob(&mut cancel_state, "active", v_active, "visible");
        let _ = reduce(
            &mut cancel_state,
            Action::FetchCancelled {
                target: FetchTarget::Blob {
                    repo: "demo".into(),
                    key: "cancelled".into(),
                },
                version: v_cancel,
            },
        );
        let v_next = start_blob(&mut cancel_state, "next");
        finish_blob(&mut cancel_state, "next", v_next, "fresh");
        let cancel_repo = cancel_state.repo("demo");
        assert!(cancel_repo.is_some_and(|r| !r.blobs.contains_key("cancelled")));
        assert!(cancel_repo.is_some_and(|r| r.blobs.contains_key("active")));
        assert!(cancel_repo.is_some_and(|r| r.blobs.contains_key("next")));
    }

    #[test]
    fn reduce_does_not_bump_revision_on_no_ops() {
        let mut state = AppState::default();
        assert_eq!(state.revision, 0);

        let _ = reduce(
            &mut state,
            Action::StreamUpdateReceived(StreamUpdate::Unknown {
                event: "heartbeat".into(),
                data: "{}".into(),
            }),
        );
        let _ = reduce(&mut state, Action::ConnectionChanged(ConnectionState::Off));
        let _ = reduce(&mut state, Action::SelectRepo(None));
        let _ = reduce(&mut state, Action::ClearError);
        let _ = reduce(
            &mut state,
            Action::ReposLoaded {
                version: 99,
                result: Ok(Vec::new()),
            },
        );
        let _ = reduce(
            &mut state,
            Action::FetchCancelled {
                target: FetchTarget::Repos,
                version: 99,
            },
        );
        assert_eq!(state.revision, 0);

        let _ = reduce(&mut state, Action::SelectRepo(Some("demo".into())));
        assert_eq!(state.revision, 1);
        let _ = reduce(&mut state, Action::SelectRepo(Some("demo".into())));
        assert_eq!(state.revision, 1);

        let _ = reduce(&mut state, Action::ErrorRaised("boom".into()));
        assert_eq!(state.revision, 2);
        let _ = reduce(&mut state, Action::ErrorRaised("boom".into()));
        assert_eq!(state.revision, 2);
        let _ = reduce(&mut state, Action::ClearError);
        assert_eq!(state.revision, 3);
        let _ = reduce(&mut state, Action::ClearError);
        assert_eq!(state.revision, 3);
    }
}
