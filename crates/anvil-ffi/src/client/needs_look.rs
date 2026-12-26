use anvil_client::{FailingPr, NEEDS_LOOK_TITLE, SHOW_ALL_LABEL};

use super::AnvilFfiClient;
use crate::look::FfiMark;
use crate::runtime;

/// An open pull request with a failed check on its newest commit.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiFailingPr {
    pub repo: String,
    pub number: u64,
    pub title: String,
    pub head_branch: String,
    pub base_branch: String,
    pub head_sha: String,
    pub updated_at: i64,
    pub failed_checks: u64,
}

impl From<FailingPr> for FfiFailingPr {
    fn from(pr: FailingPr) -> Self {
        Self {
            repo: pr.repo,
            number: pr.number,
            title: pr.title,
            head_branch: pr.head_branch,
            base_branch: pr.base_branch,
            head_sha: pr.head_sha,
            updated_at: pr.updated_at,
            failed_checks: pr.failed_checks,
        }
    }
}

impl From<FfiFailingPr> for FailingPr {
    fn from(pr: FfiFailingPr) -> Self {
        Self {
            repo: pr.repo,
            number: pr.number,
            title: pr.title,
            head_branch: pr.head_branch,
            base_branch: pr.base_branch,
            head_sha: pr.head_sha,
            updated_at: pr.updated_at,
            failed_checks: pr.failed_checks,
        }
    }
}

/// The failing pull requests as last loaded. `problem` says why the newest load failed.
#[derive(Debug, Clone, Default, PartialEq, Eq, uniffi::Record)]
pub struct FfiFailingPrs {
    pub pulls: Vec<FfiFailingPr>,
    pub problem: Option<String>,
}

/// One row under the headline; it opens pull request `number` of `repo`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiLookRow {
    pub repo: String,
    pub number: u64,
    pub name: String,
    pub title: String,
    pub branches: String,
    pub updated_at: i64,
    pub checks: FfiMark,
}

impl From<&FailingPr> for FfiLookRow {
    fn from(pr: &FailingPr) -> Self {
        Self {
            repo: pr.repo.clone(),
            number: pr.number,
            name: pr.name(),
            title: pr.title.clone(),
            branches: pr.branches(),
            updated_at: pr.updated_at,
            checks: pr.checks_mark().into(),
        }
    }
}

/// What Repos starts with while checks are failing. `show_all` labels the button for the rows that are left out.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiNeedsLook {
    pub title: String,
    pub summary: String,
    pub rows: Vec<FfiLookRow>,
    pub show_all: Option<String>,
}

/// Decides what to show of `pulls`; `None` means that there is nothing to look at.
#[uniffi::export]
#[must_use]
pub fn needs_look(pulls: Vec<FfiFailingPr>, show_all: bool) -> Option<FfiNeedsLook> {
    let pulls: Vec<FailingPr> = pulls.into_iter().map(Into::into).collect();
    anvil_client::needs_look(&pulls, show_all).map(|look| FfiNeedsLook {
        title: NEEDS_LOOK_TITLE.to_owned(),
        rows: look.rows.iter().map(Into::into).collect(),
        show_all: look.has_more.then(|| SHOW_ALL_LABEL.to_owned()),
        summary: look.summary,
    })
}

#[uniffi::export]
impl AnvilFfiClient {
    /// Loads the failing pull requests of every repository in one request. After a failed load the last known ones stay, with the `problem` beside them.
    pub async fn failing_prs(&self) -> FfiFailingPrs {
        let store = self.store.clone();
        let loaded = runtime::run(async move {
            store.refresh_failing_prs().await;
            Ok(store.read_state(|s| FfiFailingPrs {
                pulls: s
                    .failing_prs
                    .data
                    .iter()
                    .flatten()
                    .cloned()
                    .map(Into::into)
                    .collect(),
                problem: s.failing_prs.error.clone(),
            }))
        });
        loaded.await.unwrap_or_else(|err| FfiFailingPrs {
            problem: Some(err.to_string()),
            ..FfiFailingPrs::default()
        })
    }
}
