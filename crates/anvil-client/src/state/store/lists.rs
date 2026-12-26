use super::super::{Action, EventsKey, FetchTarget};
use super::{AnvilStore, FetchGuard};
use crate::error::ClientError;
use crate::models::{ForgeEvent, RepoInfo};
use crate::needs_look::look_problem;

impl AnvilStore {
    /// Loads repositories and updates `AppState.repos`.
    pub async fn refresh_repos(&self) -> Result<Vec<RepoInfo>, ClientError> {
        let guard = FetchGuard::start(self, FetchTarget::Repos);
        let res = self.client.list_repos().await;
        let version = guard.version();
        guard.finish(Action::ReposLoaded {
            version,
            result: res.clone().map_err(|e| e.to_string()),
        });
        res
    }

    /// Loads the failing pull requests of every repository into `AppState.failing_prs`; a failed load keeps the last ones and says so in `error`.
    pub async fn refresh_failing_prs(&self) {
        let guard = FetchGuard::start(self, FetchTarget::FailingPrs);
        let res = self.client.list_failing_prs().await;
        let version = guard.version();
        guard.finish(Action::FailingPrsLoaded {
            version,
            result: res.map_err(|err| look_problem(&err)),
        });
    }

    /// Loads forge events and updates `AppState.events[(repo, limit)]`.
    pub async fn refresh_events(
        &self,
        repo: Option<&str>,
        limit: usize,
    ) -> Result<Vec<ForgeEvent>, ClientError> {
        let key = EventsKey {
            repo: repo.filter(|r| !r.is_empty()).map(str::to_owned),
            limit,
        };
        let guard = FetchGuard::start(self, FetchTarget::Events { key: key.clone() });
        let res = self.client.list_events(repo, limit).await;
        let version = guard.version();
        guard.finish(Action::EventsLoaded {
            key,
            version,
            result: res.clone().map_err(|e| e.to_string()),
        });
        res
    }
}
