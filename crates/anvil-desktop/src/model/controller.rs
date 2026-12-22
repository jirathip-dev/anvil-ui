//! Pure desktop UI state: navigation, active sheets, drafts, filters, diff toggles, and feedback.

use std::collections::BTreeMap;

use anvil_client::{LineAnchor, PromotionStep, RepoInfo};

use super::config::{LaunchOverrides, Prefs};
use super::keys::{GoTarget, KeyState, SearchTarget, search_target};
use super::route::{NavHistory, PrTab, Route};
use super::updater::UpdateState;

/// Active modal sheet overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveSheet {
    Help,
    Settings,
    Search,
    Merge,
    Promote,
    PullEditor,
}

/// Identifies an in-flight write action so the right button/card shows progress or errors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BusyAction {
    Merge,
    Promote,
    Comment,
    LineComment,
    IssueState,
    IssueSave,
    PullSave,
    IssueCreate,
    ProtectionSave,
    MirrorPush,
}

/// Completion banner shown after settings saves or mirror pushes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DoneBanner {
    ProtectionSaved,
    MirrorPushed { branch: String, sha: String },
}

/// Scoped action error displayed inline in the originating sheet or form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrorBanner {
    pub action: BusyAction,
    pub message: String,
}

/// Live progress inside the one-click promotion sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromoteUiState {
    pub step: PromotionStep,
    pub failed: bool,
}

/// All transient desktop UI state outside `anvil_client::AppState`.
#[derive(Debug, Clone)]
pub struct UiState {
    /// Persisted preferences saved to disk (never overwritten by CLI/env launch overrides).
    pub prefs: Prefs,
    /// Session-only CLI/environment overrides kept out of persisted preferences.
    pub overrides: LaunchOverrides,
    pub history: NavHistory,
    pub sheet: Option<ActiveSheet>,
    pub filter_query: String,
    pub search_query: String,
    pub selected_row: usize,
    pub selected_file: usize,
    pub blob_show_source: bool,
    pub editing_issue: bool,
    pub diff_file_open: BTreeMap<String, bool>,
    pub inline_anchor: Option<LineAnchor>,
    pub drafts: BTreeMap<String, String>,
    pub md_preview: BTreeMap<String, bool>,
    pub typed_confirm: String,
    pub busy: Option<BusyAction>,
    pub error: Option<ErrorBanner>,
    pub done: Option<DoneBanner>,
    pub promote: Option<PromoteUiState>,
    pub key_state: KeyState,
    pub protect_reject_co_authored: Option<bool>,
    pub update: UpdateState,
}

impl UiState {
    /// Creates initial UI state from persisted preferences and session-only overrides.
    #[must_use]
    pub(crate) fn new(prefs: Prefs, overrides: LaunchOverrides) -> Self {
        Self {
            prefs,
            overrides,
            history: NavHistory::default(),
            sheet: None,
            filter_query: String::new(),
            search_query: String::new(),
            selected_row: 0,
            selected_file: 0,
            blob_show_source: false,
            editing_issue: false,
            diff_file_open: BTreeMap::new(),
            inline_anchor: None,
            drafts: BTreeMap::new(),
            md_preview: BTreeMap::new(),
            typed_confirm: String::new(),
            busy: None,
            error: None,
            done: None,
            promote: None,
            key_state: KeyState::default(),
            protect_reject_co_authored: None,
            update: UpdateState::Idle,
        }
    }

    /// Effective server URL for this session (launch override if active, else saved preference).
    #[must_use]
    pub(crate) fn effective_server_url(&self) -> &str {
        self.overrides
            .server_url
            .as_deref()
            .unwrap_or(&self.prefs.server_url)
    }

    /// Effective actor name for this session (launch override if active, else saved preference).
    #[must_use]
    pub(crate) fn effective_actor(&self) -> &str {
        self.overrides.actor.as_deref().unwrap_or(&self.prefs.actor)
    }

    /// Persists an explicit user-chosen server URL and clears any launch override for it.
    pub(crate) fn set_persisted_server_url(&mut self, url: String) {
        self.prefs.server_url = url;
        self.overrides.server_url = None;
    }

    /// Persists an explicit user-chosen actor name and clears any launch override for it.
    pub(crate) fn set_persisted_actor(&mut self, actor: String) {
        self.prefs.actor = actor;
        self.overrides.actor = None;
    }

    /// Current route shorthand.
    #[must_use]
    pub(crate) const fn route(&self) -> &Route {
        self.history.current()
    }

    /// Navigates to `next` and resets route-local transient state.
    pub(crate) fn navigate(&mut self, next: Route) -> bool {
        if !self.history.push(next) {
            return false;
        }
        self.reset_route_transient();
        true
    }

    /// Navigates backward in history.
    pub(crate) fn go_back(&mut self) -> bool {
        if !self.history.go_back() {
            return false;
        }
        self.reset_route_transient();
        true
    }

    /// Navigates forward in history.
    pub(crate) fn go_forward(&mut self) -> bool {
        if !self.history.go_forward() {
            return false;
        }
        self.reset_route_transient();
        true
    }

    fn reset_route_transient(&mut self) {
        self.sheet = None;
        self.filter_query.clear();
        self.selected_row = 0;
        self.selected_file = 0;
        self.blob_show_source = false;
        self.editing_issue = false;
        self.inline_anchor = None;
        self.typed_confirm.clear();
        self.error = None;
        self.done = None;
        self.promote = None;
        self.protect_reject_co_authored = None;
    }

    /// Opens a modal sheet and clears stale confirmation/error state.
    pub(crate) fn open_sheet(&mut self, sheet: ActiveSheet) {
        self.sheet = Some(sheet);
        if matches!(sheet, ActiveSheet::Merge | ActiveSheet::Promote) {
            self.typed_confirm.clear();
            self.promote = None;
            self.error = None;
        }
    }

    /// Closes any open modal sheet and clears its confirmation text.
    pub(crate) fn close_sheet(&mut self) {
        if self.sheet == Some(ActiveSheet::PullEditor)
            && let Some(keys) = super::pulls::PrDraftKeys::current(self)
        {
            self.discard_unchanged_pr_edit(&keys);
        }
        self.sheet = None;
        self.typed_confirm.clear();
        self.promote = None;
    }

    /// Closes the modal sheet only if `expected` is currently open.
    pub(crate) fn close_sheet_if(&mut self, expected: ActiveSheet) -> bool {
        if self.sheet == Some(expected) {
            self.close_sheet();
            true
        } else {
            false
        }
    }

    /// Resolves whether a diff file is expanded, honoring explicit user toggles and threshold.
    #[must_use]
    pub(crate) fn is_diff_file_open(&self, path: &str, line_count: u64, force_open: bool) -> bool {
        self.diff_file_open
            .get(path)
            .copied()
            .unwrap_or(force_open || line_count <= self.prefs.collapse_lines)
    }

    /// Toggles collapsed/expanded state for one diff file.
    pub(crate) fn toggle_diff_file(&mut self, path: &str, line_count: u64) {
        let currently_open = self.is_diff_file_open(path, line_count, false);
        self.diff_file_open.insert(path.to_owned(), !currently_open);
    }

    /// Reads a draft string (empty if absent).
    #[must_use]
    pub(crate) fn draft(&self, key: &str) -> &str {
        self.drafts.get(key).map_or("", String::as_str)
    }

    /// Updates a draft string.
    pub(crate) fn set_draft(&mut self, key: impl Into<String>, value: String) {
        self.drafts.insert(key.into(), value);
    }

    /// Clears a draft key.
    pub(crate) fn clear_draft(&mut self, key: &str) {
        self.drafts.remove(key);
    }

    /// True if markdown preview mode is enabled for composer `key`.
    #[must_use]
    pub(crate) fn is_preview(&self, key: &str) -> bool {
        self.md_preview.get(key).copied().unwrap_or(false)
    }

    /// Toggles write/preview mode for composer `key`.
    pub(crate) fn set_preview(&mut self, key: impl Into<String>, preview: bool) {
        self.md_preview.insert(key.into(), preview);
    }

    /// Resolves the Search action for the active route: on the full Search page it focuses the
    /// existing query field instead of opening a redundant search sheet.
    #[must_use]
    pub(crate) fn search_target(&self, has_browse: bool) -> SearchTarget {
        search_target(Some(self.route()), has_browse)
    }

    /// Resolves a `g <x>` shortcut target against the active route and capabilities.
    #[must_use]
    pub(crate) fn resolve_go(
        &self,
        target: GoTarget,
        has_browse: bool,
        has_stats: bool,
    ) -> Option<Route> {
        match target {
            GoTarget::Repos => Some(Route::Repos),
            GoTarget::Events => Some(Route::Events),
            GoTarget::Prs => self.route().repo().map(|r| Route::Prs {
                repo: r.to_owned(),
                all: false,
            }),
            GoTarget::Issues => self.route().repo().map(|r| Route::Issues {
                repo: r.to_owned(),
                all: false,
            }),
            GoTarget::Code if has_browse => self.route().repo().map(|r| Route::Tree {
                repo: r.to_owned(),
                rest: None,
            }),
            GoTarget::Commits if has_browse => self.route().repo().map(|r| Route::Commits {
                repo: r.to_owned(),
                git_ref: None,
                skip: 0,
            }),
            GoTarget::Branches => self
                .route()
                .repo()
                .map(|r| Route::Branches { repo: r.to_owned() }),
            GoTarget::Stats if has_stats => self.route().repo().map(|r| Route::Stats {
                repo: r.to_owned(),
                git_ref: None,
            }),
            GoTarget::Code | GoTarget::Commits | GoTarget::Stats => None,
        }
    }

    /// Switches tabs when currently viewing a Pull Request detail route.
    pub(crate) fn switch_pr_tab(&mut self, tab: PrTab) -> bool {
        if let Route::PrDetail {
            repo,
            number,
            tab: current,
            ..
        } = self.route()
        {
            if *current == tab {
                return false;
            }
            let next = Route::PrDetail {
                repo: repo.clone(),
                number: *number,
                tab,
                target_comment: None,
            };
            return self.navigate(next);
        }
        false
    }
}

/// Stable draft keys for forms and composers (matching Web UI `views/{issue,issuenew,settings}.js`).
#[must_use]
pub(crate) fn issue_comment_draft_key(repo: &str, number: u64) -> String {
    format!("c:{repo}#{number}")
}

/// Stable draft key for inline PR diff comments.
#[must_use]
pub(crate) fn inline_comment_draft_key(repo: &str, number: u64, anchor: &LineAnchor) -> String {
    format!("lc:{repo}#{number}:{}", anchor.line_key())
}

/// Stable draft keys for editing an existing issue (`title`, `body`, `labels`).
#[must_use]
pub(crate) fn issue_edit_keys(repo: &str, number: u64) -> (String, String, String) {
    (
        format!("et:{repo}#{number}"),
        format!("eb:{repo}#{number}"),
        format!("el:{repo}#{number}"),
    )
}

/// Stable draft keys for creating a new issue (`title`, `body`, `labels`).
#[must_use]
pub(crate) fn issue_new_keys(repo: &str) -> (String, String, String) {
    (
        format!("nt:{repo}"),
        format!("nb:{repo}"),
        format!("nl:{repo}"),
    )
}

/// Stable draft keys for repo settings (`branches`, `checks`, `mirror_url`, `mirror_branch`).
#[must_use]
pub(crate) fn repo_settings_keys(repo: &str) -> (String, String, String, String) {
    (
        format!("prot:{repo}:branches"),
        format!("prot:{repo}:checks"),
        format!("mirror:{repo}:url"),
        format!("mirror:{repo}:branch"),
    )
}

/// Resolves the default branch for `repo` from cached repos.
#[must_use]
pub(crate) fn default_branch_for(repos: &[RepoInfo], repo: &str) -> Option<String> {
    repos
        .iter()
        .find(|r| r.name == repo)
        .map(|r| r.default_branch.clone())
}

/// Loading a Stats route and displaying its cached response must use the same ref.
#[must_use]
pub(crate) fn stats_ref<'a>(
    state: &'a anvil_client::AppState,
    repo: &str,
    requested: Option<&'a str>,
) -> Option<&'a str> {
    requested.filter(|r| !r.is_empty()).or_else(|| {
        state
            .repos
            .data
            .as_deref()?
            .iter()
            .find(|info| info.name == repo)
            .map(|info| info.default_branch.as_str())
            .filter(|r| !r.is_empty())
    })
}

#[must_use]
pub(crate) fn stats_slot<'a>(
    state: &'a anvil_client::AppState,
    repo: &str,
    requested: Option<&str>,
) -> Option<&'a anvil_client::Loadable<anvil_client::StatsReport>> {
    let key = stats_ref(state, repo, requested).unwrap_or_default();
    state.repo(repo)?.stats.get(key)
}

/// Validates mirror push inputs, returning `(remote_url, branch)` or a user-facing error message.
pub(crate) fn validate_mirror_push(
    remote_url: &str,
    branch_draft: Option<&str>,
    default_branch: &str,
) -> Result<(String, String), &'static str> {
    let url = remote_url.trim();
    if url.is_empty() {
        return Err("remote URL is required");
    }
    let branch = branch_draft.map_or(default_branch, str::trim);
    if branch.is_empty() {
        return Err("branch is required");
    }
    Ok((url.to_owned(), branch.to_owned()))
}
