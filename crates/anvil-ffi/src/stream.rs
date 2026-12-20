//! Foreign callback traits, non-blocking cancel gates, and subscription handles for live SSE
//! events and reducer state snapshots.

use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use tokio::sync::watch;
use tokio::task::AbortHandle;

use crate::error::FfiError;
use crate::models::{FfiAppSnapshot, FfiConnectionState, FfiPromotionStep, FfiStreamUpdate};
use crate::runtime;

/// Callback implemented by Swift to receive live `/api/v1/stream` connection states and ticks.
///
/// Ownership note: the returned [`StreamSubscription`] retains a strong reference to this
/// listener until [`StreamSubscription::cancel`] is called or the stream terminates. If the same
/// Swift object both implements this protocol and stores the [`StreamSubscription`], either call
/// `cancel()` explicitly on teardown or forward callbacks through a weak Swift proxy to avoid a
/// retain cycle.
#[uniffi::export(with_foreign)]
pub trait AnvilEventListener: Send + Sync {
    /// Called whenever the SSE connection state changes.
    fn on_state_change(&self, state: FfiConnectionState);
    /// Called whenever an SSE update (`init` or `tick`) arrives.
    fn on_update(&self, update: FfiStreamUpdate);
    /// Called once if the stream terminates permanently (terminal HTTP error or unexpected panic).
    fn on_end(&self, error: Option<FfiError>);
}

/// Callback implemented by Swift (`@Observable` store) to receive updated top-level state snapshots.
///
/// Ownership note: the returned [`StreamSubscription`] retains a strong reference to this
/// observer until [`StreamSubscription::cancel`] is called. If the same Swift object both
/// implements this protocol and stores the [`StreamSubscription`], either call `cancel()`
/// explicitly on teardown or forward callbacks through a weak Swift proxy to avoid a retain cycle.
#[uniffi::export(with_foreign)]
pub trait StateObserver: Send + Sync {
    /// Called with the initial snapshot and after every reducer revision bump.
    fn on_snapshot(&self, snapshot: FfiAppSnapshot);
}

/// Optional progress callback for one-click promotion (`find` -> `open` -> `merge` -> `done`).
#[uniffi::export(with_foreign)]
pub trait PromoteListener: Send + Sync {
    /// Called as promotion transitions through each step.
    fn on_step(&self, step: FfiPromotionStep);
}

/// Non-blocking cancel gate: once `close()` returns, no new foreign callback starts and the
/// gate's strong reference to the foreign callback is released immediately.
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
///
/// Cancelling is non-blocking, safe to call from inside a listener callback, and immediately
/// releases Rust's strong reference to the foreign listener/observer. Dropping the handle also
/// cancels the subscription.
///
/// Ownership note: if a Swift object both implements [`StateObserver`] or [`AnvilEventListener`]
/// and holds this `StreamSubscription`, neither will be deallocated until `cancel()` is called
/// unless the callback is forwarded through a weak Swift proxy.
#[derive(uniffi::Object)]
pub struct StreamSubscription {
    cancel_tx: watch::Sender<bool>,
    task: AbortHandle,
    close_gate: Arc<dyn Fn() + Send + Sync>,
}

#[uniffi::export]
impl StreamSubscription {
    /// Stops the subscription immediately without blocking; no new listener calls start afterwards
    /// and Rust's strong reference to the foreign listener/observer is released.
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
    /// Spawns a guarded stream task and watches for unexpected panics so `on_end` is still fired.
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

    /// Spawns a guarded state-observer task.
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
