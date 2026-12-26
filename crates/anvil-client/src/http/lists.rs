use super::{AnvilClient, encode_segment};
use crate::error::ClientError;
use crate::models::{ForgeEvent, RepoInfo};
use crate::needs_look::FailingPr;

impl AnvilClient {
    /// `GET /api/v1/repos`.
    pub async fn list_repos(&self) -> Result<Vec<RepoInfo>, ClientError> {
        self.get_json("/repos").await
    }

    /// `GET /api/v1/events?limit={limit}&repo={repo}`.
    pub async fn list_events(
        &self,
        repo: Option<&str>,
        limit: usize,
    ) -> Result<Vec<ForgeEvent>, ClientError> {
        let mut path = format!("/events?limit={limit}");
        if let Some(name) = repo.filter(|r| !r.is_empty()) {
            path.push_str("&repo=");
            path.push_str(&encode_segment(name));
        }
        self.get_json(&path).await
    }

    /// `GET /api/v1/prs/failing`: every open, non-draft pull request in any repository whose newest commit has a failed check, in one request.
    pub async fn list_failing_prs(&self) -> Result<Vec<FailingPr>, ClientError> {
        self.get_json("/prs/failing").await
    }
}
