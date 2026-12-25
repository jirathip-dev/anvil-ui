use std::convert::Infallible;
use std::sync::{Arc, PoisonError, RwLock};

use tokio::sync::watch;

use super::{
    Action, AppState, CommitLogKey, Effect, EventsKey, FetchTarget, SearchKey, SearchResult,
    begin_fetch, reduce,
};
use crate::diff::{DiffFile, parse_diff};
use crate::error::ClientError;
use crate::helpers::{MergeConfirmation, PromotionPair, PromotionStep};
use crate::http::AnvilClient;
use crate::models::{
    Blob, Branch, BranchProtection, Capabilities, CheckRun, CommitDetail, CommitLog, CommitSummary,
    Compare, CreateIssueRequest, CreatePrRequest, ForgeEvent, GlobalSearch, Issue, IssueComment,
    LineAnchor, MirrorPushRequest, MirrorPushResult, PullRequest, RepoInfo, RepoSearch,
    StatsReport, Tree, UpdateIssueRequest, UpdatePrRequest, UpdateProtectionRequest,
};
use crate::sse::{ConnectionState, StreamUpdate};

struct FetchGuard<'a> {
    store: &'a AnvilStore,
    target: Option<FetchTarget>,
    version: u64,
}

impl<'a> FetchGuard<'a> {
    fn start(store: &'a AnvilStore, target: FetchTarget) -> Self {
        let version = store.start_fetch(&target);
        Self {
            store,
            target: Some(target),
            version,
        }
    }

    const fn version(&self) -> u64 {
        self.version
    }

    fn finish(mut self, action: Action) {
        self.target = None;
        let _ = self.store.dispatch(action);
    }
}

impl Drop for FetchGuard<'_> {
    fn drop(&mut self) {
        if let Some(target) = self.target.take() {
            let _ = self.store.dispatch(Action::FetchCancelled {
                target,
                version: self.version,
            });
        }
    }
}

/// Async stateful controller wiring [`AnvilClient`], [`AppState`], and live state notifications.
#[derive(Clone)]
pub struct AnvilStore {
    client: AnvilClient,
    state: Arc<RwLock<AppState>>,
    revision_tx: Arc<watch::Sender<u64>>,
}

impl std::fmt::Debug for AnvilStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AnvilStore")
            .field("client", &self.client)
            .field("revision", &self.read_state(|s| s.revision))
            .finish_non_exhaustive()
    }
}

impl AnvilStore {
    /// Creates a store backed by `client` and an initial empty [`AppState`].
    #[must_use]
    pub fn new(client: AnvilClient) -> Self {
        let (revision_tx, _) = watch::channel(0);
        Self {
            client,
            state: Arc::new(RwLock::new(AppState::default())),
            revision_tx: Arc::new(revision_tx),
        }
    }

    /// Underlying HTTP/SSE client.
    #[must_use]
    pub const fn client(&self) -> &AnvilClient {
        &self.client
    }

    /// Projects a value directly from the locked [`AppState`] without cloning unrelated caches.
    pub fn read_state<R>(&self, f: impl FnOnce(&AppState) -> R) -> R {
        let guard = self.state.read().unwrap_or_else(PoisonError::into_inner);
        f(&guard)
    }

    /// Cloned snapshot of the full [`AppState`]. Prefer [`Self::read_state`] when only a subset of fields is needed.
    #[must_use]
    pub fn snapshot(&self) -> AppState {
        self.read_state(Clone::clone)
    }

    /// Subscribes to monotonic state revision notifications (fires whenever [`dispatch`] mutates state).
    #[must_use]
    pub fn subscribe(&self) -> watch::Receiver<u64> {
        self.revision_tx.subscribe()
    }

    fn publish_revision(&self, revision: u64) {
        let _ = self.revision_tx.send_if_modified(|current| {
            if revision > *current {
                *current = revision;
                true
            } else {
                false
            }
        });
    }

    /// Dispatches a pure [`Action`] through [`reduce`] and notifies subscribers when state changes.
    pub fn dispatch(&self, action: Action) -> Vec<Effect> {
        let (revision, effects) = {
            let mut guard = self.state.write().unwrap_or_else(PoisonError::into_inner);
            let effects = reduce(&mut guard, action);
            (guard.revision, effects)
        };
        self.publish_revision(revision);
        effects
    }

    fn start_fetch(&self, target: &FetchTarget) -> u64 {
        let (revision, version) = {
            let mut guard = self.state.write().unwrap_or_else(PoisonError::into_inner);
            guard.revision = guard.revision.saturating_add(1);
            let version = begin_fetch(&mut guard, target);
            (guard.revision, version)
        };
        self.publish_revision(revision);
        version
    }

    /// Loads repositories and updates `AppState.repos`.
    pub async fn refresh_repos(&self) -> Result<Vec<RepoInfo>, ClientError> {
        let guard = FetchGuard::start(self, FetchTarget::Repos);
        let res = self.client.list_repos().await;
        let version = guard.version();
        guard.finish(Action::ReposLoaded {
            version,
            result: res.clone().map_err(|e| e.to_string()),
        });
        res
    }

    /// Detects server capabilities (including `/stats`), updates `AppState.capabilities` and returns it; features the check could not decide keep their last known support.
    pub async fn detect_capabilities(&self) -> Capabilities {
        let repos = self.read_state(|s| s.repos.data.clone().unwrap_or_default());
        let caps = self.client.detect_capabilities(&repos).await;
        self.dispatch(Action::CapabilitiesDetected(caps));
        self.read_state(|s| s.capabilities.clone())
    }

    async fn recheck_undecided_capabilities(&self) -> Infallible {
        let mut revisions = self.subscribe();
        let mut attempt = 0;
        loop {
            if self.read_state(|s| s.capabilities.is_settled()) {
                attempt = 0;
                if revisions.changed().await.is_err() {
                    std::future::pending::<()>().await;
                }
                continue;
            }
            self.client.capability_recheck_pause(attempt).await;
            attempt = attempt.saturating_add(1);
            let (known, repos) = self.read_state(|s| {
                let repos = s.repos.data.clone().unwrap_or_default();
                (s.capabilities.clone(), repos)
            });
            if known.is_settled() {
                continue;
            }
            let caps = self.client.recheck_capabilities(&known, &repos).await;
            if self.read_state(|s| s.capabilities == known) {
                self.dispatch(Action::CapabilitiesDetected(caps));
            }
        }
    }

    /// Loads forge events and updates `AppState.events[(repo, limit)]`.
    pub async fn refresh_events(
        &self,
        repo: Option<&str>,
        limit: usize,
    ) -> Result<Vec<ForgeEvent>, ClientError> {
        let key = EventsKey {
            repo: repo.filter(|r| !r.is_empty()).map(str::to_owned),
            limit,
        };
        let guard = FetchGuard::start(self, FetchTarget::Events { key: key.clone() });
        let res = self.client.list_events(repo, limit).await;
        let version = guard.version();
        guard.finish(Action::EventsLoaded {
            key,
            version,
            result: res.clone().map_err(|e| e.to_string()),
        });
        res
    }

    /// Loads branches for `repo`.
    pub async fn load_branches(&self, repo: &str) -> Result<Vec<Branch>, ClientError> {
        let guard = FetchGuard::start(
            self,
            FetchTarget::Branches {
                repo: repo.to_owned(),
            },
        );
        let res = self.client.list_branches(repo).await;
        let version = guard.version();
        guard.finish(Action::BranchesLoaded {
            repo: repo.to_owned(),
            version,
            result: res.clone().map_err(|e| e.to_string()),
        });
        res
    }

    /// Loads issues for `repo` under the `open_only` filter slot.
    pub async fn load_issues(
        &self,
        repo: &str,
        open_only: bool,
    ) -> Result<Vec<Issue>, ClientError> {
        let guard = FetchGuard::start(
            self,
            FetchTarget::Issues {
                repo: repo.to_owned(),
                open_only,
            },
        );
        let res = self.client.list_issues(repo, open_only).await;
        let version = guard.version();
        guard.finish(Action::IssuesLoaded {
            repo: repo.to_owned(),
            open_only,
            version,
            result: res.clone().map_err(|e| e.to_string()),
        });
        res
    }

    /// Loads one issue and updates `issue_details[number].issue`.
    pub async fn load_issue(&self, repo: &str, number: u64) -> Result<Issue, ClientError> {
        let guard = FetchGuard::start(
            self,
            FetchTarget::IssueDetail {
                repo: repo.to_owned(),
                number,
            },
        );
        let res = self.client.get_issue(repo, number).await;
        let version = guard.version();
        guard.finish(Action::IssueDetailLoaded {
            repo: repo.to_owned(),
            number,
            version,
            result: res.clone().map_err(|e| e.to_string()),
        });
        res
    }

    /// Loads comments on an issue.
    pub async fn load_issue_comments(
        &self,
        repo: &str,
        number: u64,
    ) -> Result<Vec<IssueComment>, ClientError> {
        let guard = FetchGuard::start(
            self,
            FetchTarget::IssueComments {
                repo: repo.to_owned(),
                number,
            },
        );
        let res = self.client.list_issue_comments(repo, number).await;
        let version = guard.version();
        guard.finish(Action::IssueCommentsLoaded {
            repo: repo.to_owned(),
            number,
            version,
            result: res.clone().map_err(|e| e.to_string()),
        });
        res
    }

    /// Creates an issue and dispatches [`Action::IssueMutated`].
    pub async fn create_issue(
        &self,
        repo: &str,
        req: &CreateIssueRequest,
    ) -> Result<Issue, ClientError> {
        let issue = self.client.create_issue(repo, req).await?;
        self.dispatch(Action::IssueMutated {
            repo: repo.to_owned(),
            issue: issue.clone(),
        });
        Ok(issue)
    }

    /// Updates an issue and dispatches [`Action::IssueMutated`].
    pub async fn update_issue(
        &self,
        repo: &str,
        number: u64,
        patch: &UpdateIssueRequest,
    ) -> Result<Issue, ClientError> {
        let issue = self.client.update_issue(repo, number, patch).await?;
        self.dispatch(Action::IssueMutated {
            repo: repo.to_owned(),
            issue: issue.clone(),
        });
        Ok(issue)
    }

    /// Posts a comment on an issue and dispatches [`Action::IssueCommentAdded`].
    pub async fn create_issue_comment(
        &self,
        repo: &str,
        number: u64,
        body: &str,
    ) -> Result<IssueComment, ClientError> {
        let comment = self.client.create_issue_comment(repo, number, body).await?;
        self.dispatch(Action::IssueCommentAdded {
            repo: repo.to_owned(),
            number,
            comment: comment.clone(),
        });
        Ok(comment)
    }

    /// Loads pull requests for `repo` under the `open_only` filter slot.
    pub async fn load_prs(
        &self,
        repo: &str,
        open_only: bool,
    ) -> Result<Vec<PullRequest>, ClientError> {
        let guard = FetchGuard::start(
            self,
            FetchTarget::Prs {
                repo: repo.to_owned(),
                open_only,
            },
        );
        let res = self.client.list_prs(repo, open_only).await;
        let version = guard.version();
        guard.finish(Action::PrsLoaded {
            repo: repo.to_owned(),
            open_only,
            version,
            result: res.clone().map_err(|e| e.to_string()),
        });
        res
    }

    /// Loads one pull request.
    pub async fn load_pr(&self, repo: &str, number: u64) -> Result<PullRequest, ClientError> {
        let guard = FetchGuard::start(
            self,
            FetchTarget::PrDetail {
                repo: repo.to_owned(),
                number,
            },
        );
        let res = self.client.get_pr(repo, number).await;
        let version = guard.version();
        guard.finish(Action::PrDetailLoaded {
            repo: repo.to_owned(),
            number,
            version,
            result: res.clone().map_err(|e| e.to_string()),
        });
        res
    }

    /// Loads and parses a pull request's unified diff.
    pub async fn load_pr_diff(
        &self,
        repo: &str,
        number: u64,
    ) -> Result<(String, Vec<DiffFile>), ClientError> {
        let guard = FetchGuard::start(
            self,
            FetchTarget::PrDiff {
                repo: repo.to_owned(),
                number,
            },
        );
        let res = self.client.get_pr_diff(repo, number).await;
        let version = guard.version();
        guard.finish(Action::PrDiffLoaded {
            repo: repo.to_owned(),
            number,
            version,
            result: res.clone().map_err(|e| e.to_string()),
        });
        let raw = res?;
        let files = parse_diff(&raw);
        Ok((raw, files))
    }

    /// Loads PR comments.
    pub async fn load_pr_comments(
        &self,
        repo: &str,
        number: u64,
    ) -> Result<Vec<IssueComment>, ClientError> {
        let guard = FetchGuard::start(
            self,
            FetchTarget::PrComments {
                repo: repo.to_owned(),
                number,
            },
        );
        let res = self.client.list_pr_comments(repo, number).await;
        let version = guard.version();
        guard.finish(Action::PrCommentsLoaded {
            repo: repo.to_owned(),
            number,
            version,
            result: res.clone().map_err(|e| e.to_string()),
        });
        res
    }

    /// Loads commit checks for `(repo, sha)` and stores them under `repo_states[repo].checks[sha]`.
    pub async fn load_checks(&self, repo: &str, sha: &str) -> Result<Vec<CheckRun>, ClientError> {
        let guard = FetchGuard::start(
            self,
            FetchTarget::Checks {
                repo: repo.to_owned(),
                sha: sha.to_owned(),
            },
        );
        let res = self.client.list_checks(repo, sha).await;
        let version = guard.version();
        guard.finish(Action::ChecksLoaded {
            repo: repo.to_owned(),
            sha: sha.to_owned(),
            version,
            result: res.clone().map_err(|e| e.to_string()),
        });
        res
    }

    /// Creates a PR and dispatches [`Action::PrMutated`].
    pub async fn create_pr(
        &self,
        repo: &str,
        req: &CreatePrRequest,
    ) -> Result<PullRequest, ClientError> {
        let pr = self.client.create_pr(repo, req).await?;
        self.dispatch(Action::PrMutated {
            repo: repo.to_owned(),
            pr: pr.clone(),
        });
        Ok(pr)
    }

    /// Updates a PR and dispatches [`Action::PrMutated`].
    pub async fn update_pr(
        &self,
        repo: &str,
        number: u64,
        patch: &UpdatePrRequest,
    ) -> Result<PullRequest, ClientError> {
        let pr = self.client.update_pr(repo, number, patch).await?;
        self.dispatch(Action::PrMutated {
            repo: repo.to_owned(),
            pr: pr.clone(),
        });
        Ok(pr)
    }

    /// Posts a general or inline PR comment and dispatches [`Action::PrCommentAdded`].
    pub async fn create_pr_comment(
        &self,
        repo: &str,
        number: u64,
        body: &str,
        anchor: Option<&LineAnchor>,
    ) -> Result<IssueComment, ClientError> {
        let comment = self
            .client
            .create_pr_comment(repo, number, body, anchor)
            .await?;
        self.dispatch(Action::PrCommentAdded {
            repo: repo.to_owned(),
            number,
            comment: comment.clone(),
        });
        Ok(comment)
    }

    /// Merges a PR at `expected_head` and dispatches [`Action::PrMerged`], or [`Action::PrHeadChanged`] when the head has moved.
    pub async fn merge_pr(
        &self,
        repo: &str,
        number: u64,
        expected_head: &str,
        confirmation: &MergeConfirmation,
    ) -> Result<PullRequest, ClientError> {
        let merged = self
            .client
            .merge_pr(repo, number, expected_head, confirmation)
            .await;
        if merged == Err(ClientError::HeadChanged) {
            self.dispatch(Action::PrHeadChanged {
                repo: repo.to_owned(),
                number,
            });
        }
        let pr = merged?;
        self.dispatch(Action::PrMerged {
            repo: repo.to_owned(),
            pr: pr.clone(),
        });
        Ok(pr)
    }

    /// Executes one-click promotion and dispatches [`Action::PrMerged`].
    pub async fn promote(
        &self,
        repo: &str,
        confirmation: &MergeConfirmation,
        commits: &[CommitSummary],
        pair: &PromotionPair,
        on_step: impl FnMut(PromotionStep),
    ) -> Result<PullRequest, ClientError> {
        let pr = self
            .client
            .promote(repo, confirmation, commits, pair, on_step)
            .await?;
        self.dispatch(Action::PrMerged {
            repo: repo.to_owned(),
            pr: pr.clone(),
        });
        Ok(pr)
    }

    /// Loads branch protection settings for `repo`.
    pub async fn load_protection(&self, repo: &str) -> Result<BranchProtection, ClientError> {
        let guard = FetchGuard::start(
            self,
            FetchTarget::Protection {
                repo: repo.to_owned(),
            },
        );
        let res = self.client.get_protection(repo).await;
        let version = guard.version();
        guard.finish(Action::ProtectionLoaded {
            repo: repo.to_owned(),
            version,
            result: res.clone().map_err(|e| e.to_string()),
        });
        res
    }

    /// Updates branch protection settings and dispatches [`Action::ProtectionUpdated`].
    pub async fn update_protection(
        &self,
        repo: &str,
        patch: &UpdateProtectionRequest,
    ) -> Result<BranchProtection, ClientError> {
        let protection = self.client.update_protection(repo, patch).await?;
        self.dispatch(Action::ProtectionUpdated {
            repo: repo.to_owned(),
            protection: protection.clone(),
        });
        Ok(protection)
    }

    /// Runs a leak-checked mirror push and dispatches [`Action::MirrorPushed`].
    pub async fn mirror_push(
        &self,
        repo: &str,
        req: &MirrorPushRequest,
    ) -> Result<MirrorPushResult, ClientError> {
        let result = self.client.mirror_push(repo, req).await?;
        self.dispatch(Action::MirrorPushed {
            repo: repo.to_owned(),
            branch: req.branch.clone(),
            sha: result.sha.clone(),
        });
        Ok(result)
    }

    /// Loads a git tree directory listing.
    pub async fn load_tree(&self, repo: &str, ref_and_path: &str) -> Result<Tree, ClientError> {
        let guard = FetchGuard::start(
            self,
            FetchTarget::Tree {
                repo: repo.to_owned(),
                key: ref_and_path.to_owned(),
            },
        );
        let res = self.client.get_tree(repo, ref_and_path).await;
        let version = guard.version();
        guard.finish(Action::TreeLoaded {
            repo: repo.to_owned(),
            key: ref_and_path.to_owned(),
            version,
            result: res.clone().map_err(|e| e.to_string()),
        });
        res
    }

    /// Loads a git blob file.
    pub async fn load_blob(&self, repo: &str, ref_and_path: &str) -> Result<Blob, ClientError> {
        let guard = FetchGuard::start(
            self,
            FetchTarget::Blob {
                repo: repo.to_owned(),
                key: ref_and_path.to_owned(),
            },
        );
        let res = self.client.get_blob(repo, ref_and_path).await;
        let version = guard.version();
        guard.finish(Action::BlobLoaded {
            repo: repo.to_owned(),
            key: ref_and_path.to_owned(),
            version,
            result: res.clone().map_err(|e| e.to_string()),
        });
        res
    }

    /// Loads a commit log page keyed by `(git_ref, skip, limit)`.
    pub async fn load_commits(
        &self,
        repo: &str,
        git_ref: &str,
        skip: usize,
        limit: usize,
    ) -> Result<CommitLog, ClientError> {
        let key = CommitLogKey {
            git_ref: git_ref.to_owned(),
            skip,
            limit,
        };
        let guard = FetchGuard::start(
            self,
            FetchTarget::Commits {
                repo: repo.to_owned(),
                key: key.clone(),
            },
        );
        let res = self.client.list_commits(repo, git_ref, skip, limit).await;
        let version = guard.version();
        guard.finish(Action::CommitsLoaded {
            repo: repo.to_owned(),
            key,
            version,
            result: res.clone().map_err(|e| e.to_string()),
        });
        res
    }

    /// Loads an immutable commit detail by SHA.
    pub async fn load_commit(&self, repo: &str, sha: &str) -> Result<CommitDetail, ClientError> {
        let guard = FetchGuard::start(
            self,
            FetchTarget::CommitDetail {
                repo: repo.to_owned(),
                sha: sha.to_owned(),
            },
        );
        let res = self.client.get_commit(repo, sha).await;
        let version = guard.version();
        guard.finish(Action::CommitDetailLoaded {
            repo: repo.to_owned(),
            sha: sha.to_owned(),
            version,
            result: res.clone().map_err(|e| e.to_string()),
        });
        res
    }

    /// Loads a branch comparison.
    pub async fn load_compare(
        &self,
        repo: &str,
        base: &str,
        head: &str,
        three_dot: bool,
    ) -> Result<Compare, ClientError> {
        let sep = if three_dot { "..." } else { ".." };
        let key = format!("{base}{sep}{head}");
        let guard = FetchGuard::start(
            self,
            FetchTarget::Compare {
                repo: repo.to_owned(),
                key: key.clone(),
            },
        );
        let res = self.client.compare(repo, base, head, three_dot).await;
        let version = guard.version();
        guard.finish(Action::CompareLoaded {
            repo: repo.to_owned(),
            key,
            version,
            result: res.clone().map_err(|e| e.to_string()),
        });
        res
    }

    /// Loads code stats for `git_ref` (or the default branch when `None` / empty, stored under the `""` key so it stays distinct from an explicit `"HEAD"` ref request).
    pub async fn load_stats(
        &self,
        repo: &str,
        git_ref: Option<&str>,
    ) -> Result<StatsReport, ClientError> {
        let key = git_ref.filter(|r| !r.is_empty()).unwrap_or("").to_owned();
        let guard = FetchGuard::start(
            self,
            FetchTarget::Stats {
                repo: repo.to_owned(),
                git_ref: key.clone(),
            },
        );
        let res = self.client.get_stats(repo, git_ref).await;
        let version = guard.version();
        guard.finish(Action::StatsLoaded {
            repo: repo.to_owned(),
            git_ref: key,
            version,
            result: res.clone().map_err(|e| e.to_string()),
        });
        res
    }

    /// Runs a single-repo code search and updates `AppState.searches[key]`.
    pub async fn search_repo(
        &self,
        repo: &str,
        query: &str,
        git_ref: Option<&str>,
        limit: Option<usize>,
    ) -> Result<RepoSearch, ClientError> {
        let key = SearchKey {
            repo: Some(repo.to_owned()),
            query: query.to_owned(),
            git_ref: git_ref.filter(|r| !r.is_empty()).map(str::to_owned),
            limit,
        };
        let guard = FetchGuard::start(self, FetchTarget::Search { key: key.clone() });
        let res = self.client.search_repo(repo, query, git_ref, limit).await;
        let version = guard.version();
        guard.finish(Action::SearchLoaded {
            key,
            version,
            result: res
                .clone()
                .map(SearchResult::Repo)
                .map_err(|e| e.to_string()),
        });
        res
    }

    /// Runs a cross-repo code search and updates `AppState.searches[key]`.
    pub async fn search_all(
        &self,
        query: &str,
        limit: Option<usize>,
    ) -> Result<GlobalSearch, ClientError> {
        let key = SearchKey {
            repo: None,
            query: query.to_owned(),
            git_ref: None,
            limit,
        };
        let guard = FetchGuard::start(self, FetchTarget::Search { key: key.clone() });
        let res = self.client.search_all(query, limit).await;
        let version = guard.version();
        guard.finish(Action::SearchLoaded {
            key,
            version,
            result: res
                .clone()
                .map(SearchResult::Global)
                .map_err(|e| e.to_string()),
        });
        res
    }

    /// Runs the live `/api/v1/stream` SSE loop, feeding every state transition and update through the reducer while forwarding them to optional callbacks.
    pub async fn run_stream(
        &self,
        cancel: watch::Receiver<bool>,
        mut on_state: impl FnMut(ConnectionState),
        mut on_update: impl FnMut(StreamUpdate),
    ) -> Result<(), ClientError> {
        let stream = self.client.run_stream(
            cancel,
            |conn_state| {
                self.dispatch(Action::ConnectionChanged(conn_state));
                on_state(conn_state);
            },
            |update| {
                self.dispatch(Action::StreamUpdateReceived(update.clone()));
                on_update(update);
            },
        );
        tokio::select! {
            biased;
            ended = stream => ended,
            never = self.recheck_undecided_capabilities() => match never {},
        }
    }
}
