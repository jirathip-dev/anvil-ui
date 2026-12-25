mod cache;
mod code;
mod store;

use std::collections::BTreeMap;

pub use cache::{
    BoundedCache, CommitLogKey, DEFAULT_CACHE_CAP, DEFAULT_PR_DIFF_CACHE_CAP, EventsKey,
    FilteredList, Loadable, PrDiffCache, SearchKey,
};
pub use store::AnvilStore;

use crate::diff::{DiffFile, parse_diff};
use crate::fmt::last_activity;
use crate::models::{
    Blob, Branch, BranchProtection, Capabilities, CheckRun, CommitDetail, CommitLog, Compare,
    ForgeEvent, GlobalSearch, Issue, IssueComment, PullRequest, RepoInfo, RepoSearch, StatsReport,
    Tree,
};
use crate::saved::SavedServer;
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
    /// True while `repos` is the list saved by an earlier start.
    pub repos_saved: bool,
    /// Newest event per repository, as saved by an earlier start.
    pub saved_activity: BTreeMap<String, i64>,
    /// Support from the last check that settled, here or in an earlier start.
    pub known_capabilities: Option<Capabilities>,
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
            repos_saved: false,
            saved_activity: BTreeMap::new(),
            known_capabilities: None,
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

    /// Newest event per repository: from the global feeds once one has loaded, until then as saved.
    #[must_use]
    pub fn repo_activity(&self) -> BTreeMap<String, i64> {
        let mut feeds = self
            .events
            .iter()
            .filter(|(key, _)| key.repo.is_none())
            .filter_map(|(_, feed)| feed.data.as_deref())
            .peekable();
        if feeds.peek().is_none() {
            return self.saved_activity.clone();
        }
        let mut newest = BTreeMap::new();
        for (repo, ts) in feeds.flat_map(last_activity) {
            let known = newest.entry(repo).or_insert(ts);
            *known = ts.max(*known);
        }
        newest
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

    /// Returns the cached event feed for `(repo, limit)` if present.  Empty `repo` (`Some("")`) is normalized to `None` to match [`AnvilStore::refresh_events`].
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
    SavedRestored(SavedServer),
    CodeConfirmed {
        target: FetchTarget,
        version: u64,
    },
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
    PrHeadChanged {
        repo: String,
        number: u64,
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
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    RefreshActive,
    RefreshRepos,
    RefreshEvents { repo: Option<String> },
    RefreshIssues { repo: String, open_only: bool },
    RefreshPrs { repo: String, open_only: bool },
}

/// Pure deterministic state transition function.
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
        Action::CapabilitiesDetected(caps) => {
            let next = caps.or_known(&s.capabilities);
            if next.is_settled() {
                s.known_capabilities = Some(next.clone());
            }
            replace_if_changed(&mut s.capabilities, next)
        }
        Action::SavedRestored(saved) => restore_saved(s, saved),
        Action::CodeConfirmed { target, version } => code::confirm(s, &target, version),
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
            let answered = result.is_ok();
            let applied = load_slot(s, |st| &mut st.repos, version, result);
            s.repos_saved &= !(applied && answered);
            applied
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
        Action::PrHeadChanged { repo, number } => reduce_pr_head_changed(s, repo, number),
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

fn restore_saved(s: &mut AppState, saved: SavedServer) -> bool {
    if s.repos.data.is_some() {
        return false;
    }
    if let Some(caps) = saved.capabilities() {
        s.capabilities = caps.clone();
        s.known_capabilities = Some(caps);
    }
    s.repos_saved = saved.repos.is_some();
    s.repos.data = saved.repos;
    s.saved_activity = saved.activity;
    true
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

fn reduce_pr_head_changed(state: &mut AppState, repo: String, number: u64) -> bool {
    let repo_state = repo_mut(state, repo);
    repo_state.prs.mark_stale();
    let detail = pr_detail_entry(repo_state, number);
    detail.pr.mark_stale();
    detail.diff_raw.mark_stale();
    detail.comments.mark_stale();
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
mod tests;
