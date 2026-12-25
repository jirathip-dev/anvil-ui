use anvil_client::{MergeConfirmation, ShownPull};

use super::AnvilFfiClient;
use crate::error::FfiError;
use crate::models::{FfiCheckRun, FfiPullRequest};
use crate::runtime;

/// A pull request as a list shows it, with the checks of its head commit.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiShownPull {
    pub pr: FfiPullRequest,
    pub runs: Vec<FfiCheckRun>,
}

impl From<FfiShownPull> for ShownPull {
    fn from(shown: FfiShownPull) -> Self {
        Self {
            number: shown.pr.number,
            base_branch: shown.pr.base_branch,
            head_sha: shown.pr.head_sha,
            state: shown.pr.state,
            draft: shown.pr.draft,
            runs: shown.runs.into_iter().map(Into::into).collect(),
        }
    }
}

#[uniffi::export]
impl AnvilFfiClient {
    /// Merges the PR only while its head is still `expected_head`; otherwise fails with `FfiError::HeadChanged`.
    pub async fn merge_pr(
        &self,
        repo: String,
        number: u64,
        base_branch: String,
        expected_head: String,
        typed_confirmation: String,
    ) -> Result<FfiPullRequest, FfiError> {
        let store = self.store.clone();
        let confirmation = MergeConfirmation::build(base_branch, &typed_confirmation, None)?;
        runtime::run(async move {
            Ok(store
                .merge_pr(&repo, number, &expected_head, &confirmation)
                .await?
                .into())
        })
        .await
    }

    /// Numbers of the `pulls` of `repo` that may offer Merge at the commit they show. The conflict answer for a pair of commits is kept.
    pub async fn merge_offers(&self, repo: String, pulls: Vec<FfiShownPull>) -> Vec<u64> {
        let offers = self.offers.clone();
        let pulls: Vec<ShownPull> = pulls.into_iter().map(Into::into).collect();
        runtime::run(async move { Ok(offers.among(&repo, &pulls).await) })
            .await
            .unwrap_or_default()
    }
}
