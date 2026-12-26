use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use anvil_client::{LiveRefresh, StreamRefreshTracker};
use tokio::sync::watch;
use tokio::task::AbortHandle;

use crate::error::FfiError;
use crate::models::{FfiAppSnapshot, FfiConnectionState, FfiPromotionStep, FfiStreamUpdate};
use crate::runtime;

/// Callback implemented by Swift to receive live `/api/v1/stream` connection states and ticks.
#[uniffi::export(with_foreign)]
pub trait AnvilEventListener: Send + Sync {
    fn on_state_change(&self, state: FfiConnectionState);
    fn on_update(&self, update: FfiStreamUpdate);
    fn on_end(&self, error: Option<FfiError>);
}

/// Callback implemented by Swift (`@Observable` store) to receive updated top-level state snapshots.
#[uniffi::export(with_foreign)]
pub trait StateObserver: Send + Sync {
    fn on_snapshot(&self, snapshot: FfiAppSnapshot);
}

/// Optional progress callback for one-click promotion (`find` -> `open` -> `merge` -> `done`).
#[uniffi::export(with_foreign)]
pub trait PromoteListener: Send + Sync {
    fn on_step(&self, step: FfiPromotionStep);
}

/// Decides which stream updates need a refresh, and groups those into refreshes that run one at a time and always finish.
#[derive(Default, uniffi::Object)]
pub struct FfiLiveRefresh {
    inner: LiveRefresh,
    tracker: Mutex<StreamRefreshTracker>,
}

#[uniffi::export]
impl FfiLiveRefresh {
    /// Creates an idle refresh for one stream.
    #[uniffi::constructor]
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Records a connection state, so the first update after an outage leads to a refresh.
    pub fn on_state(&self, state: FfiConnectionState) {
        self.tracker
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .on_state(state.into());
    }

    /// Records an update; true if the caller must now settle, refresh and finish. The first `Init` follows the initial load, so it needs none.
    #[must_use]
    pub fn request(&self, update: FfiStreamUpdate) -> bool {
        let refresh = self
            .tracker
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .should_refresh(&update.into());
        refresh && self.inner.request()
    }

    /// Waits for the ticks that belong together, then starts the refresh.
    pub async fn settle(&self) {
        let inner = self.inner.clone();
        runtime::run(async move {
            inner.settle().await;
            Ok(())
        })
        .await
        .unwrap_or_default();
    }

    /// Ends the refresh; true if a tick arrived meanwhile and the caller must settle and refresh again.
    #[must_use]
    pub fn finish(&self) -> bool {
        self.inner.finish()
    }
}

pub(crate) struct Gate<T: ?Sized> {
    closed: AtomicBool,
    inner: Mutex<Option<Arc<T>>>,
}

impl<T: ?Sized> Gate<T> {
    pub(crate) fn new(inner: Arc<T>) -> Arc<Self> {
        Arc::new(Self {
            closed: AtomicBool::new(false),
            inner: Mutex::new(Some(inner)),
        })
    }

    pub(crate) fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        let dropped = self
            .inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        drop(dropped);
    }

    pub(crate) fn call(&self, f: impl FnOnce(&T)) {
        if self.closed.load(Ordering::SeqCst) {
            return;
        }
        let target = self
            .inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let Some(target) = target else {
            return;
        };
        runtime::blocking(|| {
            if !self.closed.load(Ordering::SeqCst) {
                f(&target);
            }
        });
    }
}

/// Handle to a running background SSE stream or state observer subscription.
#[derive(uniffi::Object)]
pub struct StreamSubscription {
    cancel_tx: watch::Sender<bool>,
    task: AbortHandle,
    close_gate: Arc<dyn Fn() + Send + Sync>,
}

#[uniffi::export]
impl StreamSubscription {
    /// Stops the subscription immediately without blocking; no new listener calls start afterwards and Rust's strong reference to the foreign listener/observer is released.
    pub fn cancel(&self) {
        (self.close_gate)();
        let _prev = self.cancel_tx.send_replace(true);
        self.task.abort();
    }

    /// True once the underlying background task has finished.
    #[must_use]
    pub fn is_finished(&self) -> bool {
        self.task.is_finished()
    }
}

impl Drop for StreamSubscription {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl StreamSubscription {
    pub(crate) fn start_stream<F>(
        listener: Arc<dyn AnvilEventListener>,
        build_future: impl FnOnce(watch::Receiver<bool>, Arc<Gate<dyn AnvilEventListener>>) -> F,
    ) -> Result<Arc<Self>, FfiError>
    where
        F: Future<Output = ()> + Send + 'static,
    {
        let (cancel_tx, cancel_rx) = watch::channel(false);
        let gate = Gate::new(listener);
        let task = runtime::spawn(build_future(cancel_rx, Arc::clone(&gate)))?;
        let abort = task.abort_handle();
        let watch_gate = Arc::clone(&gate);
        runtime::spawn(async move {
            if task.await.is_err_and(|e| e.is_panic()) {
                let err = FfiError::Local {
                    message: "the stream stopped unexpectedly after a panic".into(),
                };
                watch_gate.call(|l| l.on_end(Some(err)));
            }
            watch_gate.close();
        })?;
        let close_gate: Arc<dyn Fn() + Send + Sync> = Arc::new(move || gate.close());
        Ok(Arc::new(Self {
            cancel_tx,
            task: abort,
            close_gate,
        }))
    }

    pub(crate) fn start_observer<F>(
        observer: Arc<dyn StateObserver>,
        build_future: impl FnOnce(watch::Receiver<bool>, Arc<Gate<dyn StateObserver>>) -> F,
    ) -> Result<Arc<Self>, FfiError>
    where
        F: Future<Output = ()> + Send + 'static,
    {
        let (cancel_tx, cancel_rx) = watch::channel(false);
        let gate = Gate::new(observer);
        let task = runtime::spawn(build_future(cancel_rx, Arc::clone(&gate)))?;
        let abort = task.abort_handle();
        let close_gate: Arc<dyn Fn() + Send + Sync> = Arc::new(move || gate.close());
        Ok(Arc::new(Self {
            cancel_tx,
            task: abort,
            close_gate,
        }))
    }
}
