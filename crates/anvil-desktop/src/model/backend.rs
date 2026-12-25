mod routes;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use anvil_client::{
    Action, AnvilClient, AnvilStore, AppState, BranchProtection, Capabilities, ClientConfig,
    ClientError, CommitSummary, CreateIssueRequest, CreatePrRequest, Issue, IssueComment,
    LineAnchor, LiveRefresh, MdImage, MergeConfirmation, MirrorPushRequest, MirrorPushResult,
    PromotionPair, PromotionStep, PullRequest, RunningLoads, StreamUpdate, SvgImage,
    UpdateIssueRequest, UpdatePrRequest, UpdateProtectionRequest,
};
use tokio::runtime::{Builder, Runtime};
use tokio::sync::{mpsc, watch};

use routes::{bootstrap_and_fetch, fetch_route, fetch_search};

use super::config::write_private;
use super::route::Route;
use super::updater::{
    AvailableUpdate, InstallStage, UpdateState, UpdaterConfig, check_for_update,
    download_verify_and_swap, map_check_outcome, relaunch_app_bundle, running_app_bundle_path,
};

const SEARCH_DEBOUNCE: Duration = Duration::from_millis(200);

/// High-level notification emitted from the background Tokio runtime to the UI shell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackendEvent {
    StateChanged(u64),
    CapabilitiesReady,
    CapabilitiesChanged,
    StreamTick,
    PromoteProgress(PromotionStep),
    UpdateStateChanged(UpdateState),
    UpdateReadyToRelaunch,
}

#[derive(Clone, Default)]
struct Shown {
    route: Arc<Mutex<Option<Route>>>,
    loads: RunningLoads,
    saved_path: Option<PathBuf>,
}

impl Shown {
    fn show(&self, route: &Route) {
        *self.route.lock().unwrap_or_else(PoisonError::into_inner) = Some(route.clone());
    }

    fn route(&self) -> Route {
        self.route
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .unwrap_or(Route::Repos)
    }

    fn restore(&self, store: &AnvilStore) {
        let Some(path) = &self.saved_path else { return };
        if let Ok(raw) = std::fs::read_to_string(path)
            && !store.restore(&raw)
        {
            std::fs::remove_file(path).ok();
        }
    }

    fn keep(&self, store: &AnvilStore) {
        if let Some(path) = &self.saved_path
            && !store.read_state(|s| s.repos_saved)
            && let Some(raw) = store.save()
        {
            write_private(path, &raw).ok();
        }
    }
}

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
    shown: Shown,
    search_task: Mutex<Option<tokio::task::JoinHandle<()>>>,
    event_tx: mpsc::UnboundedSender<BackendEvent>,
    event_rx: Mutex<Option<mpsc::UnboundedReceiver<BackendEvent>>>,
}

impl DesktopBackend {
    pub(crate) fn connect(
        config: ClientConfig,
        saved_path: Option<PathBuf>,
    ) -> Result<Self, ClientError> {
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
        let shown = Shown {
            saved_path,
            ..Shown::default()
        };
        shown.restore(&store);
        let cancel_tx = spawn_store_watchers(&runtime, &store, &event_tx, &shown);
        Ok(Self {
            runtime,
            store: Mutex::new(store),
            stream_cancel: Mutex::new(cancel_tx),
            shown,
            search_task: Mutex::new(None),
            event_tx,
            event_rx: Mutex::new(Some(event_rx)),
        })
    }

    #[must_use]
    pub(crate) fn take_event_receiver(&self) -> Option<mpsc::UnboundedReceiver<BackendEvent>> {
        self.event_rx
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }

    #[must_use]
    pub(crate) fn store(&self) -> AnvilStore {
        self.store
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub(crate) fn read_state<R>(&self, f: impl FnOnce(&AppState) -> R) -> R {
        self.store().read_state(f)
    }

    pub(crate) fn spawn<F>(&self, fut: F)
    where
        F: std::future::Future<Output = ()> + Send + 'static,
    {
        self.runtime.spawn(fut);
    }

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

    pub(crate) fn reconnect(&self, config: ClientConfig) -> Result<(), ClientError> {
        let client = AnvilClient::new(config)?;
        let next_store = AnvilStore::new(client);
        let previous = self.store();
        if previous.client().base_url() == next_store.client().base_url() {
            let known = previous.read_state(|s| s.capabilities.clone());
            if known != Capabilities::default() {
                next_store.dispatch(Action::CapabilitiesDetected(known));
            }
        }
        self.shown.restore(&next_store);
        let next_cancel =
            spawn_store_watchers(&self.runtime, &next_store, &self.event_tx, &self.shown);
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

    pub(crate) fn bootstrap(&self, route: &Route) {
        self.shown.show(route);
        let shown = self.shown.clone();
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
                shown.keep(&store);
                event_tx.send(BackendEvent::CapabilitiesReady).ok();
            }
        });
    }

    pub(crate) fn ensure_route_data(&self, route: &Route) {
        self.shown.show(route);
        let load = self.shown.loads.begin();
        let store = self.store();
        let route = route.clone();
        self.spawn(async move {
            let _load = load;
            fetch_route(&store, &route).await;
        });
    }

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

    pub(crate) fn on_runtime<T, F>(&self, fut: F) -> OnRuntime<T>
    where
        T: Send + 'static,
        F: std::future::Future<Output = Result<T, ClientError>> + Send + 'static,
    {
        OnRuntime(self.runtime.spawn(fut))
    }

    pub(crate) fn load_image(&self, image: MdImage) -> OnRuntime<Arc<SvgImage>> {
        let client = self.store().client().clone();
        self.on_runtime(async move { client.get_image(&image).await })
    }

    pub(crate) fn create_pr(&self, repo: &str, req: CreatePrRequest) -> OnRuntime<PullRequest> {
        let (store, repo) = (self.store(), repo.to_owned());
        self.on_runtime(async move { store.create_pr(&repo, &req).await })
    }

    pub(crate) fn update_pr(
        &self,
        repo: &str,
        number: u64,
        patch: UpdatePrRequest,
    ) -> OnRuntime<PullRequest> {
        let (store, repo) = (self.store(), repo.to_owned());
        self.on_runtime(async move { store.update_pr(&repo, number, &patch).await })
    }

    pub(crate) async fn create_issue(
        &self,
        repo: &str,
        req: &CreateIssueRequest,
    ) -> Result<Issue, ClientError> {
        self.store().create_issue(repo, req).await
    }

    pub(crate) async fn update_issue(
        &self,
        repo: &str,
        number: u64,
        patch: &UpdateIssueRequest,
    ) -> Result<Issue, ClientError> {
        self.store().update_issue(repo, number, patch).await
    }

    pub(crate) async fn create_issue_comment(
        &self,
        repo: &str,
        number: u64,
        body: &str,
    ) -> Result<IssueComment, ClientError> {
        self.store().create_issue_comment(repo, number, body).await
    }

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

    pub(crate) async fn merge_pr(
        &self,
        repo: &str,
        number: u64,
        expected_head: &str,
        confirmation: &MergeConfirmation,
    ) -> Result<PullRequest, ClientError> {
        self.store()
            .merge_pr(repo, number, expected_head, confirmation)
            .await
    }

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

    pub(crate) async fn update_protection(
        &self,
        repo: &str,
        patch: &UpdateProtectionRequest,
    ) -> Result<BranchProtection, ClientError> {
        self.store().update_protection(repo, patch).await
    }

    pub(crate) async fn mirror_push(
        &self,
        repo: &str,
        req: &MirrorPushRequest,
    ) -> Result<MirrorPushResult, ClientError> {
        self.store().mirror_push(repo, req).await
    }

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

    #[cfg(test)]
    pub(crate) fn block_on<F: std::future::Future>(&self, fut: F) -> F::Output {
        self.runtime.block_on(fut)
    }

    #[cfg(test)]
    pub(crate) async fn bootstrap_route(&self, route: &Route) {
        let store = self.store();
        bootstrap_and_fetch(&store, route).await;
    }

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

fn spawn_store_watchers(
    runtime: &Runtime,
    store: &AnvilStore,
    event_tx: &mpsc::UnboundedSender<BackendEvent>,
    shown: &Shown,
) -> watch::Sender<bool> {
    let (cancel_tx, cancel_rx) = watch::channel(false);
    spawn_revision_watcher(runtime, store, cancel_rx.clone(), event_tx.clone());
    spawn_code_recheck(runtime, store.clone(), cancel_rx.clone(), shown.clone());
    spawn_sse_loop(runtime, store.clone(), cancel_rx, event_tx, shown);
    cancel_tx
}

fn spawn_revision_watcher(
    runtime: &Runtime,
    store: &AnvilStore,
    mut cancel: watch::Receiver<bool>,
    event_tx: mpsc::UnboundedSender<BackendEvent>,
) {
    let mut rev_rx = store.subscribe();
    let store = store.clone();
    let mut known = store.read_state(|s| s.capabilities.clone());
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
                    if store.read_state(|s| s.capabilities != known) {
                        known = store.read_state(|s| s.capabilities.clone());
                        event_tx.send(BackendEvent::CapabilitiesChanged).ok();
                    }
                }
            }
        }
    });
}

fn spawn_code_recheck(
    runtime: &Runtime,
    store: AnvilStore,
    mut cancel: watch::Receiver<bool>,
    shown: Shown,
) {
    let mut open = store.open_checks();
    runtime.spawn(async move {
        let recheck = async {
            let mut attempt = 0_u32;
            while open.changed().await.is_ok() {
                store.client().recheck_pause(attempt).await;
                let load = shown.loads.begin();
                fetch_route(&store, &shown.route()).await;
                drop(load);
                attempt = match open.has_changed() {
                    Ok(true) => attempt.saturating_add(1),
                    _ => 0,
                };
            }
        };
        tokio::select! {
            () = recheck => {}
            _ = cancel.wait_for(|stopped| *stopped) => {}
        }
    });
}

fn spawn_sse_loop(
    runtime: &Runtime,
    store: AnvilStore,
    cancel_rx: watch::Receiver<bool>,
    event_tx: &mpsc::UnboundedSender<BackendEvent>,
    shown: &Shown,
) {
    let live = LiveRefresh::default();
    let (handle, event_tx, shown) = (runtime.handle().clone(), event_tx.clone(), shown.clone());
    runtime.spawn(async move {
        let mut saw_connect = false;
        let refresh_store = store.clone();
        let cancelled = cancel_rx.clone();
        let on_update = move |update| {
            let refresh = match update {
                StreamUpdate::Init => std::mem::replace(&mut saw_connect, true),
                StreamUpdate::Tick => true,
                StreamUpdate::Unknown { .. } => false,
            };
            if !refresh {
                return;
            }
            let (live, store, cancelled) = (live.clone(), refresh_store.clone(), cancelled.clone());
            let (event_tx, shown) = (event_tx.clone(), shown.clone());
            handle.spawn(async move {
                live.run(|| refresh_shown(&store, &cancelled, &event_tx, &shown))
                    .await;
            });
        };
        drop(store.run_stream(cancel_rx, |_| {}, on_update).await);
    });
}

async fn refresh_shown(
    store: &AnvilStore,
    cancelled: &watch::Receiver<bool>,
    event_tx: &mpsc::UnboundedSender<BackendEvent>,
    shown: &Shown,
) {
    shown.loads.idle().await;
    if *cancelled.borrow() {
        return;
    }
    event_tx.send(BackendEvent::StreamTick).ok();
    let route = shown.route();
    fetch_route(store, &route).await;
    if !*cancelled.borrow() {
        shown.keep(store);
    }
}
