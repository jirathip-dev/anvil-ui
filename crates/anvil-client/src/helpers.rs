//! Pure domain helpers shared across native clients: merge protection, promotion PR building,
//! check-state classification, settings list parsing, and mirror leak-check hit extraction.

use std::collections::HashSet;

use crate::error::ClientError;
use crate::models::{
    CheckClass, CheckRun, CheckSummary, CommitSummary, CreatePrRequest, PullRequest,
};

/// Default promotion branch pair (`staging` -> `main`).
pub const DEFAULT_PROMOTE_FROM: &str = "staging";
pub const DEFAULT_PROMOTE_TO: &str = "main";
const MAX_PROMOTION_COMMITS_LISTED: usize = 50;
const LEAK_MARKER: &str = "potential secret leak detected:";

/// Mirrors Anvil `service.rs` `merge_pr`: only `main` and `master` require explicit `allow_main`.
#[must_use]
pub fn is_protected_base(base: &str) -> bool {
    matches!(base, "main" | "master")
}

/// Validated merge authorization.
///
/// The only constructor that sets `allow_main = true` is [`Self::build`], which requires the user's
/// typed confirmation to match the protected base branch name verbatim.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeConfirmation {
    base_branch: String,
    allow_main: bool,
    actor: Option<String>,
}

impl MergeConfirmation {
    /// Builds a merge authorization for `base_branch`.
    ///
    /// For protected bases (`main` or `master`), `typed_confirmation` must equal `base_branch`
    /// exactly; otherwise returns [`ClientError::InvalidInput`].
    pub fn build(
        base_branch: impl Into<String>,
        typed_confirmation: &str,
        actor: Option<String>,
    ) -> Result<Self, ClientError> {
        let base_branch = base_branch.into();
        let allow_main = if is_protected_base(&base_branch) {
            if typed_confirmation != base_branch {
                return Err(ClientError::InvalidInput {
                    message: format!(
                        "merging into protected branch `{base_branch}` requires typing `{base_branch}` to confirm"
                    ),
                });
            }
            true
        } else {
            false
        };
        Ok(Self {
            base_branch,
            allow_main,
            actor: actor.filter(|a| !a.trim().is_empty()),
        })
    }

    /// Target base branch this confirmation was built for.
    #[must_use]
    pub fn base_branch(&self) -> &str {
        &self.base_branch
    }

    /// Whether `allow_main: true` should be sent on the wire.
    #[must_use]
    pub const fn allow_main(&self) -> bool {
        self.allow_main
    }

    /// Optional actor override for the merge commit/event.
    #[must_use]
    pub fn actor(&self) -> Option<&str> {
        self.actor.as_deref()
    }
}

/// Source and target branches for one-click promotion (e.g. `staging` -> `main`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromotionPair {
    pub from: String,
    pub to: String,
}

impl Default for PromotionPair {
    fn default() -> Self {
        Self {
            from: DEFAULT_PROMOTE_FROM.to_owned(),
            to: DEFAULT_PROMOTE_TO.to_owned(),
        }
    }
}

/// Progress step emitted during one-click promotion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PromotionStep {
    Find,
    Open,
    Merge {
        pr_number: u64,
    },
    Done {
        pr_number: u64,
        merge_sha: Option<String>,
    },
}

/// Offered for `base...staging` when `base` is protected (`main` / `master`); `None` otherwise.
#[must_use]
pub fn promotion_pair(base: &str, head: &str) -> Option<PromotionPair> {
    if head == DEFAULT_PROMOTE_FROM && is_protected_base(base) {
        Some(PromotionPair {
            from: head.to_owned(),
            to: base.to_owned(),
        })
    } else {
        None
    }
}

/// Returns the oldest open PR matching `pair.from` -> `pair.to` so repeated clicks reuse it.
#[must_use]
pub fn open_promotion_pr<'a>(
    prs: &'a [PullRequest],
    pair: &PromotionPair,
) -> Option<&'a PullRequest> {
    prs.iter()
        .filter(|pr| pr.state == "open" && pr.head_branch == pair.from && pr.base_branch == pair.to)
        .min_by_key(|pr| pr.number)
}

/// Builds the title and commit-summary body for a new promotion PR.
#[must_use]
pub fn build_promotion_pr_request(
    commits: &[CommitSummary],
    pair: &PromotionPair,
) -> CreatePrRequest {
    let mut lines: Vec<String> = commits
        .iter()
        .take(MAX_PROMOTION_COMMITS_LISTED)
        .map(|c| {
            let short: String = c.sha.chars().take(7).collect();
            format!("- {short} {}", c.summary).trim_end().to_owned()
        })
        .collect();
    if let Some(extra) = commits.len().checked_sub(MAX_PROMOTION_COMMITS_LISTED)
        && extra > 0
    {
        lines.push(format!("- … and {extra} more"));
    }
    let body = if lines.is_empty() {
        String::new()
    } else {
        let noun = if commits.len() == 1 {
            "commit"
        } else {
            "commits"
        };
        format!("Promotes {} {noun}:\n\n{}", commits.len(), lines.join("\n"))
    };
    CreatePrRequest {
        issue: None,
        head_branch: pair.from.clone(),
        base_branch: pair.to.clone(),
        title: format!("release: promote {} to {}", pair.from, pair.to),
        body,
    }
}

/// Classifies Anvil's free-text check-run `state` into a display bucket.
#[must_use]
pub fn classify_check_state(state: &str) -> CheckClass {
    match state.trim().to_ascii_lowercase().as_str() {
        "success" | "pass" | "passed" | "ok" | "green" => CheckClass::Ok,
        "pending" | "queued" | "running" | "in_progress" | "started" | "waiting" => {
            CheckClass::Warn
        }
        "fail" | "failed" | "failure" | "error" | "errored" | "cancelled" | "canceled"
        | "timed_out" | "red" => CheckClass::Bad,
        _ => CheckClass::Other,
    }
}

/// Summarizes check-run counts by class.
#[must_use]
pub fn summarize_checks(runs: &[CheckRun]) -> CheckSummary {
    let mut out = CheckSummary::default();
    for run in runs {
        match classify_check_state(&run.state) {
            CheckClass::Ok => out.ok += 1,
            CheckClass::Warn => out.warn += 1,
            CheckClass::Bad => out.bad += 1,
            CheckClass::Other => out.other += 1,
        }
        out.total += 1;
    }
    out
}

/// Sorts check runs: failing first, then pending, then other, then passing; by name
/// (case-insensitively, matching JS `localeCompare` for mixed-case names) within a group.
#[must_use]
pub fn sort_checks(runs: &[CheckRun]) -> Vec<CheckRun> {
    let mut sorted = runs.to_vec();
    sorted.sort_by(|a, b| {
        classify_check_state(&a.state)
            .cmp(&classify_check_state(&b.state))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.name.cmp(&b.name))
    });
    sorted
}

/// Splits comma- or whitespace-separated branch/check lists, removing empties and duplicates while preserving order.
#[must_use]
pub fn parse_settings_list(text: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for token in text.split(|c: char| c == ',' || c.is_whitespace()) {
        if !token.is_empty() && seen.insert(token) {
            out.push(token.to_owned());
        }
    }
    out
}

/// Extracts matched secret-leak hits from Anvil's `mirror_push` refusal message, if present.
#[must_use]
pub fn parse_leak_hits(message: &str) -> Option<Vec<String>> {
    let lower = message.to_ascii_lowercase();
    let pos = lower.find(LEAK_MARKER)?;
    let tail = message.get(pos + LEAK_MARKER.len()..)?.trim();
    let hits: Vec<String> = tail
        .split(';')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    Some(hits)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_pr(number: u64, state: &str, head: &str, base: &str) -> PullRequest {
        PullRequest {
            repo: "demo".into(),
            number,
            issue: None,
            head_branch: head.into(),
            base_branch: base.into(),
            title: "t".into(),
            body: String::new(),
            head_sha: "abc1234".into(),
            state: state.into(),
            labels: Vec::new(),
            merge_sha: None,
            created_at: 1,
            updated_at: 1,
            merged_at: None,
        }
    }

    fn sample_check(name: &str, state: &str) -> CheckRun {
        CheckRun {
            repo: "demo".into(),
            sha: "abc".into(),
            name: name.into(),
            state: state.into(),
            summary: String::new(),
            updated_at: 1,
        }
    }

    #[test]
    fn protected_base_matches_main_and_master_only() {
        assert!(is_protected_base("main"));
        assert!(is_protected_base("master"));
        assert!(!is_protected_base("staging"));
        assert!(!is_protected_base("Main"));
        assert!(!is_protected_base("main2"));
    }

    #[test]
    fn merge_confirmation_enforces_exact_typed_name_on_protected_bases() {
        let non_protected = MergeConfirmation::build("staging", "", Some("ui".into()));
        assert!(non_protected.is_ok());
        assert!(
            !non_protected
                .as_ref()
                .is_ok_and(MergeConfirmation::allow_main)
        );

        assert!(MergeConfirmation::build("main", "", None).is_err());
        assert!(MergeConfirmation::build("main", "Main", None).is_err());
        assert!(MergeConfirmation::build("main", "main ", None).is_err());

        let confirmed = MergeConfirmation::build("main", "main", Some("ui".into()));
        assert!(confirmed.as_ref().is_ok_and(MergeConfirmation::allow_main));
        assert_eq!(
            confirmed.as_ref().ok().and_then(MergeConfirmation::actor),
            Some("ui")
        );
    }

    #[test]
    fn promotion_helpers_match_web_ui_rules() {
        assert_eq!(
            promotion_pair("main", "staging"),
            Some(PromotionPair::default())
        );
        assert_eq!(
            promotion_pair("master", "staging"),
            Some(PromotionPair {
                from: "staging".into(),
                to: "master".into(),
            })
        );
        assert_eq!(promotion_pair("staging", "feat/x"), None);
        assert_eq!(promotion_pair("main", "feat/x"), None);

        let prs = vec![
            sample_pr(12, "open", "staging", "main"),
            sample_pr(5, "closed", "staging", "main"),
            sample_pr(8, "open", "staging", "main"),
            sample_pr(3, "open", "feat", "staging"),
        ];
        assert_eq!(
            open_promotion_pr(&prs, &PromotionPair::default()).map(|p| p.number),
            Some(8)
        );
    }

    #[test]
    fn promotion_pr_body_truncates_after_fifty_commits() {
        let commits: Vec<CommitSummary> = (0..52)
            .map(|i| CommitSummary {
                sha: format!("{i:07x}000000"),
                short_sha: format!("{i:07x}"),
                parents: Vec::new(),
                author_name: "a".into(),
                author_email: "a@b".into(),
                author_time: 0,
                committer_name: "a".into(),
                committer_email: "a@b".into(),
                committer_time: 0,
                summary: format!("commit {i}"),
                body: String::new(),
            })
            .collect();
        let req = build_promotion_pr_request(&commits, &PromotionPair::default());
        assert_eq!(req.title, "release: promote staging to main");
        assert!(req.body.starts_with("Promotes 52 commits:\n\n"));
        assert!(req.body.ends_with("- … and 2 more"));
    }

    #[test]
    fn checks_classify_summarize_and_sort_deterministically() {
        let runs = vec![
            sample_check("lint", "pass"),
            sample_check("build", "running"),
            sample_check("test", "failed"),
            sample_check("custom", "skipped"),
            sample_check("audit", "failure"),
        ];
        let sum = summarize_checks(&runs);
        assert_eq!(
            sum,
            CheckSummary {
                ok: 1,
                warn: 1,
                bad: 2,
                other: 1,
                total: 5,
            }
        );
        let names: Vec<String> = sort_checks(&runs).into_iter().map(|r| r.name).collect();
        assert_eq!(names, ["audit", "test", "build", "custom", "lint"]);
    }

    #[test]
    fn sort_checks_orders_mixed_case_names_case_insensitively() {
        let runs = vec![
            sample_check("lint", "pass"),
            sample_check("Build", "pass"),
            sample_check("audit", "pass"),
        ];
        let names: Vec<String> = sort_checks(&runs).into_iter().map(|r| r.name).collect();
        assert_eq!(names, ["audit", "Build", "lint"]);
    }

    #[test]
    fn settings_list_deduplicates_preserving_order() {
        assert_eq!(
            parse_settings_list("main, release/*\nstaging, main  "),
            vec!["main", "release/*", "staging"]
        );
    }
}
