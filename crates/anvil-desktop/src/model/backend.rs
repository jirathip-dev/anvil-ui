//! Async Tokio backend wiring [`anvil_client::AnvilStore`], live SSE stream, and route fetches.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use anvil_client::{
    Action, AnvilClient, AnvilStore, AppState, BranchProtection, ClientConfig, ClientError,
    CommitLogKey, CommitSummary, CreateIssueRequest, CreatePrRequest, EventsKey, Issue,
    IssueComment, LineAnchor, Loadable, MergeConfirmation, MirrorPushRequest, MirrorPushResult,
    PromotionPair, PromotionStep, PullRequest, SearchKey, StreamUpdate, UpdateIssueRequest,
    UpdatePrRequest, UpdateProtectionRequest,
};
use tokio::runtime::{Builder, Runtime};
use tokio::sync::{mpsc, watch};

use super::route::{PrTab, Route};
use super::updater::{
    AvailableUpdate, InstallStage, UpdateState, UpdaterConfig, check_for_update,
    download_verify_and_swap, map_check_outcome, relaunch_app_bundle, running_app_bundle_path,
};

const EVENTS_DASHBOARD_LIMIT: usize = 200;
const EVENTS_FEED_LIMIT: usize = 100;
const COMMITS_PAGE_SIZE: usize = 50;
const PR_CHECKS_PREFETCH_LIMIT: usize = 30;
const TICK_DEBOUNCE: Duration = Duration::from_millis(300);
const SEARCH_DEBOUNCE: Duration = Duration::from_millis(200);

/// High-level notification emitted from the background Tokio runtime to the UI shell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackendEvent {
    StateChanged(u64),
    CapabilitiesReady,
    StreamTick,
    PromoteProgress(PromotionStep),
    UpdateStateChanged(UpdateState),
    UpdateReadyToRelaunch,
}

/// A request running on the backend Tokio runtime, awaitable from GPUI's executor.
#[must_use = "dropping the handle detaches the request without reporting its result"]
pub(crate) struct OnRuntime<T>(tokio::task::JoinHandle<Result<T, ClientError>>);

impl<T> std::future::Future for OnRuntime<T> {
    type Output = Result<T, ClientError>;

    fn poll(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Self::Output> {
        std::pin::Pin::new(&mut self.0).poll(cx).map(|joined| {
            joined.unwrap_or_else(|e| {
                Err(ClientError::Local {
                    message: format!("background request stopped: {e}"),
                })
            })
        })
    }
}

/// Manages the dedicated multi-threaded Tokio runtime, [`AnvilStore`], and live SSE loop.
pub struct DesktopBackend {
    runtime: Arc<Runtime>,
    store: Mutex<AnvilStore>,
    stream_cancel: Mutex<watch::Sender<bool>>,
    search_task: Mutex<Option<tokio::task::JoinHandle<()>>>,
    event_tx: mpsc::UnboundedSender<BackendEvent>,
    event_rx: Mutex<Option<mpsc::UnboundedReceiver<BackendEvent>>>,
}

impl DesktopBackend {
    /// Connects a new backend to `config` and starts the live SSE stream loop.
    pub(crate) fn connect(config: ClientConfig) -> Result<Self, ClientError> {
        let client = AnvilClient::new(config)?;
        let runtime = Arc::new(
            Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .thread_name("anvil-desktop-io")
                .build()
                .map_err(|e| ClientError::Local {
                    message: e.to_string(),
                })?,
        );
        let store = AnvilStore::new(client);
        let (event_tx, event_rx) = mpsc::unbounded_channel();
        let cancel_tx = spawn_store_watchers(&runtime, &store, &event_tx);
        Ok(Self {
            runtime,
            store: Mutex::new(store),
            stream_cancel: Mutex::new(cancel_tx),
            search_task: Mutex::new(None),
            event_tx,
            event_rx: Mutex::new(Some(event_rx)),
        })
    }

    /// Takes the UI event receiver (called once by the GPUI app watcher).
    #[must_use]
    pub(crate) fn take_event_receiver(&self) -> Option<mpsc::UnboundedReceiver<BackendEvent>> {
        self.event_rx
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }

    /// Clones the current [`AnvilStore`] handle.
    #[must_use]
    pub(crate) fn store(&self) -> AnvilStore {
        self.store
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Projects from the latest [`AppState`] without cloning the full state tree.
    pub(crate) fn read_state<R>(&self, f: impl FnOnce(&AppState) -> R) -> R {
        self.store().read_state(f)
    }

    /// Spawns a future on the backend Tokio runtime.
    pub(crate) fn spawn<F>(&self, fut: F)
    where
        F: std::future::Future<Output = ()> + Send + 'static,
    {
        self.runtime.spawn(fut);
    }

    /// Updates actor name on the active client without reconnecting.
    pub(crate) fn set_actor(&self, actor: &str) {
        self.store().client().set_actor(actor);
    }

    fn cancel_pending_search(&self) {
        if let Some(prev) = self
            .search_task
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
        {
            prev.abort();
        }
    }

    /// Reconnects to a new server configuration, canceling the old stream and starting fresh.
    pub(crate) fn reconnect(&self, config: ClientConfig) -> Result<(), ClientError> {
        let client = AnvilClient::new(config)?;
        let next_store = AnvilStore::new(client);
        let next_cancel = spawn_store_watchers(&self.runtime, &next_store, &self.event_tx);
        self.cancel_pending_search();
        {
            let mut old_cancel = self
                .stream_cancel
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            old_cancel.send(true).ok();
            *old_cancel = next_cancel;
        }
        *self.store.lock().unwrap_or_else(PoisonError::into_inner) = next_store;
        self.event_tx.send(BackendEvent::StateChanged(0)).ok();
        Ok(())
    }

    /// Loads server capabilities and repos, fetches `route`, and emits [`BackendEvent::CapabilitiesReady`].
    pub(crate) fn bootstrap(&self, route: &Route) {
        let store = self.store();
        let route = route.clone();
        let cancel_rx = self
            .stream_cancel
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .subscribe();
        let event_tx = self.event_tx.clone();
        self.spawn(async move {
            bootstrap_and_fetch(&store, &route).await;
            if !*cancel_rx.borrow() {
                event_tx.send(BackendEvent::CapabilitiesReady).ok();
            }
        });
    }

    /// Ensures every cache slice needed by `route` is loaded (or refreshed if stale).
    pub(crate) fn ensure_route_data(&self, route: &Route) {
        let store = self.store();
        let route = route.clone();
        self.spawn(async move {
            fetch_route(&store, &route).await;
        });
    }

    /// Runs a code search query immediately (canceling any pending debounced search).
    pub(crate) fn run_search(&self, repo: Option<String>, query: &str) {
        self.cancel_pending_search();
        let trimmed = query.trim().to_owned();
        if trimmed.is_empty() {
            return;
        }
        let store = self.store();
        self.spawn(async move {
            fetch_search(&store, repo.as_deref(), &trimmed).await;
        });
    }

    /// Schedules a debounced code search query, canceling any earlier un-fired search.
    pub(crate) fn schedule_search(&self, repo: Option<String>, query: &str) {
        self.schedule_search_after(repo, query, SEARCH_DEBOUNCE);
    }

    pub(crate) fn schedule_search_after(&self, repo: Option<String>, query: &str, delay: Duration) {
        self.cancel_pending_search();
        let trimmed = query.trim().to_owned();
        if trimmed.is_empty() {
            return;
        }
        let store = self.store();
        let handle = self.runtime.spawn(async move {
            tokio::time::sleep(delay).await;
            fetch_search(&store, repo.as_deref(), &trimmed).await;
        });
        *self
            .search_task
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(handle);
    }

    /// Runs `fut` on the backend Tokio runtime so any executor can await it.
    ///
    /// GPUI polls UI futures on its own executor, where reqwest has no Tokio reactor.
    pub(crate) fn on_runtime<T, F>(&self, fut: F) -> OnRuntime<T>
    where
        T: Send + 'static,
        F: std::future::Future<Output = Result<T, ClientError>> + Send + 'static,
    {
        OnRuntime(self.runtime.spawn(fut))
    }

    /// Creates a pull request on the backend runtime.
    pub(crate) fn create_pr(&self, repo: &str, req: CreatePrRequest) -> OnRuntime<PullRequest> {
        let (store, repo) = (self.store(), repo.to_owned());
        self.on_runtime(async move { store.create_pr(&repo, &req).await })
    }

    /// Updates a pull request's title or body on the backend runtime.
    pub(crate) fn update_pr(
        &self,
        repo: &str,
        number: u64,
        patch: UpdatePrRequest,
    ) -> OnRuntime<PullRequest> {
        let (store, repo) = (self.store(), repo.to_owned());
        self.on_runtime(async move { store.update_pr(&repo, number, &patch).await })
    }

    /// Executes a typed issue creation.
    pub(crate) async fn create_issue(
        &self,
        repo: &str,
        req: &CreateIssueRequest,
    ) -> Result<Issue, ClientError> {
        self.store().create_issue(repo, req).await
    }

    /// Executes a typed issue update.
    pub(crate) async fn update_issue(
        &self,
        repo: &str,
        number: u64,
        patch: &UpdateIssueRequest,
    ) -> Result<Issue, ClientError> {
        self.store().update_issue(repo, number, patch).await
    }

    /// Posts an issue comment.
    pub(crate) async fn create_issue_comment(
        &self,
        repo: &str,
        number: u64,
        body: &str,
    ) -> Result<IssueComment, ClientError> {
        self.store().create_issue_comment(repo, number, body).await
    }

    /// Posts a general or inline PR comment.
    pub(crate) async fn create_pr_comment(
        &self,
        repo: &str,
        number: u64,
        body: &str,
        anchor: Option<&LineAnchor>,
    ) -> Result<IssueComment, ClientError> {
        self.store()
            .create_pr_comment(repo, number, body, anchor)
            .await
    }

    /// Merges a pull request using a validated [`MergeConfirmation`].
    pub(crate) async fn merge_pr(
        &self,
        repo: &str,
        number: u64,
        confirmation: &MergeConfirmation,
    ) -> Result<PullRequest, ClientError> {
        self.store().merge_pr(repo, number, confirmation).await
    }

    /// Executes one-click promotion and streams [`PromotionStep`] updates to `event_tx`.
    pub(crate) async fn promote(
        &self,
        repo: &str,
        confirmation: &MergeConfirmation,
        commits: &[CommitSummary],
        pair: &PromotionPair,
    ) -> Result<PullRequest, ClientError> {
        let tx = self.event_tx.clone();
        self.store()
            .promote(repo, confirmation, commits, pair, move |step| {
                tx.send(BackendEvent::PromoteProgress(step)).ok();
            })
            .await
    }

    /// Updates branch protection settings.
    pub(crate) async fn update_protection(
        &self,
        repo: &str,
        patch: &UpdateProtectionRequest,
    ) -> Result<BranchProtection, ClientError> {
        self.store().update_protection(repo, patch).await
    }

    /// Executes a leak-checked mirror push.
    pub(crate) async fn mirror_push(
        &self,
        repo: &str,
        req: &MirrorPushRequest,
    ) -> Result<MirrorPushResult, ClientError> {
        self.store().mirror_push(repo, req).await
    }

    /// Checks GitHub Releases in the background for a newer `Anvil.app` build.
    ///
    /// When `silent` is `true` (startup check), up-to-date and network-error outcomes emit
    /// nothing so offline sessions stay quiet and a late startup check cannot clobber a
    /// manual check result.
    pub(crate) fn check_for_updates(&self, silent: bool) {
        self.check_for_updates_with(UpdaterConfig::production(), silent);
    }

    pub(crate) fn check_for_updates_with(&self, cfg: UpdaterConfig, silent: bool) {
        let tx = self.event_tx.clone();
        if !silent {
            tx.send(BackendEvent::UpdateStateChanged(UpdateState::Checking))
                .ok();
        }
        self.spawn(async move {
            if let Some(next) = map_check_outcome(check_for_update(&cfg).await, silent) {
                tx.send(BackendEvent::UpdateStateChanged(next)).ok();
            }
        });
    }

    /// Downloads, verifies against `SHA256SUMS`, atomically swaps the `.app` bundle, and relaunches.
    pub(crate) fn install_update(&self, update: AvailableUpdate) {
        let tx = self.event_tx.clone();
        self.spawn(async move {
            let Some(live_app) = running_app_bundle_path() else {
                tx.send(BackendEvent::UpdateStateChanged(UpdateState::Error(
                    "in-app update requires running from Anvil.app; install via Homebrew or DMG"
                        .to_owned(),
                )))
                .ok();
                return;
            };
            let tag = update.tag.clone();
            let tx_stage = tx.clone();
            let tag_stage = tag.clone();
            let res = download_verify_and_swap(&update, &live_app, move |stage| {
                tx_stage
                    .send(BackendEvent::UpdateStateChanged(UpdateState::Installing {
                        tag: tag_stage.clone(),
                        stage,
                    }))
                    .ok();
            })
            .await;
            if let Err(msg) = res {
                tx.send(BackendEvent::UpdateStateChanged(UpdateState::Error(msg)))
                    .ok();
                return;
            }
            tx.send(BackendEvent::UpdateStateChanged(UpdateState::Installing {
                tag: tag.clone(),
                stage: InstallStage::Relaunching,
            }))
            .ok();
            match relaunch_app_bundle(&live_app) {
                Ok(()) => {
                    tx.send(BackendEvent::UpdateStateChanged(UpdateState::Restarting {
                        tag,
                    }))
                    .ok();
                    tx.send(BackendEvent::UpdateReadyToRelaunch).ok();
                }
                Err(msg) => {
                    tx.send(BackendEvent::UpdateStateChanged(UpdateState::Error(
                        format!(
                            "installed {tag}, but relaunch failed ({msg}); restart Anvil manually"
                        ),
                    )))
                    .ok();
                }
            }
        });
    }

    /// Synchronously runs a future on the backend runtime (primarily for tests).
    #[cfg(test)]
    pub(crate) fn block_on<F: std::future::Future>(&self, fut: F) -> F::Output {
        self.runtime.block_on(fut)
    }

    /// Runs capability detection, repo load, and route fetch sequentially (for tests).
    #[cfg(test)]
    pub(crate) async fn bootstrap_route(&self, route: &Route) {
        let store = self.store();
        bootstrap_and_fetch(&store, route).await;
    }

    /// Runs [`fetch_route`] directly on the active store (for tests).
    #[cfg(test)]
    pub(crate) async fn fetch_route_now(&self, route: &Route) {
        let store = self.store();
        fetch_route(&store, route).await;
    }
}

impl Drop for DesktopBackend {
    fn drop(&mut self) {
        self.cancel_pending_search();
        if let Ok(tx) = self.stream_cancel.lock() {
            tx.send(true).ok();
        }
    }
}

fn needs_fetch<T>(slot: &Loadable<T>) -> bool {
    (slot.data.is_none() || slot.stale) && !slot.loading
}

fn needs_initial<T>(slot: &Loadable<T>) -> bool {
    slot.data.is_none() && !slot.loading
}

fn spawn_store_watchers(
    runtime: &Runtime,
    store: &AnvilStore,
    event_tx: &mpsc::UnboundedSender<BackendEvent>,
) -> watch::Sender<bool> {
    let (cancel_tx, cancel_rx) = watch::channel(false);
    spawn_revision_watcher(runtime, store, cancel_rx.clone(), event_tx.clone());
    let tick_tx = spawn_tick_debouncer(runtime, cancel_rx.clone(), event_tx.clone());
    spawn_sse_loop(runtime, store.clone(), cancel_rx, tick_tx);
    cancel_tx
}

fn spawn_revision_watcher(
    runtime: &Runtime,
    store: &AnvilStore,
    mut cancel: watch::Receiver<bool>,
    event_tx: mpsc::UnboundedSender<BackendEvent>,
) {
    let mut rev_rx = store.subscribe();
    runtime.spawn(async move {
        loop {
            tokio::select! {
                changed = cancel.changed() => {
                    if changed.is_err() || *cancel.borrow() { break; }
                }
                res = rev_rx.changed() => {
                    if res.is_err() { break; }
                    let rev = *rev_rx.borrow();
                    event_tx.send(BackendEvent::StateChanged(rev)).ok();
                }
            }
        }
    });
}

fn spawn_tick_debouncer(
    runtime: &Runtime,
    mut cancel: watch::Receiver<bool>,
    event_tx: mpsc::UnboundedSender<BackendEvent>,
) -> mpsc::UnboundedSender<()> {
    let (tick_tx, mut tick_rx) = mpsc::unbounded_channel::<()>();
    runtime.spawn(async move {
        loop {
            tokio::select! {
                changed = cancel.changed() => {
                    if changed.is_err() || *cancel.borrow() { break; }
                }
                msg = tick_rx.recv() => {
                    if msg.is_none() { break; }
                    if tokio::time::timeout(TICK_DEBOUNCE, cancel.changed()).await.is_ok() {
                        break;
                    }
                    while tick_rx.try_recv().is_ok() {}
                    event_tx.send(BackendEvent::StreamTick).ok();
                }
            }
        }
    });
    tick_tx
}

fn spawn_sse_loop(
    runtime: &Runtime,
    store: AnvilStore,
    cancel_rx: watch::Receiver<bool>,
    tick_tx: mpsc::UnboundedSender<()>,
) {
    runtime.spawn(async move {
        let mut saw_connect = false;
        drop(
            store
                .run_stream(
                    cancel_rx,
                    |_| {},
                    move |update| match update {
                        StreamUpdate::Init => {
                            if saw_connect {
                                tick_tx.send(()).ok();
                            }
                            saw_connect = true;
                        }
                        StreamUpdate::Tick => {
                            tick_tx.send(()).ok();
                        }
                        StreamUpdate::Unknown { .. } => {}
                    },
                )
                .await,
        );
    });
}

async fn bootstrap_and_fetch(store: &AnvilStore, route: &Route) {
    let caps = store.detect_capabilities().await;
    let repos_non_empty = store.refresh_repos().await.is_ok_and(|rs| !rs.is_empty());
    if !caps.is_listed() && repos_non_empty {
        drop(store.detect_capabilities().await);
    }
    fetch_route_after_repos(store, route).await;
}

async fn fetch_route(store: &AnvilStore, route: &Route) {
    ensure_repos_loaded(store).await;
    fetch_route_after_repos(store, route).await;
}

async fn fetch_route_after_repos(store: &AnvilStore, route: &Route) {
    if let Some(repo) = route.repo() {
        store.dispatch(Action::SelectRepo(Some(repo.to_owned())));
        ensure_repo_stats_strip(store, repo).await;
    } else {
        store.dispatch(Action::SelectRepo(None));
    }
    match route {
        Route::Repos => ensure_events(store, None, EVENTS_DASHBOARD_LIMIT).await,
        Route::Events => ensure_events(store, None, EVENTS_FEED_LIMIT).await,
        Route::Tree { repo, rest } => fetch_tree(store, repo, rest.as_deref()).await,
        Route::Blob { repo, rest, .. } => fetch_blob(store, repo, rest).await,
        Route::Commits {
            repo,
            git_ref,
            skip,
        } => fetch_commits(store, repo, git_ref.as_deref(), *skip).await,
        Route::Commit { repo, sha } => fetch_commit(store, repo, sha).await,
        Route::Compare {
            repo,
            base,
            head,
            three_dot,
        } => fetch_compare(store, repo, base, head, *three_dot).await,
        Route::Branches { repo } => fetch_branches(store, repo).await,
        Route::Prs { repo, all } => fetch_prs(store, repo, !*all).await,
        Route::PrDetail {
            repo, number, tab, ..
        } => fetch_pr_detail(store, repo, *number, *tab).await,
        Route::Issues { repo, all } => fetch_issues(store, repo, !*all).await,
        Route::IssueNew { .. } => {}
        Route::IssueDetail { repo, number } => fetch_issue_detail(store, repo, *number).await,
        Route::Search { repo, query } => fetch_search(store, repo.as_deref(), query).await,
        Route::Stats { repo, git_ref } => fetch_stats(store, repo, git_ref.as_deref()).await,
        Route::Settings { repo } => fetch_settings(store, repo).await,
    }
}

async fn ensure_repos_loaded(store: &AnvilStore) {
    if store.read_state(|s| needs_fetch(&s.repos)) {
        store.refresh_repos().await.ok();
    }
}

async fn ensure_repo_stats_strip(store: &AnvilStore, repo: &str) {
    let (has_stats, default_ref) = store.read_state(|s| {
        let def = super::controller::stats_ref(s, repo, None).map(str::to_owned);
        (s.capabilities.supports_stats(), def)
    });
    if !has_stats {
        return;
    }
    let Some(ref_name) = default_ref else {
        return;
    };
    let needs = store.read_state(|s| {
        s.repo(repo)
            .and_then(|r| r.stats.get(&ref_name))
            .is_none_or(needs_fetch)
    });
    if needs {
        store.load_stats(repo, Some(&ref_name)).await.ok();
    }
}

async fn ensure_events(store: &AnvilStore, repo: Option<&str>, limit: usize) {
    let key = EventsKey {
        repo: repo.map(str::to_owned),
        limit,
    };
    let needs = store.read_state(|s| s.events.get(&key).is_none_or(needs_fetch));
    if needs {
        store.refresh_events(repo, limit).await.ok();
    }
}

async fn fetch_tree(store: &AnvilStore, repo: &str, rest: Option<&str>) {
    let resolved = rest
        .map(str::to_owned)
        .or_else(|| resolve_default_branch(store, repo));
    let Some(key) = resolved else { return };
    let needs = store.read_state(|s| {
        s.capabilities.supports_browse()
            && s.repo(repo)
                .and_then(|r| r.trees.get(&key))
                .is_none_or(needs_fetch)
    });
    if needs {
        store.load_tree(repo, &key).await.ok();
    }
}

async fn fetch_blob(store: &AnvilStore, repo: &str, rest: &str) {
    let needs = store.read_state(|s| {
        s.capabilities.supports_browse()
            && s.repo(repo)
                .and_then(|r| r.blobs.get(rest))
                .is_none_or(needs_fetch)
    });
    if needs {
        store.load_blob(repo, rest).await.ok();
    }
}

async fn fetch_commits(store: &AnvilStore, repo: &str, git_ref: Option<&str>, skip: usize) {
    let resolved = git_ref
        .map(str::to_owned)
        .or_else(|| resolve_default_branch(store, repo));
    let Some(ref_name) = resolved else { return };
    let key = CommitLogKey {
        git_ref: ref_name.clone(),
        skip,
        limit: COMMITS_PAGE_SIZE,
    };
    let needs = store.read_state(|s| {
        s.capabilities.supports_browse()
            && s.repo(repo)
                .and_then(|r| r.commits.get(&key))
                .is_none_or(needs_fetch)
    });
    if needs {
        store
            .load_commits(repo, &ref_name, skip, COMMITS_PAGE_SIZE)
            .await
            .ok();
    }
}

async fn fetch_commit(store: &AnvilStore, repo: &str, sha: &str) {
    let needs = store.read_state(|s| {
        s.capabilities.supports_browse()
            && s.repo(repo)
                .and_then(|r| r.commit_details.get(sha))
                .is_none_or(needs_initial)
    });
    if needs {
        store.load_commit(repo, sha).await.ok();
    }
}

async fn fetch_compare(store: &AnvilStore, repo: &str, base: &str, head: &str, three_dot: bool) {
    let sep = if three_dot { "..." } else { ".." };
    let key = format!("{base}{sep}{head}");
    let needs_cmp = store.read_state(|s| {
        s.capabilities.supports_browse()
            && s.repo(repo)
                .and_then(|r| r.compares.get(&key))
                .is_none_or(needs_fetch)
    });
    if needs_cmp {
        store.load_compare(repo, base, head, three_dot).await.ok();
    }
    fetch_prs(store, repo, true).await;
    let head_sha = store.read_state(|s| {
        s.repo(repo)
            .and_then(|r| r.compares.get(&key))
            .and_then(|c| c.data.as_ref())
            .map(|c| c.head_sha.clone())
    });
    if let Some(sha) = head_sha {
        ensure_checks(store, repo, &sha).await;
    }
}

async fn fetch_branches(store: &AnvilStore, repo: &str) {
    let needs = store.read_state(|s| {
        s.capabilities.supports_browse() && s.repo(repo).is_none_or(|r| needs_fetch(&r.branches))
    });
    if needs {
        store.load_branches(repo).await.ok();
    }
}

async fn fetch_prs(store: &AnvilStore, repo: &str, open_only: bool) {
    store.dispatch(Action::SetPrsFilter {
        repo: repo.to_owned(),
        open_only,
    });
    let needs = store.read_state(|s| {
        s.repo(repo)
            .map(|r| r.prs.get(open_only))
            .is_none_or(needs_fetch)
    });
    if needs {
        store.load_prs(repo, open_only).await.ok();
    }
    let shas: Vec<String> = store.read_state(|s| {
        s.repo(repo)
            .and_then(|r| r.prs.get(open_only).data.as_ref())
            .map_or_default(|list| {
                list.iter()
                    .take(PR_CHECKS_PREFETCH_LIMIT)
                    .filter(|p| p.state == "open")
                    .map(|p| p.head_sha.clone())
                    .collect()
            })
    });
    for sha in shas {
        ensure_checks(store, repo, &sha).await;
    }
}

async fn fetch_pr_detail(store: &AnvilStore, repo: &str, number: u64, tab: PrTab) {
    let needs_pr = store.read_state(|s| {
        s.repo(repo)
            .and_then(|r| r.pr_details.get(&number))
            .is_none_or(|d| needs_fetch(&d.pr))
    });
    if needs_pr {
        store.load_pr(repo, number).await.ok();
    }
    let pr_meta = store.read_state(|s| {
        s.repo(repo)
            .and_then(|r| r.pr_details.get(&number))
            .and_then(|d| d.pr.data.as_ref())
            .map(|p| (p.head_sha.clone(), p.issue))
    });
    let Some((sha, linked_issue)) = pr_meta else {
        return;
    };
    ensure_checks(store, repo, &sha).await;
    if tab != PrTab::Checks {
        let needs_comments = store.read_state(|s| {
            s.repo(repo)
                .and_then(|r| r.pr_details.get(&number))
                .is_none_or(|d| needs_fetch(&d.comments))
        });
        if needs_comments {
            store.load_pr_comments(repo, number).await.ok();
        }
    }
    if tab == PrTab::Files {
        let needs_diff = store.read_state(|s| {
            s.repo(repo)
                .and_then(|r| r.pr_details.get(&number))
                .is_none_or(|d| needs_fetch(&d.diff_raw))
        });
        if needs_diff {
            store.load_pr_diff(repo, number).await.ok();
        }
    } else if tab == PrTab::Conversation {
        ensure_events(store, Some(repo), anvil_client::PR_TIMELINE_EVENT_LIMIT).await;
        if let Some(issue_num) = linked_issue {
            ensure_issue_comments(store, repo, issue_num).await;
        }
    }
}

async fn fetch_issues(store: &AnvilStore, repo: &str, open_only: bool) {
    store.dispatch(Action::SetIssuesFilter {
        repo: repo.to_owned(),
        open_only,
    });
    let needs = store.read_state(|s| {
        s.repo(repo)
            .map(|r| r.issues.get(open_only))
            .is_none_or(needs_fetch)
    });
    if needs {
        store.load_issues(repo, open_only).await.ok();
    }
}

async fn fetch_issue_detail(store: &AnvilStore, repo: &str, number: u64) {
    let needs_issue = store.read_state(|s| {
        s.repo(repo)
            .and_then(|r| r.issue_details.get(&number))
            .is_none_or(|d| needs_fetch(&d.issue))
    });
    if needs_issue {
        store.load_issue(repo, number).await.ok();
    }
    ensure_issue_comments(store, repo, number).await;
}

async fn ensure_issue_comments(store: &AnvilStore, repo: &str, number: u64) {
    let needs = store.read_state(|s| {
        s.repo(repo)
            .and_then(|r| r.issue_details.get(&number))
            .is_none_or(|d| needs_fetch(&d.comments))
    });
    if needs {
        store.load_issue_comments(repo, number).await.ok();
    }
}

async fn ensure_checks(store: &AnvilStore, repo: &str, sha: &str) {
    if sha.is_empty() {
        return;
    }
    let needs = store.read_state(|s| {
        s.repo(repo)
            .and_then(|r| r.checks.get(sha))
            .is_none_or(needs_fetch)
    });
    if needs {
        store.load_checks(repo, sha).await.ok();
    }
}

async fn fetch_search(store: &AnvilStore, repo: Option<&str>, query: &str) {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return;
    }
    let key = SearchKey {
        repo: repo.map(str::to_owned),
        query: trimmed.to_owned(),
        git_ref: None,
        limit: None,
    };
    let needs = store.read_state(|s| s.searches.get(&key).is_none_or(needs_fetch));
    if !needs {
        return;
    }
    if let Some(repo_name) = repo {
        store.search_repo(repo_name, trimmed, None, None).await.ok();
    } else {
        store.search_all(trimmed, None).await.ok();
    }
}

async fn fetch_stats(store: &AnvilStore, repo: &str, git_ref: Option<&str>) {
    let resolved =
        store.read_state(|s| super::controller::stats_ref(s, repo, git_ref).map(str::to_owned));
    let key = resolved.as_deref().unwrap_or("");
    let needs = store.read_state(|s| {
        s.capabilities.supports_stats()
            && s.repo(repo)
                .and_then(|r| r.stats.get(key))
                .is_none_or(needs_fetch)
    });
    if needs {
        store.load_stats(repo, resolved.as_deref()).await.ok();
    }
    let commit = store.read_state(|s| {
        s.repo(repo)
            .and_then(|r| r.stats.get(key))
            .and_then(|e| e.data.as_ref())
            .map(|r| r.stats.commit.clone())
    });
    if let Some(sha) = commit {
        ensure_checks(store, repo, &sha).await;
    }
}

async fn fetch_settings(store: &AnvilStore, repo: &str) {
    let needs = store.read_state(|s| {
        s.capabilities.supports_protection()
            && s.repo(repo).is_none_or(|r| needs_fetch(&r.protection))
    });
    if needs {
        store.load_protection(repo).await.ok();
    }
}

fn resolve_default_branch(store: &AnvilStore, repo: &str) -> Option<String> {
    store.read_state(|s| {
        s.repos
            .data
            .as_deref()
            .and_then(|list| list.iter().find(|r| r.name == repo))
            .map(|r| r.default_branch.clone())
    })
}
