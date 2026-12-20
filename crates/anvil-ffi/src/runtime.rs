//! Dedicated tokio runtime for `anvil-ffi` so Swift's `async` calls await Rust work without
//! requiring a Rust executor on the caller thread.
//!
//! Dropping a Rust future returned by [`run`] aborts its spawned tokio task at the next `.await`.
//! Note that `UniFFI` 0.33's generated Swift bindings do not wire Swift `Task` cancellation to
//! Rust future cancellation, so cancelling a Swift `Task` awaiting an `async` FFI call lets the
//! underlying Rust request run to completion (bounded by the client's HTTP timeout). Use
//! [`crate::StreamSubscription::cancel`] for explicit Swift-initiated cancellation of long-lived
//! streams and state observers.

use std::future::Future;
use std::sync::OnceLock;

use tokio::runtime::{Builder, Runtime};
use tokio::task::{AbortHandle, JoinHandle};

use crate::error::FfiError;

fn runtime() -> Result<&'static Runtime, FfiError> {
    static RUNTIME: OnceLock<Result<Runtime, String>> = OnceLock::new();
    RUNTIME
        .get_or_init(|| {
            Builder::new_multi_thread()
                .worker_threads(2)
                .thread_name("anvil-ffi")
                .enable_all()
                .build()
                .map_err(|e| e.to_string())
        })
        .as_ref()
        .map_err(|message| FfiError::Local {
            message: message.clone(),
        })
}

/// Spawns `work` onto the bridge's tokio runtime.
pub(crate) fn spawn<F>(work: F) -> Result<JoinHandle<F::Output>, FfiError>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    Ok(runtime()?.spawn(work))
}

struct AbortOnDrop(AbortHandle);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Runs `work` on the bridge runtime and awaits it from any Rust executor.
///
/// Dropping the returned Rust future aborts `work` at its next `.await`. When called across
/// `UniFFI` 0.33 Swift bindings, cancelling the awaiting Swift `Task` does not drop this future,
/// so `work` runs until it finishes or hits the configured HTTP timeout.
pub(crate) async fn run<T, F>(work: F) -> Result<T, FfiError>
where
    F: Future<Output = Result<T, FfiError>> + Send + 'static,
    T: Send + 'static,
{
    let handle = spawn(work)?;
    let _abort = AbortOnDrop(handle.abort_handle());
    handle.await.map_err(|e| FfiError::Local {
        message: e.to_string(),
    })?
}

/// Runs a potentially blocking foreign listener callback via `block_in_place` so other bridge tasks
/// keep making progress on the worker pool.
pub(crate) fn blocking<R>(f: impl FnOnce() -> R) -> R {
    tokio::task::block_in_place(f)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "unit tests fail loudly")]

    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    use tokio::sync::Notify;

    use super::*;

    #[tokio::test(flavor = "multi_thread")]
    async fn dropping_awaited_call_aborts_background_work() {
        let finished = Arc::new(AtomicBool::new(false));
        let started = Arc::new(Notify::new());
        let call = run({
            let finished = Arc::clone(&finished);
            let started = Arc::clone(&started);
            async move {
                started.notify_one();
                std::future::pending::<()>().await;
                finished.store(true, Ordering::SeqCst);
                Ok(())
            }
        });
        let waiter = tokio::spawn(call);
        started.notified().await;
        waiter.abort();
        assert!(waiter.await.is_err());
        assert!(!finished.load(Ordering::SeqCst));
    }

    #[test]
    fn blocking_callback_does_not_starve_runtime() {
        let release = Arc::new(std::sync::Barrier::new(5));
        let handles: Vec<_> = (0..4)
            .map(|_| {
                let release = Arc::clone(&release);
                spawn(async move {
                    blocking(move || {
                        release.wait();
                    });
                })
                .unwrap()
            })
            .collect();
        let rt = runtime().unwrap();
        let quick = rt
            .block_on(async {
                tokio::time::timeout(Duration::from_secs(2), spawn(async { 42 }).unwrap()).await
            })
            .unwrap()
            .unwrap();
        assert_eq!(quick, 42);
        release.wait();
        for handle in handles {
            rt.block_on(handle).unwrap();
        }
    }
}
