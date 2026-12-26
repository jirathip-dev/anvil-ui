use serde::{Deserialize, Serialize};

use crate::error::ClientError;
use crate::fmt::plural;
use crate::look::{Mark, failed_checks_mark};
use crate::route::{PrTab, Route};

/// Headline above the pull requests whose checks failed.
pub const NEEDS_LOOK_TITLE: &str = "Needs a look";
/// Label of the button that shows the rows after [`NEEDS_LOOK_ROWS`].
pub const SHOW_ALL_LABEL: &str = "Show all";
/// Rows shown before [`SHOW_ALL_LABEL`].
pub const NEEDS_LOOK_ROWS: usize = 5;

/// An open pull request with a failed check on its newest commit (`GET /api/v1/prs/failing`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FailingPr {
    pub repo: String,
    pub number: u64,
    pub title: String,
    pub head_branch: String,
    pub base_branch: String,
    pub head_sha: String,
    pub updated_at: i64,
    pub failed_checks: u64,
}

impl FailingPr {
    /// Name that is unique across repositories, such as `atlas#13`.
    #[must_use]
    pub fn name(&self) -> String {
        format!("{}#{}", self.repo, self.number)
    }

    /// Source and target branch.
    #[must_use]
    pub fn branches(&self) -> String {
        format!("{} → {}", self.head_branch, self.base_branch)
    }

    /// Mark for its failed checks.
    #[must_use]
    pub fn checks_mark(&self) -> Mark {
        failed_checks_mark(self.failed_checks)
    }

    /// The page that the row opens.
    #[must_use]
    pub fn route(&self) -> Route {
        Route::PrDetail {
            repo: self.repo.clone(),
            number: self.number,
            tab: PrTab::Conversation,
            target_comment: None,
        }
    }
}

/// What Repos starts with while checks are failing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NeedsLook<'a> {
    /// Number of failed checks in all of the pull requests, also those behind [`SHOW_ALL_LABEL`].
    pub summary: String,
    pub rows: &'a [FailingPr],
    /// True while some rows are behind [`SHOW_ALL_LABEL`].
    pub has_more: bool,
}

/// Decides what to show of `pulls`; `None` means that there is nothing to look at and no box is drawn.
#[must_use]
pub fn needs_look(pulls: &[FailingPr], show_all: bool) -> Option<NeedsLook<'_>> {
    if pulls.is_empty() {
        return None;
    }
    let failed = pulls
        .iter()
        .fold(0_u64, |sum, pr| sum.saturating_add(pr.failed_checks));
    let shown = if show_all {
        pulls.len()
    } else {
        pulls.len().min(NEEDS_LOOK_ROWS)
    };
    Some(NeedsLook {
        summary: plural(failed, "failed check"),
        rows: pulls.get(..shown).unwrap_or(pulls),
        has_more: shown < pulls.len(),
    })
}

/// What to say when the failing pull requests could not be loaded.
#[must_use]
pub fn look_problem(err: &ClientError) -> String {
    if err.is_not_found() {
        "This Anvil server cannot list failed checks. Update it to see them here.".to_owned()
    } else {
        format!("Failed checks could not be loaded: {err}")
    }
}
