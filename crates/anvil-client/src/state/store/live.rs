use std::convert::Infallible;

use tokio::sync::watch;

use super::super::code::{repo_of, shown_code};
use super::super::{Action, FetchTarget};
use super::AnvilStore;
use crate::live::Moved;
use crate::saved::SavedServer;

impl AnvilStore {
    /// Shows what [`Self::save`] kept until the server answers; false if `raw` is from another server.
    #[must_use]
    pub fn restore(&self, raw: &str) -> bool {
        let Some(saved) = SavedServer::decode(raw, &self.client) else {
            return false;
        };
        self.dispatch(Action::SavedRestored(saved));
        true
    }

    /// Text that lets the next start show what is known now at once; `None` if that is nothing.
    #[must_use]
    pub fn save(&self) -> Option<String> {
        self.read_state(|s| {
            SavedServer::new(
                &self.client,
                s.repos.data.clone(),
                s.repo_activity(),
                s.known_capabilities.as_ref(),
            )
            .encode()
        })
    }

    /// Checks the code cached for `target` against its branch: `No` also marks it fresh, `Yes` means load it, `Unknown` leaves it stale and tells [`Self::open_checks`].
    pub async fn confirm_code(&self, target: &FetchTarget) -> Moved {
        let Some(repo) = repo_of(target) else {
            return Moved::Yes;
        };
        let Some(shown) = self.read_state(|s| shown_code(s, target)) else {
            return Moved::Yes;
        };
        let mut moved = Moved::No;
        for (git_ref, commit) in &shown.tips {
            let tip = match &shown.runs {
                Some(runs) => self.client.stats_changed(repo, git_ref, commit, runs).await,
                None => self.client.has_moved(repo, git_ref, commit).await,
            };
            moved = moved.or(tip);
        }
        match moved {
            Moved::No => {
                self.dispatch(Action::CodeConfirmed {
                    target: target.clone(),
                    version: shown.version,
                });
            }
            Moved::Unknown => self.open_checks.send_modify(|n| *n = n.wrapping_add(1)),
            Moved::Yes => {}
        }
        moved
    }

    /// Changes whenever a code check got no answer, so the caller must check that code again.
    #[must_use]
    pub fn open_checks(&self) -> watch::Receiver<u64> {
        self.open_checks.subscribe()
    }

    pub(super) async fn recheck_undecided_capabilities(&self) -> Infallible {
        let mut revisions = self.subscribe();
        let mut attempt = 0;
        loop {
            if self.read_state(|s| s.capabilities.is_settled()) {
                attempt = 0;
                if revisions.changed().await.is_err() {
                    std::future::pending::<()>().await;
                }
                continue;
            }
            self.client.recheck_pause(attempt).await;
            attempt = attempt.saturating_add(1);
            let (known, repos) = self.read_state(|s| {
                let repos = s.repos.data.clone().unwrap_or_default();
                (s.capabilities.clone(), repos)
            });
            if known.is_settled() {
                continue;
            }
            let caps = self.client.recheck_capabilities(&known, &repos).await;
            if self.read_state(|s| s.capabilities == known) {
                self.dispatch(Action::CapabilitiesDetected(caps));
            }
        }
    }
}
