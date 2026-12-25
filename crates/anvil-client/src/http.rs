use std::borrow::Cow;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

#[cfg(not(target_arch = "wasm32"))]
use reqwest::Method;
#[cfg(not(target_arch = "wasm32"))]
use reqwest::header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use tokio::sync::watch;

use crate::diff::{DiffFile, parse_diff};
use crate::error::ClientError;
use crate::helpers::{
    MergeConfirmation, PromotionPair, PromotionStep, build_promotion_pr_request, open_promotion_pr,
};
use crate::image::{ImageCache, SvgImage};
use crate::markdown::MdImage;
use crate::models::{
    BASE_CAPABILITIES, Blob, Branch, BranchProtection, Capabilities, CheckRun, CommitDetail,
    CommitLog, CommitSummary, Compare, CreateIssueRequest, CreatePrRequest, ForgeEvent,
    GlobalSearch, Health, Issue, IssueComment, LineAnchor, MirrorPushRequest, MirrorPushResult,
    PrDiffResponse, PullRequest, RepoInfo, RepoSearch, StatsReport, Tree, UpdateIssueRequest,
    UpdatePrRequest, UpdateProtectionRequest,
};
#[cfg(not(target_arch = "wasm32"))]
use crate::sse::SseParser;
use crate::sse::{ConnectionState, StreamUpdate};

pub(crate) const API_PREFIX: &str = "/api/v1";
const DEFAULT_ACTOR: &str = "ui";
const DEFAULT_TIMEOUT_MS: u64 = 30_000;
const DEFAULT_RETRY_BASE_MS: u64 = 1_000;
const DEFAULT_RETRY_MAX_MS: u64 = 30_000;
const MIN_RETRY_MS: u64 = 50;
const DEFAULT_MAX_BODY_BYTES: usize = 16 * 1024 * 1024;
const CAP_PROBE_LIMIT: usize = 3;
pub(crate) const REFUSAL_BODY_CAP: usize = 64 * 1024;
#[cfg(not(target_arch = "wasm32"))]
const REFUSAL_READ_BUDGET: Duration = Duration::from_secs(5);
#[cfg(target_arch = "wasm32")]
pub(crate) const REFUSAL_READ_BUDGET_MS: u64 = 5_000;
const MAX_PLAIN_ERROR_CHARS: usize = 512;

enum Probe {
    Decided(bool),
    Missing,
    Failed,
}

impl Probe {
    const fn decided(self) -> Option<bool> {
        match self {
            Self::Decided(found) => Some(found),
            Self::Missing | Self::Failed => None,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum HttpMethod {
    #[cfg_attr(
        not(target_arch = "wasm32"),
        allow(dead_code, reason = "used by wasm32 fetch transport")
    )]
    Get,
    Post,
    Patch,
}

impl HttpMethod {
    #[cfg(target_arch = "wasm32")]
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
            Self::Patch => "PATCH",
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    const fn into_reqwest(self) -> Method {
        match self {
            Self::Get => Method::GET,
            Self::Post => Method::POST,
            Self::Patch => Method::PATCH,
        }
    }
}

/// Configuration for [`AnvilClient`].
#[derive(Clone, PartialEq, Eq)]
pub struct ClientConfig {
    /// Base URL of the Anvil server (e.g. `http://127.0.0.1:4100` or `https://anvil.example.com`).
    pub base_url: String,
    /// Actor/author identity sent on writes (defaults to `"ui"`).
    pub actor: String,
    /// Optional Bearer token sent in `Authorization` headers when Anvil is behind an auth proxy.
    pub token: Option<String>,
    /// Per-request timeout for plain REST calls in milliseconds.
    pub timeout_ms: u64,
    /// Initial reconnect backoff for `/api/v1/stream` in milliseconds.
    pub retry_base_ms: u64,
    /// Maximum reconnect backoff for `/api/v1/stream` in milliseconds.
    pub retry_max_ms: u64,
    /// Maximum HTTP response body bytes accepted on plain REST calls.
    pub max_body_bytes: usize,
}

impl std::fmt::Debug for ClientConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClientConfig")
            .field("base_url", &self.base_url)
            .field("actor", &self.actor)
            .field("token", &self.token.as_ref().map(|_| "[REDACTED]"))
            .field("timeout_ms", &self.timeout_ms)
            .field("retry_base_ms", &self.retry_base_ms)
            .field("retry_max_ms", &self.retry_max_ms)
            .field("max_body_bytes", &self.max_body_bytes)
            .finish()
    }
}

impl ClientConfig {
    /// Creates a config targeting `base_url` with sensible defaults.
    #[must_use]
    pub fn new(base_url: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into(),
            actor: DEFAULT_ACTOR.to_owned(),
            token: None,
            timeout_ms: DEFAULT_TIMEOUT_MS,
            retry_base_ms: DEFAULT_RETRY_BASE_MS,
            retry_max_ms: DEFAULT_RETRY_MAX_MS,
            max_body_bytes: DEFAULT_MAX_BODY_BYTES,
        }
    }
}

/// Pure-Rust typed HTTP + SSE client over Anvil's `/api/v1` API.
#[derive(Clone)]
pub struct AnvilClient {
    #[cfg(not(target_arch = "wasm32"))]
    http: reqwest::Client,
    base_url: String,
    actor: Arc<Mutex<String>>,
    token: Arc<Mutex<Option<String>>>,
    timeout: Duration,
    retry_base: Duration,
    retry_max: Duration,
    max_body_bytes: usize,
    images: ImageCache,
}

impl std::fmt::Debug for AnvilClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AnvilClient")
            .field("base_url", &self.base_url)
            .field("actor", &self.actor())
            .field("has_token", &self.token().is_some())
            .finish_non_exhaustive()
    }
}

impl AnvilClient {
    /// Validates `config.base_url` and constructs a new client.
    pub fn new(config: ClientConfig) -> Result<Self, ClientError> {
        let normalized_url = validate_base_url(&config.base_url)?;
        let timeout = Duration::from_millis(config.timeout_ms.max(100));
        let retry_base = Duration::from_millis(config.retry_base_ms.max(MIN_RETRY_MS));
        let retry_max = Duration::from_millis(config.retry_max_ms).max(retry_base);
        #[cfg(not(target_arch = "wasm32"))]
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(10))
            .read_timeout(timeout.max(Duration::from_secs(60)))
            .build()
            .map_err(|e| ClientError::Local {
                message: e.to_string(),
            })?;
        let actor = if config.actor.trim().is_empty() {
            DEFAULT_ACTOR.to_owned()
        } else {
            config.actor
        };
        Ok(Self {
            #[cfg(not(target_arch = "wasm32"))]
            http,
            base_url: normalized_url,
            actor: Arc::new(Mutex::new(actor)),
            token: Arc::new(Mutex::new(config.token.filter(|t| !t.is_empty()))),
            timeout,
            retry_base,
            retry_max,
            max_body_bytes: config.max_body_bytes.max(1024),
            images: ImageCache::default(),
        })
    }

    /// Configured per-request REST timeout in milliseconds (minimum 100 ms).
    #[must_use]
    pub fn timeout_ms(&self) -> u64 {
        u64::try_from(self.timeout.as_millis()).unwrap_or(u64::MAX)
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) const fn max_body_bytes(&self) -> usize {
        self.max_body_bytes
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn retry_base_ms(&self) -> u64 {
        u64::try_from(self.retry_base.as_millis()).unwrap_or(u64::MAX)
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn retry_max_ms(&self) -> u64 {
        u64::try_from(self.retry_max.as_millis()).unwrap_or(u64::MAX)
    }

    /// Normalized base server URL (without trailing slash or `/api/v1`).
    #[must_use]
    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// Current actor/author identity used for write endpoints.
    #[must_use]
    pub fn actor(&self) -> String {
        self.actor
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Updates the actor/author identity used for future write endpoints.
    pub fn set_actor(&self, actor: impl Into<String>) {
        let next = actor.into();
        let value = if next.trim().is_empty() {
            DEFAULT_ACTOR.to_owned()
        } else {
            next
        };
        *self.actor.lock().unwrap_or_else(PoisonError::into_inner) = value;
    }

    /// Current optional Bearer token.
    #[must_use]
    pub fn token(&self) -> Option<String> {
        self.token
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Replaces or clears the optional Bearer token.
    pub fn set_token(&self, token: Option<String>) {
        *self.token.lock().unwrap_or_else(PoisonError::into_inner) =
            token.filter(|t| !t.is_empty());
    }

    /// `GET /api/v1/health`.
    pub async fn health(&self) -> Result<Health, ClientError> {
        self.get_json("/health").await
    }

    /// Detects server capabilities from `/api/v1/health` `features`, falling back to probing `browse`, `protection` and `stats` against up to three of `repos` (loaded first when empty).
    pub async fn detect_capabilities(&self, repos: &[RepoInfo]) -> Capabilities {
        self.recheck_capabilities(&Capabilities::undecided(), repos)
            .await
    }

    /// Repeats [`Self::detect_capabilities`] for the features `known` left unknown and keeps every answer it already has.
    pub async fn recheck_capabilities(
        &self,
        known: &Capabilities,
        repos: &[RepoInfo],
    ) -> Capabilities {
        if let Some(caps) = self.health_capabilities().await {
            return caps;
        }
        let repos = self.repos_to_probe(Some(repos)).await;
        let stats_fut = async {
            match known.answer("stats") {
                None => self.probe_stats(&repos).await,
                decided => decided,
            }
        };
        let ((browse, protection), stats) = tokio::join!(
            self.probe_missing_caps(&repos, known.answer("browse"), known.answer("protection")),
            stats_fut,
        );
        let mut caps = probed_caps(browse, protection);
        caps.settle("stats", stats);
        caps.or_known(known)
    }

    /// Detects `browse` and `protection`, probing `prefer_repo` first (avoiding `/api/v1/repos` on single-repo deep links) and falling back to `cached_repos` or `list_repos()` when it is inconclusive; `stats` stays unknown until [`Self::detect_stats_for`].
    pub async fn detect_capabilities_for(
        &self,
        prefer_repo: Option<&str>,
        cached_repos: Option<&[RepoInfo]>,
    ) -> Capabilities {
        if let Some(caps) = self.health_capabilities().await {
            return caps;
        }

        let (mut browse, mut protection) = match prefer_repo.filter(|r| !r.is_empty()) {
            Some(repo) => {
                let (b, p) = tokio::join!(
                    self.probe_one(repo, false, || self.list_branches(repo)),
                    self.probe_one(repo, false, || self.get_protection(repo)),
                );
                (b.decided(), p.decided())
            }
            None => (None, None),
        };

        if browse.is_none() || protection.is_none() {
            let repos = self.repos_to_probe(cached_repos).await;
            (browse, protection) = self.probe_missing_caps(&repos, browse, protection).await;
        }

        probed_caps(browse, protection)
    }

    async fn health_capabilities(&self) -> Option<Capabilities> {
        let health = self.health().await.ok()?;
        let listed = health.features?;
        let mut features: Vec<String> = BASE_CAPABILITIES.iter().map(|s| (*s).to_owned()).collect();
        features.extend(listed);
        Some(Capabilities::new(features, true))
    }

    async fn repos_to_probe<'a>(&self, cached: Option<&'a [RepoInfo]>) -> Cow<'a, [RepoInfo]> {
        match cached.filter(|list| !list.is_empty()) {
            Some(list) => Cow::Borrowed(list),
            None => Cow::Owned(self.list_repos().await.unwrap_or_default()),
        }
    }

    async fn probe_missing_caps(
        &self,
        repos: &[RepoInfo],
        browse: Option<bool>,
        protection: Option<bool>,
    ) -> (Option<bool>, Option<bool>) {
        let browse_fut = async {
            if browse.is_some() {
                return browse;
            }
            self.probe_route(repos, false, |r| async move {
                self.list_branches(&r.name).await
            })
            .await
        };
        let protection_fut = async {
            if protection.is_some() {
                return protection;
            }
            self.probe_route(repos, false, |r| async move {
                self.get_protection(&r.name).await
            })
            .await
        };
        tokio::join!(browse_fut, protection_fut)
    }

    async fn probe_stats(&self, repos: &[RepoInfo]) -> Option<bool> {
        self.probe_route(repos, true, |r| async move {
            self.get_stats(&r.name, Some(&r.default_branch)).await
        })
        .await
    }

    /// Detects whether `/stats` is available, checking `prefer_repo` before touching `/repos`; `None` means the check could not decide.
    pub async fn detect_stats_for(
        &self,
        prefer_repo: Option<&str>,
        cached_repos: Option<&[RepoInfo]>,
        caps: &Capabilities,
    ) -> Option<bool> {
        if caps.is_listed() || caps.supports_stats() {
            return Some(caps.supports_stats());
        }
        if let Some(repo) = prefer_repo.filter(|r| !r.is_empty())
            && let Some(found) = self
                .probe_one(repo, true, || self.get_stats(repo, None))
                .await
                .decided()
        {
            return Some(found);
        }
        let repos = self.repos_to_probe(cached_repos).await;
        self.probe_stats(&repos).await
    }

    async fn probe_one<T, Fut>(
        &self,
        repo: &str,
        next_on_404: bool,
        call: impl FnOnce() -> Fut,
    ) -> Probe
    where
        Fut: std::future::Future<Output = Result<T, ClientError>>,
    {
        match call().await {
            Err(ClientError::Http { status: 404, .. }) if next_on_404 => Probe::Missing,
            Err(ClientError::Http { status: 404, .. }) => match self.list_prs(repo, true).await {
                Ok(_) => Probe::Decided(false),
                Err(ClientError::Http { .. }) => Probe::Missing,
                Err(_) => Probe::Failed,
            },
            Ok(_) | Err(ClientError::Http { .. }) => Probe::Decided(true),
            Err(_) => Probe::Failed,
        }
    }

    async fn probe_route<'a, T, Fut>(
        &'a self,
        repos: &'a [RepoInfo],
        next_on_404: bool,
        call: impl Fn(&'a RepoInfo) -> Fut,
    ) -> Option<bool>
    where
        Fut: std::future::Future<Output = Result<T, ClientError>>,
    {
        for repo in repos.iter().take(CAP_PROBE_LIMIT) {
            match self.probe_one(&repo.name, next_on_404, || call(repo)).await {
                Probe::Decided(found) => return Some(found),
                Probe::Failed => return None,
                Probe::Missing => {}
            }
        }
        (next_on_404 && !repos.is_empty()).then_some(false)
    }

    /// Waits before capability recheck number `attempt`, backing off like the live stream.
    pub async fn capability_recheck_pause(&self, attempt: u32) {
        let delay = self
            .retry_base
            .saturating_mul(2_u32.saturating_pow(attempt))
            .min(self.retry_max);
        #[cfg(not(target_arch = "wasm32"))]
        tokio::time::sleep(delay).await;
        #[cfg(target_arch = "wasm32")]
        crate::http_wasm::sleep_ms(u64::try_from(delay.as_millis()).unwrap_or(u64::MAX)).await;
    }

    /// `GET /api/v1/repos`.
    pub async fn list_repos(&self) -> Result<Vec<RepoInfo>, ClientError> {
        self.get_json("/repos").await
    }

    /// `GET /api/v1/events?limit={limit}&repo={repo}`.
    pub async fn list_events(
        &self,
        repo: Option<&str>,
        limit: usize,
    ) -> Result<Vec<ForgeEvent>, ClientError> {
        let mut path = format!("/events?limit={limit}");
        if let Some(name) = repo.filter(|r| !r.is_empty()) {
            path.push_str("&repo=");
            path.push_str(&encode_segment(name));
        }
        self.get_json(&path).await
    }

    /// `GET /api/v1/repos/{repo}/issues?open={open_only}`.
    pub async fn list_issues(
        &self,
        repo: &str,
        open_only: bool,
    ) -> Result<Vec<Issue>, ClientError> {
        let path = format!("{}/issues?open={open_only}", repo_prefix(repo)?);
        self.get_json(&path).await
    }

    /// `GET /api/v1/repos/{repo}/issues/{number}`.
    pub async fn get_issue(&self, repo: &str, number: u64) -> Result<Issue, ClientError> {
        let path = format!("{}/issues/{number}", repo_prefix(repo)?);
        self.get_json(&path).await
    }

    /// `POST /api/v1/repos/{repo}/issues`.
    pub async fn create_issue(
        &self,
        repo: &str,
        req: &CreateIssueRequest,
    ) -> Result<Issue, ClientError> {
        if req.title.trim().is_empty() {
            return Err(ClientError::InvalidInput {
                message: "issue title must not be empty".into(),
            });
        }
        let endpoint = format!("{}/issues", repo_prefix(repo)?);
        self.send_json(
            HttpMethod::Post,
            &endpoint,
            &CreateIssueWire {
                title: &req.title,
                body: &req.body,
                labels: &req.labels,
                actor: self.actor(),
            },
        )
        .await
    }

    /// `PATCH /api/v1/repos/{repo}/issues/{number}`.
    pub async fn update_issue(
        &self,
        repo: &str,
        number: u64,
        patch: &UpdateIssueRequest,
    ) -> Result<Issue, ClientError> {
        let mut body = Map::new();
        body.insert("actor".into(), Value::String(self.actor()));
        if let Some(title) = &patch.title {
            body.insert("title".into(), Value::String(title.clone()));
        }
        if let Some(text) = &patch.body {
            body.insert("body".into(), Value::String(text.clone()));
        }
        if let Some(state) = &patch.state {
            body.insert("state".into(), Value::String(state.clone()));
        }
        if let Some(labels) = &patch.labels {
            body.insert(
                "labels".into(),
                Value::Array(labels.iter().cloned().map(Value::String).collect()),
            );
        }
        let endpoint = format!("{}/issues/{number}", repo_prefix(repo)?);
        self.send_json(HttpMethod::Patch, &endpoint, &Value::Object(body))
            .await
    }

    /// `GET /api/v1/repos/{repo}/issues/{number}/comments`.
    pub async fn list_issue_comments(
        &self,
        repo: &str,
        number: u64,
    ) -> Result<Vec<IssueComment>, ClientError> {
        let path = format!("{}/issues/{number}/comments", repo_prefix(repo)?);
        self.get_json(&path).await
    }

    /// `POST /api/v1/repos/{repo}/issues/{number}/comments`.
    pub async fn create_issue_comment(
        &self,
        repo: &str,
        number: u64,
        body: &str,
    ) -> Result<IssueComment, ClientError> {
        if body.trim().is_empty() {
            return Err(ClientError::InvalidInput {
                message: "comment body must not be empty".into(),
            });
        }
        let endpoint = format!("{}/issues/{number}/comments", repo_prefix(repo)?);
        self.send_json(
            HttpMethod::Post,
            &endpoint,
            &CreateCommentWire {
                body,
                author: self.actor(),
            },
        )
        .await
    }

    /// `GET /api/v1/repos/{repo}/prs?open={open_only}`.
    pub async fn list_prs(
        &self,
        repo: &str,
        open_only: bool,
    ) -> Result<Vec<PullRequest>, ClientError> {
        let path = format!("{}/prs?open={open_only}", repo_prefix(repo)?);
        self.get_json(&path).await
    }

    /// `GET /api/v1/repos/{repo}/prs/{number}`.
    pub async fn get_pr(&self, repo: &str, number: u64) -> Result<PullRequest, ClientError> {
        let path = format!("{}/prs/{number}", repo_prefix(repo)?);
        self.get_json(&path).await
    }

    /// `POST /api/v1/repos/{repo}/prs`.
    pub async fn create_pr(
        &self,
        repo: &str,
        req: &CreatePrRequest,
    ) -> Result<PullRequest, ClientError> {
        req.validate()?;
        let endpoint = format!("{}/prs", repo_prefix(repo)?);
        self.send_json(
            HttpMethod::Post,
            &endpoint,
            &CreatePrWire {
                issue: req.issue,
                head_branch: &req.head_branch,
                base_branch: &req.base_branch,
                title: &req.title,
                body: &req.body,
                actor: self.actor(),
            },
        )
        .await
    }

    /// `PATCH /api/v1/repos/{repo}/prs/{number}`.
    pub async fn update_pr(
        &self,
        repo: &str,
        number: u64,
        patch: &UpdatePrRequest,
    ) -> Result<PullRequest, ClientError> {
        let patch = patch.validated()?;
        let mut body = Map::new();
        body.insert("actor".into(), Value::String(self.actor()));
        if let Some(title) = &patch.title {
            body.insert("title".into(), Value::String(title.clone()));
        }
        if let Some(text) = &patch.body {
            body.insert("body".into(), Value::String(text.clone()));
        }
        let endpoint = format!("{}/prs/{number}", repo_prefix(repo)?);
        self.send_json(HttpMethod::Patch, &endpoint, &Value::Object(body))
            .await
    }

    /// `GET /api/v1/repos/{repo}/prs/{number}/diff`.
    pub async fn get_pr_diff(&self, repo: &str, number: u64) -> Result<String, ClientError> {
        let path = format!("{}/prs/{number}/diff", repo_prefix(repo)?);
        let resp: PrDiffResponse = self.get_json(&path).await?;
        Ok(resp.diff)
    }

    /// Fetches and parses a PR's unified diff into structured files and hunks.
    pub async fn get_pr_diff_parsed(
        &self,
        repo: &str,
        number: u64,
    ) -> Result<(String, Vec<DiffFile>), ClientError> {
        let raw = self.get_pr_diff(repo, number).await?;
        let parsed = parse_diff(&raw);
        Ok((raw, parsed))
    }

    /// `GET /api/v1/repos/{repo}/prs/{number}/comments`.
    pub async fn list_pr_comments(
        &self,
        repo: &str,
        number: u64,
    ) -> Result<Vec<IssueComment>, ClientError> {
        let path = format!("{}/prs/{number}/comments", repo_prefix(repo)?);
        self.get_json(&path).await
    }

    /// `POST /api/v1/repos/{repo}/prs/{number}/comments` (general or inline diff line comment).
    pub async fn create_pr_comment(
        &self,
        repo: &str,
        number: u64,
        body: &str,
        anchor: Option<&LineAnchor>,
    ) -> Result<IssueComment, ClientError> {
        if body.trim().is_empty() {
            return Err(ClientError::InvalidInput {
                message: "comment body must not be empty".into(),
            });
        }
        if let Some(a) = anchor
            && (a.file_path.trim().is_empty() || a.line == 0)
        {
            return Err(ClientError::InvalidInput {
                message: "inline diff anchor requires non-empty file_path and line >= 1".into(),
            });
        }
        let endpoint = format!("{}/prs/{number}/comments", repo_prefix(repo)?);
        self.send_json(
            HttpMethod::Post,
            &endpoint,
            &CreatePrCommentWire {
                body,
                author: self.actor(),
                file_path: anchor.map(|a| a.file_path.as_str()),
                line: anchor.map(|a| a.line),
                side: anchor.map(|a| a.side.as_str()),
            },
        )
        .await
    }

    /// Merges the PR only while its head is still `expected_head`, the full commit the user was shown; otherwise returns [`ClientError::HeadChanged`].
    pub async fn merge_pr(
        &self,
        repo: &str,
        number: u64,
        expected_head: &str,
        confirmation: &MergeConfirmation,
    ) -> Result<PullRequest, ClientError> {
        let pr = self.get_pr(repo, number).await?;
        if pr.base_branch != confirmation.base_branch() {
            return Err(ClientError::InvalidInput {
                message: format!(
                    "merge confirmation was built for `{}`, but PR #{number} targets `{}`",
                    confirmation.base_branch(),
                    pr.base_branch
                ),
            });
        }
        pr.require_ready_for_merge()?;
        pr.require_head(expected_head)?;
        let merged = if confirmation.allow_main() {
            self.post_merge_pr(repo, number, confirmation).await
        } else {
            self.post_merge_reviewed(repo, number, expected_head, confirmation)
                .await
        };
        match merged {
            Err(err) if err.status() == Some(409) => Err(self
                .explain_conflict(repo, number, expected_head, err)
                .await),
            other => other,
        }
    }

    async fn post_merge_reviewed(
        &self,
        repo: &str,
        number: u64,
        expected_head: &str,
        confirmation: &MergeConfirmation,
    ) -> Result<PullRequest, ClientError> {
        let path = format!("{}/prs/{number}/merge-reviewed", repo_prefix(repo)?);
        let body = MergeReviewedWire {
            expected_head,
            actor: self.merge_actor(confirmation),
        };
        match self.send_json(HttpMethod::Post, &path, &body).await {
            Err(err) if err.is_not_found() => self.post_merge_pr(repo, number, confirmation).await,
            other => other,
        }
    }

    async fn explain_conflict(
        &self,
        repo: &str,
        number: u64,
        expected_head: &str,
        refusal: ClientError,
    ) -> ClientError {
        let moved = match self.get_pr(repo, number).await {
            Ok(fresh) => fresh.require_head(expected_head).is_err(),
            Err(_) => refusal.to_string().contains("head changed"),
        };
        if moved {
            ClientError::HeadChanged
        } else {
            refusal
        }
    }

    fn merge_actor(&self, confirmation: &MergeConfirmation) -> String {
        confirmation
            .actor()
            .map_or_else(|| self.actor(), str::to_owned)
    }

    async fn post_merge_pr(
        &self,
        repo: &str,
        number: u64,
        confirmation: &MergeConfirmation,
    ) -> Result<PullRequest, ClientError> {
        let mut body = Map::new();
        if confirmation.allow_main() {
            body.insert("allow_main".into(), Value::Bool(true));
        }
        body.insert(
            "actor".into(),
            Value::String(self.merge_actor(confirmation)),
        );
        let path = format!("{}/prs/{number}/merge", repo_prefix(repo)?);
        self.send_json(HttpMethod::Post, &path, &Value::Object(body))
            .await
    }

    /// One-click promotion (e.g. `staging` -> `main`): reuses the oldest open promotion PR or opens one from `commits`, validates its base/head branches, and merges it.
    pub async fn promote(
        &self,
        repo: &str,
        confirmation: &MergeConfirmation,
        commits: &[CommitSummary],
        pair: &PromotionPair,
        mut on_step: impl FnMut(PromotionStep),
    ) -> Result<PullRequest, ClientError> {
        if confirmation.base_branch() != pair.to {
            return Err(ClientError::InvalidInput {
                message: format!(
                    "merge confirmation was built for `{}`, not promotion target `{}`",
                    confirmation.base_branch(),
                    pair.to
                ),
            });
        }
        on_step(PromotionStep::Find);
        let open_prs = self.list_prs(repo, true).await?;
        let pr = if let Some(existing) = open_promotion_pr(&open_prs, pair) {
            existing.clone()
        } else {
            on_step(PromotionStep::Open);
            let req = build_promotion_pr_request(commits, pair);
            self.create_pr(repo, &req).await?
        };
        if pr.base_branch != pair.to || pr.head_branch != pair.from {
            return Err(ClientError::InvalidInput {
                message: format!(
                    "PR #{} is {} -> {}, not {} -> {}",
                    pr.number, pr.head_branch, pr.base_branch, pair.from, pair.to
                ),
            });
        }
        pr.require_ready_for_merge()?;
        on_step(PromotionStep::Merge {
            pr_number: pr.number,
        });
        let merged = self.post_merge_pr(repo, pr.number, confirmation).await?;
        on_step(PromotionStep::Done {
            pr_number: merged.number,
            merge_sha: merged.merge_sha.clone(),
        });
        Ok(merged)
    }

    /// `GET /api/v1/repos/{repo}/checks/{sha}`.
    pub async fn list_checks(&self, repo: &str, sha: &str) -> Result<Vec<CheckRun>, ClientError> {
        let path = format!(
            "{}/checks/{}",
            repo_prefix(repo)?,
            encode_path_segment("sha", sha)?
        );
        self.get_json(&path).await
    }

    /// `GET /api/v1/repos/{repo}/protection`.
    pub async fn get_protection(&self, repo: &str) -> Result<BranchProtection, ClientError> {
        let path = format!("{}/protection", repo_prefix(repo)?);
        self.get_json(&path).await
    }

    /// `PATCH /api/v1/repos/{repo}/protection`.
    pub async fn update_protection(
        &self,
        repo: &str,
        patch: &UpdateProtectionRequest,
    ) -> Result<BranchProtection, ClientError> {
        let mut body = Map::new();
        body.insert("actor".into(), Value::String(self.actor()));
        if let Some(branches) = &patch.protected_branches {
            body.insert(
                "protected_branches".into(),
                Value::Array(branches.iter().cloned().map(Value::String).collect()),
            );
        }
        if let Some(checks) = &patch.require_checks {
            body.insert(
                "require_checks".into(),
                Value::Array(checks.iter().cloned().map(Value::String).collect()),
            );
        }
        if let Some(reject) = patch.reject_co_authored_by {
            body.insert("reject_co_authored_by".into(), Value::Bool(reject));
        }
        let endpoint = format!("{}/protection", repo_prefix(repo)?);
        self.send_json(HttpMethod::Patch, &endpoint, &Value::Object(body))
            .await
    }

    /// `POST /api/v1/repos/{repo}/mirror`.  Always sends `leak_check: true`; the client never disables Anvil's secret leak check.
    pub async fn mirror_push(
        &self,
        repo: &str,
        req: &MirrorPushRequest,
    ) -> Result<MirrorPushResult, ClientError> {
        if req.remote_url.trim().is_empty() || req.branch.trim().is_empty() {
            return Err(ClientError::InvalidInput {
                message: "mirror push requires non-empty remote_url and branch".into(),
            });
        }
        let endpoint = format!("{}/mirror", repo_prefix(repo)?);
        self.send_json(
            HttpMethod::Post,
            &endpoint,
            &MirrorPushWire {
                remote_url: &req.remote_url,
                branch: &req.branch,
                leak_check: true,
                actor: self.actor(),
            },
        )
        .await
    }

    /// `GET /api/v1/repos/{repo}/branches`.
    pub async fn list_branches(&self, repo: &str) -> Result<Vec<Branch>, ClientError> {
        let path = format!("{}/branches", repo_prefix(repo)?);
        self.get_json(&path).await
    }

    /// `GET /api/v1/repos/{repo}/tree/{*ref_and_path}`.
    pub async fn get_tree(&self, repo: &str, ref_and_path: &str) -> Result<Tree, ClientError> {
        let path = format!("{}/tree/{}", repo_prefix(repo)?, encode_path(ref_and_path)?);
        self.get_json(&path).await
    }

    /// `GET /api/v1/repos/{repo}/blob/{*ref_and_path}`.
    pub async fn get_blob(&self, repo: &str, ref_and_path: &str) -> Result<Blob, ClientError> {
        let path = format!("{}/blob/{}", repo_prefix(repo)?, encode_path(ref_and_path)?);
        self.get_json(&path).await
    }

    /// Loads a Markdown image from its repository; an error means the caller shows the alt text.
    pub async fn get_image(&self, image: &MdImage) -> Result<Arc<SvgImage>, ClientError> {
        if let Some(known) = self.images.get(image) {
            return known;
        }
        let rest = format!("{}/{}", image.git_ref, image.path);
        let result = match self.get_blob(&image.repo, &rest).await {
            Ok(blob) => SvgImage::try_from(&blob).map(Arc::new),
            Err(err) => Err(err),
        };
        self.images.put(image, &result);
        result
    }

    /// `GET /api/v1/repos/{repo}/commits/{*git_ref}?limit={limit}&skip={skip}`.
    pub async fn list_commits(
        &self,
        repo: &str,
        git_ref: &str,
        skip: usize,
        limit: usize,
    ) -> Result<CommitLog, ClientError> {
        let path = format!(
            "{}/commits/{}?limit={limit}&skip={skip}",
            repo_prefix(repo)?,
            encode_path(git_ref)?
        );
        self.get_json(&path).await
    }

    /// `GET /api/v1/repos/{repo}/commit/{sha}`.
    pub async fn get_commit(&self, repo: &str, sha: &str) -> Result<CommitDetail, ClientError> {
        let path = format!(
            "{}/commit/{}",
            repo_prefix(repo)?,
            encode_path_segment("sha", sha)?
        );
        self.get_json(&path).await
    }

    /// `GET /api/v1/repos/{repo}/compare/{base}...{head}` (or `..` when `three_dot == false`).
    pub async fn compare(
        &self,
        repo: &str,
        base: &str,
        head: &str,
        three_dot: bool,
    ) -> Result<Compare, ClientError> {
        let sep = if three_dot { "..." } else { ".." };
        let path = format!(
            "{}/compare/{}{sep}{}",
            repo_prefix(repo)?,
            encode_path(base)?,
            encode_path(head)?
        );
        self.get_json(&path).await
    }

    /// `GET /api/v1/repos/{repo}/search?q={query}&ref={git_ref}&limit={limit}`.
    pub async fn search_repo(
        &self,
        repo: &str,
        query: &str,
        git_ref: Option<&str>,
        limit: Option<usize>,
    ) -> Result<RepoSearch, ClientError> {
        let mut path = format!("{}/search?q={}", repo_prefix(repo)?, encode_segment(query));
        if let Some(r) = git_ref.filter(|s| !s.is_empty()) {
            path.push_str("&ref=");
            path.push_str(&encode_segment(r));
        }
        if let Some(n) = limit {
            path.push_str("&limit=");
            path.push_str(&n.to_string());
        }
        self.get_json(&path).await
    }

    /// `GET /api/v1/search?q={query}&limit={limit}`.
    pub async fn search_all(
        &self,
        query: &str,
        limit: Option<usize>,
    ) -> Result<GlobalSearch, ClientError> {
        let mut path = format!("/search?q={}", encode_segment(query));
        if let Some(n) = limit {
            path.push_str("&limit=");
            path.push_str(&n.to_string());
        }
        self.get_json(&path).await
    }

    /// `GET /api/v1/repos/{repo}/stats` or `/stats/{*git_ref}`.
    pub async fn get_stats(
        &self,
        repo: &str,
        git_ref: Option<&str>,
    ) -> Result<StatsReport, ClientError> {
        let prefix = repo_prefix(repo)?;
        let path = match git_ref.filter(|r| !r.is_empty()) {
            Some(r) => format!("{prefix}/stats/{}", encode_path(r)?),
            None => format!("{prefix}/stats"),
        };
        self.get_json(&path).await
    }

    /// Runs a reconnecting SSE loop against `GET /api/v1/stream` until `cancel` becomes `true`, its sender is dropped, or the server returns a terminal non-retryable error (`401`, `404`, or `Local`).
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn run_stream(
        &self,
        mut cancel: watch::Receiver<bool>,
        mut on_state: impl FnMut(ConnectionState),
        mut on_update: impl FnMut(StreamUpdate),
    ) -> Result<(), ClientError> {
        let mut session = StreamSession::new();
        let mut backoff = self.retry_base;
        session.set_state(&mut on_state, ConnectionState::Reconnecting);

        loop {
            if is_cancelled(&mut cancel) {
                session.set_state(&mut on_state, ConnectionState::Off);
                return Ok(());
            }
            session.was_live = false;
            let attempt = self
                .stream_once(&mut cancel, &mut session, &mut on_state, &mut on_update)
                .await;
            if session.was_live {
                backoff = self.retry_base;
            }
            match attempt {
                Ok(StreamExit::Cancelled) => {
                    session.set_state(&mut on_state, ConnectionState::Off);
                    return Ok(());
                }
                Ok(StreamExit::Closed) => {
                    session.set_state(&mut on_state, ConnectionState::Reconnecting);
                }
                Err(err) if stream_gives_up(&err) => {
                    session.set_state(&mut on_state, ConnectionState::Off);
                    return Err(err);
                }
                Err(err) => {
                    let next_state = match err {
                        ClientError::Network { offline: true, .. } => ConnectionState::Offline,
                        _ => ConnectionState::Reconnecting,
                    };
                    session.set_state(&mut on_state, next_state);
                }
            }
            tokio::select! {
                biased;
                () = wait_for_cancel(&mut cancel) => {
                    session.set_state(&mut on_state, ConnectionState::Off);
                    return Ok(());
                }
                () = tokio::time::sleep(backoff) => {}
            }
            backoff = backoff.saturating_mul(2).min(self.retry_max);
        }
    }

    /// Browser `EventSource` live SSE stream for `wasm32-unknown-unknown`.
    #[cfg(target_arch = "wasm32")]
    pub async fn run_stream(
        &self,
        cancel: watch::Receiver<bool>,
        on_state: impl FnMut(ConnectionState),
        on_update: impl FnMut(StreamUpdate),
    ) -> Result<(), ClientError> {
        crate::http_wasm::run_stream(self, cancel, on_state, on_update).await
    }

    #[cfg(not(target_arch = "wasm32"))]
    async fn stream_once(
        &self,
        cancel: &mut watch::Receiver<bool>,
        session: &mut StreamSession,
        on_state: &mut impl FnMut(ConnectionState),
        on_update: &mut impl FnMut(StreamUpdate),
    ) -> Result<StreamExit, ClientError> {
        let mut req = self
            .build_request(Method::GET, "/stream")
            .header(ACCEPT, "text/event-stream");
        if !session.last_id.is_empty() {
            req = req.header("last-event-id", session.last_id.as_str());
        }
        let response = tokio::select! {
            biased;
            () = wait_for_cancel(cancel) => return Ok(StreamExit::Cancelled),
            res = req.send() => res?,
        };
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            let body = read_error_body(response, REFUSAL_BODY_CAP, Some(REFUSAL_READ_BUDGET)).await;
            return Err(http_error_from_body(status, &body));
        }
        session.was_live = true;
        session.set_state(on_state, ConnectionState::Live);
        let mut response = response;
        let mut parser = SseParser::new(&session.last_id);
        loop {
            let chunk = tokio::select! {
                biased;
                () = wait_for_cancel(cancel) => return Ok(StreamExit::Cancelled),
                c = response.chunk() => c?,
            };
            let Some(bytes) = chunk else {
                return Ok(StreamExit::Closed);
            };
            let frames = parser.feed(&bytes);
            parser.last_id().clone_into(&mut session.last_id);
            for frame in frames {
                on_update(frame.into_update());
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn build_request(&self, method: Method, path: &str) -> reqwest::RequestBuilder {
        let mut req = self
            .http
            .request(method, format!("{}{API_PREFIX}{path}", self.base_url))
            .header(ACCEPT, "application/json");
        if let Some(token) = self.token() {
            req = req.header(AUTHORIZATION, format!("Bearer {token}"));
        }
        req
    }

    #[cfg(not(target_arch = "wasm32"))]
    async fn get_json<T: DeserializeOwned>(&self, path: &str) -> Result<T, ClientError> {
        let req = self.build_request(Method::GET, path).timeout(self.timeout);
        self.execute_json(req).await
    }

    #[cfg(target_arch = "wasm32")]
    async fn get_json<T: DeserializeOwned>(&self, path: &str) -> Result<T, ClientError> {
        crate::http_wasm::execute_json(self, HttpMethod::Get, path, None).await
    }

    #[cfg(not(target_arch = "wasm32"))]
    async fn send_json<B: Serialize + ?Sized, T: DeserializeOwned>(
        &self,
        method: HttpMethod,
        path: &str,
        body: &B,
    ) -> Result<T, ClientError> {
        let encoded = serde_json::to_vec(body).map_err(|e| ClientError::Local {
            message: format!("failed to serialize request body: {e}"),
        })?;
        let req = self
            .build_request(method.into_reqwest(), path)
            .header(CONTENT_TYPE, "application/json")
            .body(encoded)
            .timeout(self.timeout);
        self.execute_json(req).await
    }

    #[cfg(target_arch = "wasm32")]
    async fn send_json<B: Serialize + ?Sized, T: DeserializeOwned>(
        &self,
        method: HttpMethod,
        path: &str,
        body: &B,
    ) -> Result<T, ClientError> {
        let encoded = serde_json::to_vec(body).map_err(|e| ClientError::Local {
            message: format!("failed to serialize request body: {e}"),
        })?;
        crate::http_wasm::execute_json(self, method, path, Some(encoded)).await
    }

    #[cfg(not(target_arch = "wasm32"))]
    async fn execute_json<T: DeserializeOwned>(
        &self,
        req: reqwest::RequestBuilder,
    ) -> Result<T, ClientError> {
        let response = req.send().await?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            let body = read_error_body(response, REFUSAL_BODY_CAP, Some(REFUSAL_READ_BUDGET)).await;
            return Err(http_error_from_body(status, &body));
        }
        let bytes = read_bounded_body(response, self.max_body_bytes).await?;
        serde_json::from_slice(&bytes).map_err(|e| ClientError::Decode {
            message: format!("invalid JSON response: {e}"),
        })
    }
}

#[derive(Serialize)]
struct CreateIssueWire<'a> {
    title: &'a str,
    body: &'a str,
    labels: &'a [String],
    actor: String,
}

#[derive(Serialize)]
struct CreateCommentWire<'a> {
    body: &'a str,
    author: String,
}

#[derive(Serialize)]
struct MergeReviewedWire<'a> {
    expected_head: &'a str,
    actor: String,
}

#[derive(Serialize)]
struct CreatePrWire<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    issue: Option<u64>,
    head_branch: &'a str,
    base_branch: &'a str,
    title: &'a str,
    body: &'a str,
    actor: String,
}

#[derive(Serialize)]
struct CreatePrCommentWire<'a> {
    body: &'a str,
    author: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    file_path: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    line: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    side: Option<&'a str>,
}

#[derive(Serialize)]
struct MirrorPushWire<'a> {
    remote_url: &'a str,
    branch: &'a str,
    leak_check: bool,
    actor: String,
}

#[cfg(not(target_arch = "wasm32"))]
enum StreamExit {
    Cancelled,
    Closed,
}

#[cfg(not(target_arch = "wasm32"))]
struct StreamSession {
    current: Option<ConnectionState>,
    last_id: String,
    was_live: bool,
}

#[cfg(not(target_arch = "wasm32"))]
impl StreamSession {
    const fn new() -> Self {
        Self {
            current: None,
            last_id: String::new(),
            was_live: false,
        }
    }

    fn set_state(&mut self, on_state: &mut impl FnMut(ConnectionState), next: ConnectionState) {
        if self.current != Some(next) {
            self.current = Some(next);
            on_state(next);
        }
    }
}

pub(crate) fn is_cancelled(cancel: &mut watch::Receiver<bool>) -> bool {
    *cancel.borrow_and_update() || cancel.has_changed().is_err()
}

pub(crate) async fn wait_for_cancel(cancel: &mut watch::Receiver<bool>) {
    loop {
        if *cancel.borrow_and_update() {
            return;
        }
        if cancel.changed().await.is_err() {
            return;
        }
    }
}

#[cfg_attr(
    not(target_arch = "wasm32"),
    allow(
        dead_code,
        reason = "used by wasm32 fetch transport and native unit tests"
    )
)]
pub(crate) fn timeout_error(timeout_ms: u64) -> ClientError {
    ClientError::Network {
        message: format!("request timed out after {timeout_ms}ms"),
        offline: false,
    }
}

#[cfg_attr(
    not(target_arch = "wasm32"),
    allow(
        dead_code,
        reason = "used by wasm32 fetch transport and native unit tests"
    )
)]
pub(crate) async fn await_before_deadline<T>(
    deadline: &mut watch::Receiver<bool>,
    timeout_ms: u64,
    fut: impl std::future::Future<Output = T>,
) -> Result<T, ClientError> {
    if is_cancelled(deadline) {
        return Err(timeout_error(timeout_ms));
    }
    tokio::select! {
        biased;
        () = wait_for_cancel(deadline) => Err(timeout_error(timeout_ms)),
        val = fut => {
            if is_cancelled(deadline) {
                Err(timeout_error(timeout_ms))
            } else {
                Ok(val)
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
const fn stream_gives_up(err: &ClientError) -> bool {
    matches!(
        err,
        ClientError::Http {
            status: 401 | 404,
            ..
        } | ClientError::BadUrl { .. }
            | ClientError::Local { .. }
    )
}

pub(crate) struct BoundedBodyBuf {
    max_bytes: usize,
    buf: Vec<u8>,
}

impl BoundedBodyBuf {
    pub(crate) const fn new(max_bytes: usize) -> Self {
        Self {
            max_bytes,
            buf: Vec::new(),
        }
    }

    pub(crate) fn check_additional(&self, extra_len: usize) -> Result<(), ClientError> {
        if self.buf.len().saturating_add(extra_len) > self.max_bytes {
            return Err(ClientError::Decode {
                message: format!("response body exceeds {} byte limit", self.max_bytes),
            });
        }
        Ok(())
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn push_chunk(&mut self, chunk: &[u8]) -> Result<(), ClientError> {
        self.check_additional(chunk.len())?;
        self.buf.extend_from_slice(chunk);
        Ok(())
    }

    #[cfg_attr(
        not(target_arch = "wasm32"),
        allow(
            dead_code,
            reason = "used by wasm32 ReadableStream body reader and tests"
        )
    )]
    pub(crate) fn alloc_tail(&mut self, extra_len: usize) -> Result<&mut [u8], ClientError> {
        self.check_additional(extra_len)?;
        let start = self.buf.len();
        self.buf.resize(start + extra_len, 0);
        self.buf
            .get_mut(start..)
            .ok_or_else(|| ClientError::Decode {
                message: format!("response body exceeds {} byte limit", self.max_bytes),
            })
    }

    pub(crate) fn into_vec(self) -> Vec<u8> {
        self.buf
    }
}

pub(crate) struct CappedErrorBuf {
    max_bytes: usize,
    buf: Vec<u8>,
}

impl CappedErrorBuf {
    pub(crate) const fn new(max_bytes: usize) -> Self {
        Self {
            max_bytes,
            buf: Vec::new(),
        }
    }

    pub(crate) fn remaining(&self) -> usize {
        self.max_bytes.saturating_sub(self.buf.len())
    }

    pub(crate) fn is_full(&self) -> bool {
        self.buf.len() >= self.max_bytes
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn push_chunk(&mut self, chunk: &[u8]) -> bool {
        let take = chunk.len().min(self.remaining());
        if let Some(slice) = chunk.get(..take) {
            self.buf.extend_from_slice(slice);
        }
        self.is_full()
    }

    #[cfg_attr(
        not(target_arch = "wasm32"),
        allow(
            dead_code,
            reason = "used by wasm32 ReadableStream error reader and tests"
        )
    )]
    pub(crate) fn alloc_capped_tail(&mut self, chunk_len: usize) -> Option<&mut [u8]> {
        let take = chunk_len.min(self.remaining());
        if take == 0 {
            return None;
        }
        let start = self.buf.len();
        self.buf.resize(start + take, 0);
        self.buf.get_mut(start..)
    }

    pub(crate) fn into_vec(self) -> Vec<u8> {
        self.buf
    }
}

#[cfg(not(target_arch = "wasm32"))]
async fn read_bounded_body(
    mut response: reqwest::Response,
    max_bytes: usize,
) -> Result<Vec<u8>, ClientError> {
    if response
        .content_length()
        .is_some_and(|n| !usize::try_from(n).is_ok_and(|len| len <= max_bytes))
    {
        return Err(ClientError::Decode {
            message: format!("response body exceeds {max_bytes} byte limit"),
        });
    }
    let mut acc = BoundedBodyBuf::new(max_bytes);
    while let Some(chunk) = response.chunk().await? {
        acc.push_chunk(&chunk)?;
    }
    Ok(acc.into_vec())
}

#[cfg(not(target_arch = "wasm32"))]
async fn read_error_body(
    mut response: reqwest::Response,
    max_bytes: usize,
    budget: Option<Duration>,
) -> Vec<u8> {
    let read_fut = async {
        let mut acc = CappedErrorBuf::new(max_bytes);
        while let Some(chunk) = response.chunk().await.ok().flatten() {
            if acc.push_chunk(&chunk) {
                break;
            }
        }
        acc.into_vec()
    };
    if let Some(limit) = budget {
        tokio::time::timeout(limit, read_fut)
            .await
            .unwrap_or_default()
    } else {
        read_fut.await
    }
}

fn truncate_error_text(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let prefix: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{prefix}...")
    } else {
        prefix
    }
}

pub(crate) fn http_error_from_body(status: u16, body: &[u8]) -> ClientError {
    if let Ok(value) = serde_json::from_slice::<Value>(body)
        && let Some(msg) = value.get("error").and_then(Value::as_str)
        && !msg.is_empty()
    {
        return ClientError::Http {
            status,
            message: msg.to_owned(),
        };
    }
    let decoded = String::from_utf8_lossy(body);
    let trimmed = decoded.trim();
    let message = if trimmed.is_empty() {
        format!("HTTP {status}")
    } else {
        truncate_error_text(trimmed, MAX_PLAIN_ERROR_CHARS)
    };
    ClientError::Http { status, message }
}

#[cfg(not(target_arch = "wasm32"))]
fn validate_base_url(raw: &str) -> Result<String, ClientError> {
    let trimmed = raw.trim();
    let bad = || ClientError::BadUrl {
        url: raw.to_owned(),
    };
    let parsed = reqwest::Url::parse(trimmed).map_err(|_| bad())?;
    let has_forbidden = parsed.query().is_some()
        || parsed.fragment().is_some()
        || !parsed.username().is_empty()
        || parsed.password().is_some();
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() || has_forbidden
    {
        return Err(bad());
    }
    Ok(trimmed.trim_end_matches('/').to_owned())
}

#[cfg(target_arch = "wasm32")]
fn validate_base_url(raw: &str) -> Result<String, ClientError> {
    crate::http_wasm::validate_base_url(raw)
}

fn encode_path_segment(label: &str, raw: &str) -> Result<String, ClientError> {
    if raw.is_empty() || matches!(raw, "." | "..") {
        return Err(ClientError::InvalidInput {
            message: format!("{label} must not be empty or a dot segment"),
        });
    }
    Ok(encode_segment(raw))
}

fn repo_prefix(repo: &str) -> Result<String, ClientError> {
    Ok(format!("/repos/{}", encode_path_segment("repo", repo)?))
}

fn hex_nibble(nibble: u8) -> char {
    match nibble & 0x0F {
        v @ 0..=9 => char::from(b'0' + v),
        v => char::from(b'A' + (v - 10)),
    }
}

/// Percent-encodes one URI path segment or query parameter value (keeps RFC 3986 unreserved bytes).
#[must_use]
pub fn encode_segment(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for byte in raw.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push('%');
            out.push(hex_nibble(byte >> 4));
            out.push(hex_nibble(byte & 0x0F));
        }
    }
    out
}

/// Percent-encodes each slash-delimited segment of a git ref/path tail while preserving `/`.
pub fn encode_path(raw: &str) -> Result<String, ClientError> {
    let mut encoded = Vec::new();
    for segment in raw.split('/').filter(|s| !s.is_empty()) {
        if matches!(segment, "." | "..") {
            return Err(ClientError::InvalidInput {
                message: "path must not contain `.` or `..` segments".into(),
            });
        }
        encoded.push(encode_segment(segment));
    }
    if encoded.is_empty() {
        return Err(ClientError::InvalidInput {
            message: "path must not be empty".into(),
        });
    }
    Ok(encoded.join("/"))
}

fn probed_caps(browse: Option<bool>, protection: Option<bool>) -> Capabilities {
    let mut caps = Capabilities::undecided();
    caps.settle("browse", browse);
    caps.settle("protection", protection);
    caps
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_config_and_client_debug_redact_token() {
        let mut cfg = ClientConfig::new("http://127.0.0.1:4100");
        cfg.token = Some("super-secret-bearer-token".into());
        let cfg_debug = format!("{cfg:?}");
        assert!(!cfg_debug.contains("super-secret-bearer-token"));
        assert!(cfg_debug.contains("[REDACTED]"));

        let client_debug = AnvilClient::new(cfg).map(|c| format!("{c:?}"));
        assert!(client_debug.as_ref().is_ok_and(|s| {
            !s.contains("super-secret-bearer-token") && s.contains("has_token: true")
        }));
    }

    #[test]
    fn validates_base_urls_and_rejects_extras() {
        assert_eq!(
            validate_base_url("http://127.0.0.1:4100/").ok().as_deref(),
            Some("http://127.0.0.1:4100")
        );
        assert_eq!(
            validate_base_url("https://forge.example.com/anvil/")
                .ok()
                .as_deref(),
            Some("https://forge.example.com/anvil")
        );
        assert!(validate_base_url("ftp://example.com").is_err());
        assert!(validate_base_url("http://user:pass@example.com").is_err());
        assert!(validate_base_url("http://example.com?x=1").is_err());
        assert!(validate_base_url("http://example.com#frag").is_err());
        assert!(validate_base_url("not-a-url").is_err());
    }

    #[test]
    fn encodes_segments_and_slash_paths_cleanly_and_rejects_dot_segments() {
        assert_eq!(encode_segment("a b/c?d#e"), "a%20b%2Fc%3Fd%23e");
        assert_eq!(
            encode_path("drover/issue-25/src/my file.rs")
                .ok()
                .as_deref(),
            Some("drover/issue-25/src/my%20file.rs")
        );
        assert_eq!(
            encode_path("main/.github/foo..bar.rs").ok().as_deref(),
            Some("main/.github/foo..bar.rs")
        );
        assert_eq!(encode_path("main/src/").ok().as_deref(), Some("main/src"));
        assert_eq!(encode_path("/main//src/").ok().as_deref(), Some("main/src"));
        for bad in [
            "",
            "/",
            "///",
            ".",
            "..",
            "main/../protection",
            "main/./file.rs",
            "main/..",
        ] {
            assert!(
                matches!(encode_path(bad), Err(ClientError::InvalidInput { .. })),
                "expected InvalidInput for `{bad}`"
            );
        }
        assert!(matches!(
            repo_prefix(".."),
            Err(ClientError::InvalidInput { .. })
        ));
        assert!(matches!(
            repo_prefix("."),
            Err(ClientError::InvalidInput { .. })
        ));
        assert!(matches!(
            repo_prefix(""),
            Err(ClientError::InvalidInput { .. })
        ));
    }

    #[test]
    fn extracts_anvil_json_error_truncates_plain_text_and_falls_back_to_status() {
        let err = http_error_from_body(400, br#"{"error":"PR #5 already merged"}"#);
        assert_eq!(
            err,
            ClientError::Http {
                status: 400,
                message: "PR #5 already merged".into(),
            }
        );
        let fallback = http_error_from_body(502, b"");
        assert_eq!(
            fallback,
            ClientError::Http {
                status: 502,
                message: "HTTP 502".into(),
            }
        );
        let huge = vec![b'x'; 2000];
        let plain = http_error_from_body(500, &huge);
        assert!(matches!(
            plain,
            ClientError::Http {
                status: 500,
                ref message,
            } if message.len() == MAX_PLAIN_ERROR_CHARS + 3 && message.ends_with("...")
        ));
    }

    #[test]
    fn bounded_body_buf_rejects_oversized_chunks_before_allocating() {
        let mut acc = BoundedBodyBuf::new(10);
        let tail = acc.alloc_tail(4).ok();
        assert!(tail.is_some());
        if let Some(buf) = tail {
            buf.copy_from_slice(b"abcd");
        }
        assert!(acc.alloc_tail(7).is_err());
        let tail2 = acc.alloc_tail(6).ok();
        assert!(tail2.is_some());
        if let Some(buf) = tail2 {
            buf.copy_from_slice(b"efghij");
        }
        assert_eq!(acc.into_vec(), b"abcdefghij");
    }

    #[test]
    fn capped_error_buf_stops_at_limit_even_for_oversized_single_chunk() {
        let mut err_buf = CappedErrorBuf::new(8);
        let first = err_buf.alloc_capped_tail(5);
        assert_eq!(first.as_deref().map(<[u8]>::len), Some(5));
        if let Some(buf) = first {
            buf.copy_from_slice(b"error");
        }
        assert!(!err_buf.is_full());

        let second = err_buf.alloc_capped_tail(100);
        assert_eq!(second.as_deref().map(<[u8]>::len), Some(3));
        if let Some(buf) = second {
            buf.copy_from_slice(b"123");
        }
        assert!(err_buf.is_full());
        assert!(err_buf.alloc_capped_tail(10).is_none());
        assert_eq!(err_buf.into_vec(), b"error123");
    }

    #[tokio::test]
    async fn rest_timeout_clamps_minimum_and_cancels_headers_and_body_reads() {
        let mut cfg = ClientConfig::new("http://127.0.0.1:7781");
        cfg.timeout_ms = 25;
        let client = AnvilClient::new(cfg).ok();
        assert_eq!(client.map(|c| c.timeout_ms()), Some(100));

        let (tx, mut rx) = watch::channel(false);
        let headers_res = await_before_deadline(&mut rx, 250, async { "headers-ok" }).await;
        assert_eq!(headers_res, Ok("headers-ok"));

        let (ready_tx, ready_rx) = tokio::sync::oneshot::channel::<()>();
        let body_task = tokio::spawn(async move {
            assert!(ready_rx.await.is_ok());
            assert!(tx.send(true).is_ok());
        });
        let stalled_body = await_before_deadline(&mut rx, 250, async move {
            assert!(ready_tx.send(()).is_ok());
            std::future::pending::<Vec<u8>>().await
        })
        .await;
        assert!(body_task.await.is_ok());
        assert_eq!(
            stalled_body,
            Err(ClientError::Network {
                message: "request timed out after 250ms".into(),
                offline: false,
            })
        );

        let already_expired = await_before_deadline(&mut rx, 250, async { 42_u8 }).await;
        assert!(matches!(
            already_expired,
            Err(ClientError::Network { offline: false, .. })
        ));
    }
}
