use std::future::Future;

use tokio::sync::watch;

use super::AnvilClient;
use crate::live::Moved;
use crate::models::{Branch, CheckRun};

const SHORT_COMMIT_LEN: usize = 7;

impl AnvilClient {
    /// Waits before recheck number `attempt`, backing off like the live stream.
    pub async fn recheck_pause(&self, attempt: u32) {
        let delay = self
            .retry_base
            .saturating_mul(2_u32.saturating_pow(attempt))
            .min(self.retry_max);
        crate::live::pause(delay).await;
    }

    /// Repeats `check` with growing pauses until the server can say; true if the code moved.
    pub async fn until_known<Fut>(&self, check: impl Fn() -> Fut) -> bool
    where
        Fut: Future<Output = Moved>,
    {
        let mut attempt = 0;
        loop {
            if let Some(moved) = check().await.known() {
                return moved;
            }
            self.recheck_pause(attempt).await;
            attempt = attempt.saturating_add(1);
        }
    }

    /// Hands `show` the branches of `repo` now and after every change of `refreshes`, until its sender is gone. A running request always finishes, and refreshes that arrive meanwhile share one more. While the server is out of reach it asks again with growing pauses, which a refresh cuts short.
    pub async fn follow_branches(
        &self,
        repo: &str,
        mut refreshes: watch::Receiver<u64>,
        show: impl Fn(Vec<Branch>),
    ) {
        let mut attempt = 0;
        loop {
            refreshes.mark_unchanged();
            let unanswered = match self.list_branches(repo).await {
                Ok(latest) => {
                    show(latest);
                    false
                }
                Err(err) => err.is_retryable(),
            };
            tokio::select! {
                tick = refreshes.changed() => {
                    if tick.is_err() {
                        return;
                    }
                    attempt = 0;
                }
                () = self.recheck_pause(attempt), if unanswered => {
                    attempt = attempt.saturating_add(1);
                }
            }
        }
    }

    /// Whether `git_ref` no longer points at `commit`, the one a code screen shows; a refusal such as `404` counts as moved, so the reload shows it.
    pub async fn has_moved(&self, repo: &str, git_ref: &str, commit: &str) -> Moved {
        if is_commit_name(git_ref, commit) {
            return Moved::No;
        }
        let reply = self.list_commits(repo, git_ref, 0, 1).await;
        Moved::from_reply(reply, |log| log.commit != commit)
    }

    /// Like [`Self::has_moved`] for a stats screen, which also shows the check `runs` of `commit`.
    pub async fn stats_changed(
        &self,
        repo: &str,
        git_ref: &str,
        commit: &str,
        runs: &[CheckRun],
    ) -> Moved {
        let (moved, latest) = tokio::join!(
            self.has_moved(repo, git_ref, commit),
            self.list_checks(repo, commit)
        );
        moved.or(Moved::from_reply(latest, |latest| {
            latest.len() != runs.len() || latest.iter().any(|run| !runs.contains(run))
        }))
    }
}

fn is_commit_name(git_ref: &str, commit: &str) -> bool {
    git_ref.len() >= SHORT_COMMIT_LEN
        && git_ref.bytes().all(|b| b.is_ascii_hexdigit())
        && commit.starts_with(git_ref)
}
