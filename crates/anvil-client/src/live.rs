use std::future::Future;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::sync::watch;

use crate::error::ClientError;

/// Milliseconds a refresh waits so stream ticks that arrive close together share it.
pub const TICK_GROUP_MS: u64 = 500;

/// Answer to whether the code on screen is still what its branch holds; after `Unknown` keep it marked stale and ask again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moved {
    No,
    Yes,
    Unknown,
}

impl Moved {
    /// Combines two checks of one screen: a move wins, then an open question.
    #[must_use]
    pub const fn or(self, other: Self) -> Self {
        match (self, other) {
            (Self::Yes, _) | (_, Self::Yes) => Self::Yes,
            (Self::Unknown, _) | (_, Self::Unknown) => Self::Unknown,
            (Self::No, Self::No) => Self::No,
        }
    }

    pub(crate) const fn known(self) -> Option<bool> {
        match self {
            Self::No => Some(false),
            Self::Yes => Some(true),
            Self::Unknown => None,
        }
    }

    pub(crate) fn from_reply<T>(
        reply: Result<T, ClientError>,
        moved: impl FnOnce(T) -> bool,
    ) -> Self {
        match reply {
            Ok(value) => {
                if moved(value) {
                    Self::Yes
                } else {
                    Self::No
                }
            }
            Err(err) if err.is_retryable() => Self::Unknown,
            Err(_) => Self::Yes,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Idle,
    Waiting,
    Running,
    RunningAgain,
}

/// Groups stream ticks into refreshes that run one at a time and always finish.
#[derive(Debug, Clone, Default)]
pub struct LiveRefresh {
    phase: Arc<Mutex<Phase>>,
}

impl LiveRefresh {
    fn step<R>(&self, f: impl FnOnce(&mut Phase) -> R) -> R {
        f(&mut self.phase.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Records a tick; true if the caller must now drive a refresh, false if one already covers it.
    #[must_use]
    pub fn request(&self) -> bool {
        self.step(|phase| {
            let idle = *phase == Phase::Idle;
            *phase = match *phase {
                Phase::Idle | Phase::Waiting => Phase::Waiting,
                Phase::Running | Phase::RunningAgain => Phase::RunningAgain,
            };
            idle
        })
    }

    /// Waits for the ticks that belong together, then starts the refresh.
    pub async fn settle(&self) {
        pause(Duration::from_millis(TICK_GROUP_MS)).await;
        self.step(|phase| *phase = Phase::Running);
    }

    /// Ends the refresh; true if a tick arrived meanwhile and the caller must settle and refresh again.
    #[must_use]
    pub fn finish(&self) -> bool {
        self.step(|phase| {
            let again = *phase == Phase::RunningAgain;
            *phase = if again { Phase::Waiting } else { Phase::Idle };
            again
        })
    }

    /// Records a tick and, unless one is already on its way, runs `refresh` until no tick is left over.
    pub async fn run<Fut>(&self, mut refresh: impl FnMut() -> Fut)
    where
        Fut: Future<Output = ()>,
    {
        if !self.request() {
            return;
        }
        loop {
            self.settle().await;
            refresh().await;
            if !self.finish() {
                return;
            }
        }
    }
}

/// Counts running loads, so a refresh can wait for them instead of cutting them short.
#[derive(Debug, Clone)]
pub struct RunningLoads {
    count: Arc<watch::Sender<usize>>,
}

impl Default for RunningLoads {
    fn default() -> Self {
        Self {
            count: Arc::new(watch::Sender::new(0)),
        }
    }
}

impl RunningLoads {
    /// Counts one load until the returned guard is dropped.
    #[must_use]
    pub fn begin(&self) -> LoadGuard {
        self.count.send_modify(|n| *n = n.saturating_add(1));
        LoadGuard {
            count: Arc::clone(&self.count),
        }
    }

    /// Waits until no load is running.
    pub async fn idle(&self) {
        let mut count = self.count.subscribe();
        let _closed = count.wait_for(|n| *n == 0).await.is_err();
    }
}

/// One running load counted by [`RunningLoads`].
#[derive(Debug)]
pub struct LoadGuard {
    count: Arc<watch::Sender<usize>>,
}

impl Drop for LoadGuard {
    fn drop(&mut self) {
        self.count.send_modify(|n| *n = n.saturating_sub(1));
    }
}

pub(crate) async fn pause(delay: Duration) {
    #[cfg(not(target_arch = "wasm32"))]
    tokio::time::sleep(delay).await;
    #[cfg(target_arch = "wasm32")]
    crate::http_wasm::sleep_ms(u64::try_from(delay.as_millis()).unwrap_or(u64::MAX)).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused(status: u16) -> Moved {
        let message = String::new();
        Moved::from_reply(Err::<(), _>(ClientError::Http { status, message }), |()| {
            false
        })
    }

    #[test]
    fn only_a_passing_failure_leaves_the_question_open() {
        for status in [408, 429, 500, 503] {
            assert_eq!(refused(status), Moved::Unknown, "{status}");
        }
        for status in [401, 403, 404] {
            assert_eq!(refused(status), Moved::Yes, "{status}");
        }
        assert_eq!(Moved::No.or(Moved::Unknown), Moved::Unknown);
        assert_eq!(Moved::Unknown.or(Moved::Yes), Moved::Yes);
        assert_eq!(Moved::No.or(Moved::No), Moved::No);
    }
}
