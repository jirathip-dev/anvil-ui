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
