//! UniFFI-exported [`AnvilFfiClient`] wrapping [`anvil_client::AnvilStore`].

use std::sync::Arc;

use anvil_client::{
    Action, AnvilClient, AnvilStore, ClientConfig, CreateIssueRequest, CreatePrRequest, LineAnchor,
    MergeConfirmation, MirrorPushRequest, PromotionPair, UpdateIssueRequest, UpdatePrRequest,
    UpdateProtectionRequest, diff_totals,
};

use crate::error::FfiError;
use crate::models::{
    FfiAppSnapshot, FfiBlob, FfiBranch, FfiBranchProtection, FfiCapabilities, FfiCheckRun,
    FfiCommitDetail, FfiCommitLog, FfiCompare, FfiForgeEvent, FfiGlobalSearch, FfiHealth, FfiIssue,
    FfiIssueComment, FfiLineAnchor, FfiMirrorPushResult, FfiPrDiff, FfiPullRequest, FfiRepoInfo,
    FfiRepoSearch, FfiStatsReport, FfiTree,
};
use crate::runtime;
use crate::stream::{AnvilEventListener, PromoteListener, StateObserver, StreamSubscription};

/// Stateful `UniFFI` client exposing typed Anvil `/api/v1` actions, unified diffs, one-click
/// promotion, live SSE streaming, and reducer state snapshots to Swift 6.
///
/// Refresh contract: mutations and live SSE updates mark affected cached entries stale, bump
/// `FfiAppSnapshot.revision`, and notify registered observers ([`StateObserver::on_snapshot`] and
/// [`AnvilEventListener::on_update`]), but do **not** automatically spawn follow-up HTTP refetches.
/// `SwiftUI` views decide which active screens to refetch in response to `on_update` / `on_snapshot`.
#[derive(uniffi::Object)]
pub struct AnvilFfiClient {
    store: AnvilStore,
}

#[uniffi::export]
impl AnvilFfiClient {
    /// Creates a new client targeting `base_url` with `actor` (defaults to `"ui"` when blank)
    /// and an optional Bearer `token`.
    #[uniffi::constructor]
    pub fn new(
        base_url: String,
        actor: String,
        token: Option<String>,
    ) -> Result<Arc<Self>, FfiError> {
        let mut config = ClientConfig::new(base_url);
        config.actor = actor;
        config.token = token;
        let client = AnvilClient::new(config)?;
        Ok(Arc::new(Self {
            store: AnvilStore::new(client),
        }))
    }

    /// Creates a client with explicit timeout and SSE reconnect backoff settings (in milliseconds).
    #[uniffi::constructor]
    pub fn with_timeouts(
        base_url: String,
        actor: String,
        token: Option<String>,
        timeout_ms: u64,
        retry_base_ms: u64,
        retry_max_ms: u64,
    ) -> Result<Arc<Self>, FfiError> {
        let mut config = ClientConfig::new(base_url);
        config.actor = actor;
        config.token = token;
        config.timeout_ms = timeout_ms;
        config.retry_base_ms = retry_base_ms;
        config.retry_max_ms = retry_max_ms;
        let client = AnvilClient::new(config)?;
        Ok(Arc::new(Self {
            store: AnvilStore::new(client),
        }))
    }

    /// Normalized server base URL.
    #[must_use]
    pub fn base_url(&self) -> String {
        self.store.client().base_url().to_owned()
    }

    /// Current actor/author identity used on write calls.
    #[must_use]
    pub fn actor(&self) -> String {
        self.store.client().actor()
    }

    /// Updates the actor/author identity used on write calls.
    pub fn set_actor(&self, actor: String) {
        self.store.client().set_actor(actor);
    }

    /// Updates or clears the optional Bearer token.
    pub fn set_token(&self, token: Option<String>) {
        self.store.client().set_token(token);
    }

    /// Selects the active repository in the client reducer state.
    pub fn select_repo(&self, repo: Option<String>) {
        let _ = self.store.dispatch(Action::SelectRepo(repo));
    }

    /// Clears `last_error` in the client reducer state.
    pub fn clear_error(&self) {
        let _ = self.store.dispatch(Action::ClearError);
    }

    /// Returns a snapshot of the top-level reducer state without cloning repo caches.
    #[must_use]
    pub fn snapshot(&self) -> FfiAppSnapshot {
        self.store.read_state(|state| FfiAppSnapshot::from(state))
    }

    /// Subscribes `observer` to state snapshots (immediately delivers the current snapshot, then
    /// every subsequent revision change until cancelled).
    ///
    /// Ownership note: the returned [`StreamSubscription`] holds a strong reference to `observer`
    /// until [`StreamSubscription::cancel`] is called. Call `cancel()` on teardown or forward
    /// through a weak Swift proxy if the same object stores the subscription.
    pub fn subscribe_state(
        &self,
        observer: Arc<dyn StateObserver>,
    ) -> Result<Arc<StreamSubscription>, FfiError> {
        let store = self.store.clone();
        StreamSubscription::start_observer(observer, move |mut cancel, gate| async move {
            let mut rx = store.subscribe();
            let initial = store.read_state(|state| FfiAppSnapshot::from(state));
            gate.call(|o| o.on_snapshot(initial));
            loop {
                if *cancel.borrow_and_update() || cancel.has_changed().is_err() {
                    break;
                }
                tokio::select! {
                    biased;
                    changed = cancel.changed() => {
                        if changed.is_err() || *cancel.borrow_and_update() {
                            break;
                        }
                    }
                    changed = rx.changed() => {
                        if changed.is_err() {
                            break;
                        }
                        let snap = store.read_state(|state| FfiAppSnapshot::from(state));
                        gate.call(|o| o.on_snapshot(snap));
                    }
                }
            }
        })
    }

    /// Starts a reconnecting live SSE subscription against `/api/v1/stream`, feeding every
    /// connection state transition and `init`/`tick` through both the reducer and `listener`.
    ///
    /// Live updates mark cached reducer entries stale and invoke `listener.on_update`, leaving
    /// follow-up HTTP refetches to the Swift UI shell so only currently visible views reload.
    ///
    /// Ownership note: the returned [`StreamSubscription`] holds a strong reference to `listener`
    /// until [`StreamSubscription::cancel`] is called or the stream terminates. Call `cancel()` on
    /// teardown or forward through a weak Swift proxy if the same object stores the subscription.
    pub fn start_stream(
        &self,
        listener: Arc<dyn AnvilEventListener>,
    ) -> Result<Arc<StreamSubscription>, FfiError> {
        let store = self.store.clone();
        StreamSubscription::start_stream(listener, move |cancel, gate| async move {
            let result = store
                .run_stream(
                    cancel,
                    |state| gate.call(|l| l.on_state_change(state.into())),
                    |update| gate.call(|l| l.on_update(update.into())),
                )
                .await;
            if let Err(err) = result {
                let ffi_err: FfiError = err.into();
                gate.call(|l| l.on_end(Some(ffi_err)));
            }
        })
    }

    // -------------------------------------------------------------------------
    // Async REST Actions
    // -------------------------------------------------------------------------

    /// `GET /api/v1/health`.
    pub async fn health(&self) -> Result<FfiHealth, FfiError> {
        let client = self.store.client().clone();
        runtime::run(async move { Ok(client.health().await?.into()) }).await
    }

    /// Detects server capabilities (`browse`, `protection`, `stats`, etc.) and updates reducer state.
    pub async fn detect_capabilities(&self) -> Result<FfiCapabilities, FfiError> {
        let store = self.store.clone();
        runtime::run(async move { Ok(store.detect_capabilities().await.into()) }).await
    }

    /// `GET /api/v1/repos`.
    pub async fn list_repos(&self) -> Result<Vec<FfiRepoInfo>, FfiError> {
        let store = self.store.clone();
        runtime::run(async move {
            let repos = store.refresh_repos().await?;
            Ok(repos.into_iter().map(Into::into).collect())
        })
        .await
    }

    /// `GET /api/v1/events`.
    pub async fn list_events(
        &self,
        repo: Option<String>,
        limit: u32,
    ) -> Result<Vec<FfiForgeEvent>, FfiError> {
        let store = self.store.clone();
        let limit = usize::try_from(limit).unwrap_or(100);
        runtime::run(async move {
            let events = store.refresh_events(repo.as_deref(), limit).await?;
            Ok(events.into_iter().map(Into::into).collect())
        })
        .await
    }

    /// `GET /api/v1/repos/{repo}/branches`.
    pub async fn list_branches(&self, repo: String) -> Result<Vec<FfiBranch>, FfiError> {
        let store = self.store.clone();
        runtime::run(async move {
            let branches = store.load_branches(&repo).await?;
            Ok(branches.into_iter().map(Into::into).collect())
        })
        .await
    }

    /// `GET /api/v1/repos/{repo}/tree/{*ref_and_path}`.
    pub async fn get_tree(&self, repo: String, ref_and_path: String) -> Result<FfiTree, FfiError> {
        let store = self.store.clone();
        runtime::run(async move { Ok(store.load_tree(&repo, &ref_and_path).await?.into()) }).await
    }

    /// `GET /api/v1/repos/{repo}/blob/{*ref_and_path}`.
    pub async fn get_blob(&self, repo: String, ref_and_path: String) -> Result<FfiBlob, FfiError> {
        let store = self.store.clone();
        runtime::run(async move { Ok(store.load_blob(&repo, &ref_and_path).await?.into()) }).await
    }

    /// `GET /api/v1/repos/{repo}/commits/{*git_ref}`.
    pub async fn list_commits(
        &self,
        repo: String,
        git_ref: String,
        skip: u32,
        limit: u32,
    ) -> Result<FfiCommitLog, FfiError> {
        let store = self.store.clone();
        let skip = usize::try_from(skip).unwrap_or(0);
        let limit = usize::try_from(limit).unwrap_or(50);
        runtime::run(async move {
            Ok(store
                .load_commits(&repo, &git_ref, skip, limit)
                .await?
                .into())
        })
        .await
    }

    /// `GET /api/v1/repos/{repo}/commit/{sha}`.
    pub async fn get_commit(&self, repo: String, sha: String) -> Result<FfiCommitDetail, FfiError> {
        let store = self.store.clone();
        runtime::run(async move { Ok(store.load_commit(&repo, &sha).await?.into()) }).await
    }

    /// `GET /api/v1/repos/{repo}/compare/{base}...{head}` (or `..` when `three_dot == false`).
    pub async fn compare(
        &self,
        repo: String,
        base: String,
        head: String,
        three_dot: bool,
    ) -> Result<FfiCompare, FfiError> {
        let store = self.store.clone();
        runtime::run(async move {
            Ok(store
                .load_compare(&repo, &base, &head, three_dot)
                .await?
                .into())
        })
        .await
    }

    /// `GET /api/v1/repos/{repo}/issues`.
    pub async fn list_issues(
        &self,
        repo: String,
        open_only: bool,
    ) -> Result<Vec<FfiIssue>, FfiError> {
        let store = self.store.clone();
        runtime::run(async move {
            let issues = store.load_issues(&repo, open_only).await?;
            Ok(issues.into_iter().map(Into::into).collect())
        })
        .await
    }

    /// `GET /api/v1/repos/{repo}/issues/{number}`.
    pub async fn get_issue(&self, repo: String, number: u64) -> Result<FfiIssue, FfiError> {
        let store = self.store.clone();
        runtime::run(async move { Ok(store.load_issue(&repo, number).await?.into()) }).await
    }

    /// `POST /api/v1/repos/{repo}/issues`.
    pub async fn create_issue(
        &self,
        repo: String,
        title: String,
        body: String,
        labels: Vec<String>,
    ) -> Result<FfiIssue, FfiError> {
        let store = self.store.clone();
        let req = CreateIssueRequest {
            title,
            body,
            labels,
        };
        runtime::run(async move { Ok(store.create_issue(&repo, &req).await?.into()) }).await
    }

    /// `PATCH /api/v1/repos/{repo}/issues/{number}`.
    pub async fn update_issue(
        &self,
        repo: String,
        number: u64,
        title: Option<String>,
        body: Option<String>,
        state: Option<String>,
        labels: Option<Vec<String>>,
    ) -> Result<FfiIssue, FfiError> {
        let store = self.store.clone();
        let patch = UpdateIssueRequest {
            title,
            body,
            state,
            labels,
        };
        runtime::run(async move { Ok(store.update_issue(&repo, number, &patch).await?.into()) })
            .await
    }

    /// `GET /api/v1/repos/{repo}/issues/{number}/comments`.
    pub async fn list_issue_comments(
        &self,
        repo: String,
        number: u64,
    ) -> Result<Vec<FfiIssueComment>, FfiError> {
        let store = self.store.clone();
        runtime::run(async move {
            let comments = store.load_issue_comments(&repo, number).await?;
            Ok(comments.into_iter().map(Into::into).collect())
        })
        .await
    }

    /// `POST /api/v1/repos/{repo}/issues/{number}/comments`.
    pub async fn create_issue_comment(
        &self,
        repo: String,
        number: u64,
        body: String,
    ) -> Result<FfiIssueComment, FfiError> {
        let store = self.store.clone();
        runtime::run(async move {
            Ok(store
                .create_issue_comment(&repo, number, &body)
                .await?
                .into())
        })
        .await
    }

    /// `GET /api/v1/repos/{repo}/prs`.
    pub async fn list_prs(
        &self,
        repo: String,
        open_only: bool,
    ) -> Result<Vec<FfiPullRequest>, FfiError> {
        let store = self.store.clone();
        runtime::run(async move {
            let prs = store.load_prs(&repo, open_only).await?;
            Ok(prs.into_iter().map(Into::into).collect())
        })
        .await
    }

    /// `GET /api/v1/repos/{repo}/prs/{number}`.
    pub async fn get_pr(&self, repo: String, number: u64) -> Result<FfiPullRequest, FfiError> {
        let store = self.store.clone();
        runtime::run(async move { Ok(store.load_pr(&repo, number).await?.into()) }).await
    }

    /// `POST /api/v1/repos/{repo}/prs`.
    pub async fn create_pr(
        &self,
        repo: String,
        issue: Option<u64>,
        head_branch: String,
        base_branch: String,
        title: String,
        body: String,
    ) -> Result<FfiPullRequest, FfiError> {
        let store = self.store.clone();
        let req = CreatePrRequest {
            issue,
            head_branch,
            base_branch,
            title,
            body,
        };
        runtime::run(async move { Ok(store.create_pr(&repo, &req).await?.into()) }).await
    }

    /// `PATCH /api/v1/repos/{repo}/prs/{number}`.
    pub async fn update_pr(
        &self,
        repo: String,
        number: u64,
        title: Option<String>,
        body: Option<String>,
    ) -> Result<FfiPullRequest, FfiError> {
        let store = self.store.clone();
        let patch = UpdatePrRequest { title, body };
        runtime::run(async move { Ok(store.update_pr(&repo, number, &patch).await?.into()) }).await
    }

    /// `GET /api/v1/repos/{repo}/prs/{number}/diff`, returning both raw text and parsed diff files.
    pub async fn get_pr_diff(&self, repo: String, number: u64) -> Result<FfiPrDiff, FfiError> {
        let store = self.store.clone();
        runtime::run(async move {
            let (raw, files) = store.load_pr_diff(&repo, number).await?;
            let (total_additions, total_deletions) = diff_totals(&files);
            Ok(FfiPrDiff {
                raw,
                files: files.into_iter().map(Into::into).collect(),
                total_additions,
                total_deletions,
            })
        })
        .await
    }

    /// `GET /api/v1/repos/{repo}/prs/{number}/comments`.
    pub async fn list_pr_comments(
        &self,
        repo: String,
        number: u64,
    ) -> Result<Vec<FfiIssueComment>, FfiError> {
        let store = self.store.clone();
        runtime::run(async move {
            let comments = store.load_pr_comments(&repo, number).await?;
            Ok(comments.into_iter().map(Into::into).collect())
        })
        .await
    }

    /// `POST /api/v1/repos/{repo}/prs/{number}/comments` (general or inline diff line comment).
    pub async fn create_pr_comment(
        &self,
        repo: String,
        number: u64,
        body: String,
        anchor: Option<FfiLineAnchor>,
    ) -> Result<FfiIssueComment, FfiError> {
        let store = self.store.clone();
        let core_anchor: Option<LineAnchor> = anchor.map(Into::into);
        runtime::run(async move {
            Ok(store
                .create_pr_comment(&repo, number, &body, core_anchor.as_ref())
                .await?
                .into())
        })
        .await
    }

    /// `POST /api/v1/repos/{repo}/prs/{number}/merge`.
    ///
    /// Protected base branches (`main` / `master`) require `typed_confirmation == base_branch`.
    /// Cancelling the awaiting Swift `Task` does not abort an in-flight merge request across
    /// `UniFFI` 0.33.
    pub async fn merge_pr(
        &self,
        repo: String,
        number: u64,
        base_branch: String,
        typed_confirmation: String,
    ) -> Result<FfiPullRequest, FfiError> {
        let store = self.store.clone();
        let confirmation = MergeConfirmation::build(base_branch, &typed_confirmation, None)?;
        runtime::run(async move { Ok(store.merge_pr(&repo, number, &confirmation).await?.into()) })
            .await
    }

    /// One-click promotion (`head_branch` -> `base_branch`, typically `staging` -> `main`):
    /// compares branches, reuses or creates the promotion PR, and merges it after verifying
    /// `typed_confirmation == base_branch`.
    ///
    /// Propagates compare failures rather than opening a PR with an empty summary. Cancelling the
    /// awaiting Swift `Task` does not abort an in-flight promotion across `UniFFI` 0.33.
    pub async fn promote(
        &self,
        repo: String,
        base_branch: String,
        head_branch: String,
        typed_confirmation: String,
        listener: Option<Arc<dyn PromoteListener>>,
    ) -> Result<FfiPullRequest, FfiError> {
        let store = self.store.clone();
        let confirmation = MergeConfirmation::build(&base_branch, &typed_confirmation, None)?;
        let pair = PromotionPair {
            from: head_branch,
            to: base_branch,
        };
        runtime::run(async move {
            let commits = store
                .client()
                .compare(&repo, &pair.to, &pair.from, true)
                .await?
                .commits;
            let pr = store
                .promote(&repo, &confirmation, &commits, &pair, |step| {
                    if let Some(cb) = listener.as_ref() {
                        let ffi_step = step.into();
                        runtime::blocking(|| cb.on_step(ffi_step));
                    }
                })
                .await?;
            Ok(pr.into())
        })
        .await
    }

    /// `GET /api/v1/repos/{repo}/checks/{sha}`.
    pub async fn list_checks(
        &self,
        repo: String,
        sha: String,
    ) -> Result<Vec<FfiCheckRun>, FfiError> {
        let store = self.store.clone();
        runtime::run(async move {
            let checks = store.load_checks(&repo, &sha).await?;
            Ok(checks.into_iter().map(Into::into).collect())
        })
        .await
    }

    /// `GET /api/v1/repos/{repo}/protection`.
    pub async fn get_protection(&self, repo: String) -> Result<FfiBranchProtection, FfiError> {
        let store = self.store.clone();
        runtime::run(async move { Ok(store.load_protection(&repo).await?.into()) }).await
    }

    /// `PATCH /api/v1/repos/{repo}/protection`.
    pub async fn update_protection(
        &self,
        repo: String,
        protected_branches: Option<Vec<String>>,
        require_checks: Option<Vec<String>>,
        reject_co_authored_by: Option<bool>,
    ) -> Result<FfiBranchProtection, FfiError> {
        let store = self.store.clone();
        let patch = UpdateProtectionRequest {
            protected_branches,
            require_checks,
            reject_co_authored_by,
        };
        runtime::run(async move { Ok(store.update_protection(&repo, &patch).await?.into()) }).await
    }

    /// `POST /api/v1/repos/{repo}/mirror` (always enforces `leak_check: true`).
    pub async fn mirror_push(
        &self,
        repo: String,
        remote_url: String,
        branch: String,
    ) -> Result<FfiMirrorPushResult, FfiError> {
        let store = self.store.clone();
        let req = MirrorPushRequest { remote_url, branch };
        runtime::run(async move { Ok(store.mirror_push(&repo, &req).await?.into()) }).await
    }

    /// `GET /api/v1/repos/{repo}/search`.
    pub async fn search_repo(
        &self,
        repo: String,
        query: String,
        git_ref: Option<String>,
        limit: Option<u32>,
    ) -> Result<FfiRepoSearch, FfiError> {
        let store = self.store.clone();
        let limit = limit.and_then(|n| usize::try_from(n).ok());
        runtime::run(async move {
            Ok(store
                .search_repo(&repo, &query, git_ref.as_deref(), limit)
                .await?
                .into())
        })
        .await
    }

    /// `GET /api/v1/search`.
    pub async fn search_all(
        &self,
        query: String,
        limit: Option<u32>,
    ) -> Result<FfiGlobalSearch, FfiError> {
        let store = self.store.clone();
        let limit = limit.and_then(|n| usize::try_from(n).ok());
        runtime::run(async move { Ok(store.search_all(&query, limit).await?.into()) }).await
    }

    /// `GET /api/v1/repos/{repo}/stats` (or `/stats/{*git_ref}`).
    pub async fn get_stats(
        &self,
        repo: String,
        git_ref: Option<String>,
    ) -> Result<FfiStatsReport, FfiError> {
        let store = self.store.clone();
        runtime::run(async move { Ok(store.load_stats(&repo, git_ref.as_deref()).await?.into()) })
            .await
    }
}
