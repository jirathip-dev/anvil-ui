use std::collections::BTreeMap;

use anvil_client::{
    BranchProtection, ClientError, LineAnchor, PromotionStep, PullRequest, RepoInfo,
    UpdateProtectionRequest, parse_settings_list,
};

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

/// The head commit that was on screen when the merge sheet opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinnedMerge {
    pub head_sha: String,
    pub head_moved: bool,
}

/// Live progress inside the one-click promotion sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromoteUiState {
    pub step: PromotionStep,
    pub failed: bool,
}

/// Whether the compact repository tab bar's "More" menu is expanded.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MoreTabs {
    #[default]
    Closed,
    Open,
}

impl MoreTabs {
    pub(crate) const fn toggle(&mut self) {
        *self = match self {
            Self::Closed => Self::Open,
            Self::Open => Self::Closed,
        };
    }
}

/// How many failing pull requests Repos shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailingRows {
    First,
    All,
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
    pub confirm_close: bool,
    opened_target: String,
    pub filter_query: String,
    pub search_query: String,
    pub selected_row: usize,
    pub failing_rows: FailingRows,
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
    pub merge: Option<PinnedMerge>,
    pub key_state: KeyState,
    pub protect_reject_co_authored: Option<bool>,
    pub update: UpdateState,
    pub more_tabs: MoreTabs,
}

impl UiState {
    #[must_use]
    pub(crate) fn new(prefs: Prefs, overrides: LaunchOverrides) -> Self {
        Self {
            prefs,
            overrides,
            history: NavHistory::default(),
            sheet: None,
            confirm_close: false,
            opened_target: String::new(),
            filter_query: String::new(),
            search_query: String::new(),
            selected_row: 0,
            failing_rows: FailingRows::First,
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
            merge: None,
            key_state: KeyState::default(),
            protect_reject_co_authored: None,
            update: UpdateState::Idle,
            more_tabs: MoreTabs::Closed,
        }
    }

    #[must_use]
    pub(crate) fn effective_server_url(&self) -> &str {
        self.overrides
            .server_url
            .as_deref()
            .unwrap_or(&self.prefs.server_url)
    }

    #[must_use]
    pub(crate) fn effective_actor(&self) -> &str {
        self.overrides.actor.as_deref().unwrap_or(&self.prefs.actor)
    }

    pub(crate) fn set_persisted_server_url(&mut self, url: String) {
        self.prefs.server_url = url;
        self.overrides.server_url = None;
    }

    pub(crate) fn set_persisted_actor(&mut self, actor: String) {
        self.prefs.actor = actor;
        self.overrides.actor = None;
    }

    #[must_use]
    pub(crate) const fn route(&self) -> &Route {
        self.history.current()
    }

    pub(crate) fn navigate(&mut self, next: Route) -> bool {
        if !self.history.push(next) {
            return false;
        }
        self.reset_route_transient();
        true
    }

    pub(crate) fn release_sheet_for_navigation(&mut self) -> bool {
        if self.sheet.is_some() {
            self.request_dismiss();
        }
        self.sheet.is_none()
    }

    pub(crate) fn go_back(&mut self) -> bool {
        if !self.history.go_back() {
            return false;
        }
        self.reset_route_transient();
        true
    }

    pub(crate) fn go_forward(&mut self) -> bool {
        if !self.history.go_forward() {
            return false;
        }
        self.reset_route_transient();
        true
    }

    fn reset_route_transient(&mut self) {
        self.sheet = None;
        self.more_tabs = MoreTabs::Closed;
        self.confirm_close = false;
        self.filter_query.clear();
        self.selected_row = 0;
        self.failing_rows = FailingRows::First;
        self.selected_file = 0;
        self.blob_show_source = false;
        self.editing_issue = false;
        self.inline_anchor = None;
        self.typed_confirm.clear();
        self.error = None;
        self.done = None;
        self.promote = None;
        self.merge = None;
        self.protect_reject_co_authored = None;
    }

    pub(crate) fn open_sheet(&mut self, sheet: ActiveSheet) {
        self.sheet = Some(sheet);
        self.confirm_close = false;
        if sheet == ActiveSheet::PullEditor
            && let Some(keys) = super::pulls::PrDraftKeys::current(self)
        {
            self.opened_target = self.draft(&keys.base).to_owned();
        }
        if matches!(sheet, ActiveSheet::Merge | ActiveSheet::Promote) {
            self.typed_confirm.clear();
            self.promote = None;
            self.merge = None;
            self.error = None;
        }
    }

    pub(crate) fn open_merge_sheet(&mut self, head_sha: String) {
        self.open_sheet(ActiveSheet::Merge);
        self.merge = Some(PinnedMerge {
            head_sha,
            head_moved: false,
        });
    }

    pub(crate) fn finish_merge(&mut self, result: Result<PullRequest, ClientError>) {
        self.busy = None;
        let Err(err) = result else {
            self.close_sheet_if(ActiveSheet::Merge);
            return;
        };
        if let Some(pinned) = &mut self.merge
            && err == ClientError::HeadChanged
        {
            pinned.head_moved = true;
            self.typed_confirm.clear();
        }
        self.error = Some(ErrorBanner {
            action: BusyAction::Merge,
            message: err.to_string(),
        });
    }

    pub(crate) fn request_dismiss(&mut self) {
        if self.confirm_close {
            self.confirm_close = false;
            return;
        }
        match self.sheet {
            Some(ActiveSheet::Merge | ActiveSheet::Promote | ActiveSheet::PullEditor)
                if matches!(
                    self.busy,
                    Some(BusyAction::Merge | BusyAction::Promote | BusyAction::PullSave)
                ) => {}
            Some(ActiveSheet::Merge | ActiveSheet::Promote) if !self.typed_confirm.is_empty() => {
                self.confirm_close = true;
            }
            Some(ActiveSheet::PullEditor)
                if super::pulls::PrDraftKeys::current(self).is_some_and(|keys| {
                    keys.number.is_none()
                        && (!self.draft(&keys.head).is_empty()
                            || self.draft(&keys.base) != self.opened_target)
                }) =>
            {
                self.confirm_close = true;
            }
            _ => self.close_sheet(),
        }
    }

    pub(crate) fn close_sheet(&mut self) {
        if self.sheet == Some(ActiveSheet::PullEditor)
            && let Some(keys) = super::pulls::PrDraftKeys::current(self)
        {
            self.discard_unchanged_pr_edit(&keys);
        }
        self.sheet = None;
        self.confirm_close = false;
        self.typed_confirm.clear();
        self.promote = None;
        self.merge = None;
    }

    pub(crate) fn close_sheet_if(&mut self, expected: ActiveSheet) -> bool {
        if self.sheet == Some(expected) {
            self.close_sheet();
            true
        } else {
            false
        }
    }

    #[must_use]
    pub(crate) fn is_diff_file_open(&self, path: &str, line_count: u64, force_open: bool) -> bool {
        self.diff_file_open
            .get(path)
            .copied()
            .unwrap_or(force_open || line_count <= self.prefs.collapse_lines)
    }

    pub(crate) fn toggle_diff_file(&mut self, path: &str, line_count: u64) {
        let currently_open = self.is_diff_file_open(path, line_count, false);
        self.diff_file_open.insert(path.to_owned(), !currently_open);
    }

    #[must_use]
    pub(crate) fn draft(&self, key: &str) -> &str {
        self.drafts.get(key).map_or("", String::as_str)
    }

    pub(crate) fn set_draft(&mut self, key: impl Into<String>, value: String) {
        self.drafts.insert(key.into(), value);
    }

    pub(crate) fn clear_draft(&mut self, key: &str) {
        self.drafts.remove(key);
    }

    #[must_use]
    pub(crate) fn protection_patch(
        &self,
        repo: &str,
        loaded: Option<&BranchProtection>,
    ) -> Option<UpdateProtectionRequest> {
        let loaded = loaded?;
        let (branches_key, checks_key, _, _) = repo_settings_keys(repo);
        let list = |key: &str, saved: &[String]| {
            self.drafts
                .get(key)
                .map_or_else(|| saved.to_vec(), |text| parse_settings_list(text))
        };
        Some(UpdateProtectionRequest {
            protected_branches: Some(list(&branches_key, &loaded.protected_branches)),
            require_checks: Some(list(&checks_key, &loaded.require_checks)),
            reject_co_authored_by: Some(
                self.protect_reject_co_authored
                    .unwrap_or(loaded.reject_co_authored_by),
            ),
        })
    }

    #[must_use]
    pub(crate) fn is_preview(&self, key: &str) -> bool {
        self.md_preview.get(key).copied().unwrap_or(false)
    }

    pub(crate) fn set_preview(&mut self, key: impl Into<String>, preview: bool) {
        self.md_preview.insert(key.into(), preview);
    }

    #[must_use]
    pub(crate) fn search_target(&self, has_browse: bool) -> SearchTarget {
        search_target(Some(self.route()), has_browse)
    }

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

#[must_use]
pub(crate) fn issue_comment_draft_key(repo: &str, number: u64) -> String {
    format!("c:{repo}#{number}")
}

#[must_use]
pub(crate) fn inline_comment_draft_key(repo: &str, number: u64, anchor: &LineAnchor) -> String {
    format!("lc:{repo}#{number}:{}", anchor.line_key())
}

#[must_use]
pub(crate) fn issue_edit_keys(repo: &str, number: u64) -> (String, String, String) {
    (
        format!("et:{repo}#{number}"),
        format!("eb:{repo}#{number}"),
        format!("el:{repo}#{number}"),
    )
}

#[must_use]
pub(crate) fn issue_new_keys(repo: &str) -> (String, String, String) {
    (
        format!("nt:{repo}"),
        format!("nb:{repo}"),
        format!("nl:{repo}"),
    )
}

#[must_use]
pub(crate) fn repo_settings_keys(repo: &str) -> (String, String, String, String) {
    (
        format!("prot:{repo}:branches"),
        format!("prot:{repo}:checks"),
        format!("mirror:{repo}:url"),
        format!("mirror:{repo}:branch"),
    )
}

#[must_use]
pub(crate) fn default_branch_for(repos: &[RepoInfo], repo: &str) -> Option<String> {
    repos
        .iter()
        .find(|r| r.name == repo)
        .map(|r| r.default_branch.clone())
}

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
