use anvil_client::CheckRun;

use super::AnvilFfiClient;
use crate::models::{FfiAppSnapshot, FfiMoved, FfiStatsReport};
use crate::runtime;

#[uniffi::export]
impl AnvilFfiClient {
    /// Returns a snapshot of the top-level reducer state without cloning repo caches.
    #[must_use]
    pub fn snapshot(&self) -> FfiAppSnapshot {
        self.store.read_state(|state| FfiAppSnapshot::from(state))
    }

    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI hands exported functions owned values"
    )]
    #[must_use]
    /// Shows the list kept by [`Self::save`] until the server answers; false if it is from another server.
    pub fn restore(&self, saved: String) -> bool {
        self.store.restore(&saved)
    }

    /// Text to keep on the device for the next start; `None` if nothing is known yet.
    #[must_use]
    pub fn save(&self) -> Option<String> {
        self.store.save()
    }

    /// Whether `git_ref` no longer points at `commit`, the one a code screen shows.
    pub async fn has_moved(&self, repo: String, git_ref: String, commit: String) -> FfiMoved {
        let client = self.store.client().clone();
        runtime::run(async move { Ok(client.has_moved(&repo, &git_ref, &commit).await) })
            .await
            .map_or(FfiMoved::Unknown, Into::into)
    }

    /// Whether the branch or the checks of a shown stats report have changed.
    pub async fn stats_changed(&self, repo: String, report: FfiStatsReport) -> FfiMoved {
        let client = self.store.client().clone();
        let runs: Vec<CheckRun> = report.checks.runs.into_iter().map(Into::into).collect();
        runtime::run(async move {
            Ok(client
                .stats_changed(&repo, &report.git_ref, &report.stats.commit, &runs)
                .await)
        })
        .await
        .map_or(FfiMoved::Unknown, Into::into)
    }

    /// Waits before recheck number `attempt` of a check that got no answer.
    pub async fn recheck_pause(&self, attempt: u32) {
        let client = self.store.client().clone();
        let paused = runtime::run(async move {
            client.recheck_pause(attempt).await;
            Ok(())
        });
        paused.await.ok();
    }
}
