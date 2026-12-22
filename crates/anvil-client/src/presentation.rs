//! Shared presentation decisions. The host continues to enforce all merge protections.
use crate::{CheckClass, CheckRun, ClientError, CreatePrRequest, PullRequest, UpdatePrRequest};

pub const STALE_SECONDS: i64 = 45;
pub const BAR_CYCLE_MS: u64 = 900;
pub const INLINE_SPACE: f32 = 8.0;
pub const ROW_SPACE: f32 = 12.0;
pub const SHEET_SPACE: f32 = 16.0;

#[must_use]
pub fn pull_state(state: &str, draft: bool) -> &str {
    if state == "open" && draft {
        "draft"
    } else {
        state
    }
}

impl PullRequest {
    #[must_use]
    pub fn display_state(&self) -> &str {
        pull_state(&self.state, self.draft)
    }

    /// Can the operator request a merge? Actual readiness is decided by branch policy and checks.
    #[must_use]
    pub fn can_request_merge(&self) -> bool {
        self.display_state() == "open"
    }

    pub(crate) fn require_ready_for_merge(&self) -> Result<(), ClientError> {
        if self.can_request_merge() {
            Ok(())
        } else {
            Err(ClientError::InvalidInput {
                message: format!(
                    "PR #{} is {}. Merge is unavailable.",
                    self.number,
                    self.display_state()
                ),
            })
        }
    }
}

#[must_use]
pub fn check_active(run: &CheckRun, live: bool, now: i64) -> bool {
    live && run.updated_at > 0
        && (0..=STALE_SECONDS).contains(&now.saturating_sub(run.updated_at))
        && matches!(
            run.state.trim().to_ascii_lowercase().as_str(),
            "running" | "in_progress" | "started"
        )
}

/// Reserve success styling for actual passing evidence, independently of branch policy.
#[must_use]
pub fn check_tone(runs: Option<&[CheckRun]>) -> CheckClass {
    let Some(runs) = runs.filter(|items| !items.is_empty()) else {
        return CheckClass::Other;
    };
    let summary = crate::summarize_checks(runs);
    if summary.bad > 0 {
        CheckClass::Bad
    } else if summary.warn > 0 {
        CheckClass::Warn
    } else if summary.other > 0 {
        CheckClass::Other
    } else {
        CheckClass::Ok
    }
}

impl CreatePrRequest {
    /// The operator selects the source. Never silently drop a mistyped issue link.
    pub fn from_fields(
        head: &str,
        base: &str,
        title: &str,
        body: &str,
        issue: &str,
    ) -> Result<Self, ClientError> {
        let number = issue.trim();
        let issue = if number.is_empty() {
            None
        } else {
            let digits = number.strip_prefix('#').unwrap_or(number);
            let parsed = digits
                .parse::<u64>()
                .ok()
                .filter(|n| *n > 0 && !digits.starts_with('+'));
            Some(parsed.ok_or_else(|| ClientError::InvalidInput {
                message: "Enter a positive issue number".into(),
            })?)
        };
        let request = Self {
            issue,
            head_branch: head.trim().into(),
            base_branch: base.trim().into(),
            title: title.trim().into(),
            body: body.into(),
        };
        request.validate()?;
        Ok(request)
    }

    pub(crate) fn validate(&self) -> Result<(), ClientError> {
        let message = if self.head_branch.trim().is_empty() || self.base_branch.trim().is_empty() {
            "Choose a source and target branch"
        } else if self.head_branch.trim() == self.base_branch.trim() {
            "Choose two different branches"
        } else if self.title.trim().is_empty() {
            return Err(pr_title_error());
        } else if self.issue == Some(0) {
            "Enter a positive issue number"
        } else {
            return Ok(());
        };
        Err(ClientError::InvalidInput {
            message: message.to_owned(),
        })
    }
}

impl UpdatePrRequest {
    /// Build a PR edit from the values the editor opened with. Only changed fields are sent,
    /// so an untouched field never overwrites a newer server value.
    pub fn from_edits(
        opened_title: &str,
        opened_body: &str,
        title: &str,
        body: &str,
    ) -> Result<Self, ClientError> {
        let title = title.trim();
        let request = Self {
            title: (title != opened_title.trim()).then(|| title.to_owned()),
            body: (body != opened_body).then(|| body.to_owned()),
        };
        if title.is_empty() {
            return Err(pr_title_error());
        }
        Ok(request)
    }

    /// The server receives a trimmed, non-empty title or no title at all.
    pub(crate) fn validated(&self) -> Result<Self, ClientError> {
        let title = self.title.as_deref().map(str::trim);
        if title == Some("") {
            return Err(pr_title_error());
        }
        Ok(Self {
            title: title.map(str::to_owned),
            body: self.body.clone(),
        })
    }
}

fn pr_title_error() -> ClientError {
    ClientError::InvalidInput {
        message: "Enter a PR title".to_owned(),
    }
}

/// A successful empty response is neutral. Unknown, failed or pending evidence needs attention.
#[must_use]
pub fn check_warning(runs: Option<&[CheckRun]>) -> bool {
    runs.is_none_or(|items| !items.is_empty() && check_tone(runs) != CheckClass::Ok)
}

/// Report evidence, never promise branch policy permits a merge.
#[must_use]
pub fn check_note(runs: Option<&[CheckRun]>) -> String {
    let Some(runs) = runs else {
        return "Checks unavailable".to_owned();
    };
    let summary = crate::summarize_checks(runs);
    if runs.is_empty() {
        return "No checks reported".to_owned();
    }
    if summary.ok == summary.total {
        return format!("{} passed", crate::plural(summary.ok, "check"));
    }
    [
        (summary.bad, "failed"),
        (summary.warn, "pending"),
        (summary.other, "unclassified"),
    ]
    .into_iter()
    .filter(|(n, _)| *n > 0)
    .map(|(n, word)| format!("{} {word}", crate::plural(n, "check")))
    .collect::<Vec<_>>()
    .join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn edits_send_only_changed_fields_and_reject_blank_titles() -> Result<(), ClientError> {
        let unchanged = UpdatePrRequest::from_edits("Fix", "body", "  Fix  ", "body")?;
        assert_eq!(unchanged, UpdatePrRequest::default());
        let renamed = UpdatePrRequest::from_edits("Fix", "body", " Fix cache ", "body")?;
        assert_eq!(renamed.title.as_deref(), Some("Fix cache"));
        assert_eq!(renamed.body, None);
        let described = UpdatePrRequest::from_edits("Fix", "body", "Fix", "  new  ")?;
        assert_eq!(
            (described.title, described.body.as_deref()),
            (None, Some("  new  "))
        );
        for blank in ["", "   ", "\n\t"] {
            assert!(UpdatePrRequest::from_edits("Fix", "", blank, "").is_err());
            let direct = UpdatePrRequest {
                title: Some(blank.into()),
                body: None,
            };
            assert!(direct.validated().is_err());
        }
        let padded = UpdatePrRequest {
            title: Some("  Fix  ".into()),
            body: Some(" b ".into()),
        };
        let sent = padded.validated()?;
        assert_eq!(
            (sent.title.as_deref(), sent.body.as_deref()),
            (Some("Fix"), Some(" b "))
        );
        Ok(())
    }

    #[test]
    fn creation_requires_an_explicit_source_and_preserves_links_and_whitespace()
    -> Result<(), ClientError> {
        let fields = |source: &str, issue: &str| {
            CreatePrRequest::from_fields(source, "staging", "  Fix cache  ", "  body  ", issue)
        };
        for bad in ["0", "#", "+1", "-2", "abc", "12x", "18446744073709551616"] {
            assert!(fields("feature", bad).is_err());
        }
        assert!(fields("staging", "4").is_err());
        assert!(fields("", "4").is_err());
        assert!(fields("feature", "")?.issue.is_none());
        assert!(CreatePrRequest::from_fields("f", "s", " ", "", "").is_err());
        let valid = fields("feature", " #4 ")?;
        assert_eq!(valid.issue, Some(4));
        assert_eq!(valid.title, "Fix cache");
        assert_eq!(valid.body, "  body  ");
        Ok(())
    }

    fn fixture() -> Result<Value, serde_json::Error> {
        serde_json::from_str(include_str!("../../../design/forge.json"))
    }
    #[test]
    fn draft_blocks_merge_and_legacy_replies_remain_readable()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut data = fixture()?;
        let prs = data
            .get_mut("prs")
            .and_then(Value::as_array_mut)
            .ok_or("prs")?;
        for (i, expected) in ["open", "open", "draft", "open", "merged", "closed"]
            .iter()
            .enumerate()
        {
            let pr: PullRequest = serde_json::from_value(prs.get(i).ok_or("missing PR")?.clone())?;
            assert_eq!(pr.display_state(), *expected);
            assert_eq!(pr.require_ready_for_merge().is_ok(), *expected == "open");
        }
        let draft = prs.get_mut(2).ok_or("draft")?;
        draft.as_object_mut().ok_or("pull request")?.remove("draft");
        let legacy: PullRequest = serde_json::from_value(draft.clone())?;
        assert!(legacy.can_request_merge());
        assert_eq!(pull_state("closed", true), "closed");
        assert_eq!(pull_state("merged", true), "merged");
        Ok(())
    }

    fn running_check() -> CheckRun {
        CheckRun {
            repo: "atlas".into(),
            name: "build".into(),
            sha: "f1".into(),
            state: "running".into(),
            summary: String::new(),
            updated_at: 100,
        }
    }

    #[test]
    fn failed_requests_and_pending_or_failed_checks_have_distinct_summaries() {
        let run = running_check();
        let mut failed = run.clone();
        failed.state = "failed".into();
        let mut passed = run.clone();
        passed.state = "pass".into();
        assert!(check_warning(None));
        assert!(!check_warning(Some(&[])));
        assert!(check_warning(Some(std::slice::from_ref(&run))));
        assert_eq!(check_tone(None), CheckClass::Other);
        assert_eq!(check_tone(Some(&[])), CheckClass::Other);
        assert_eq!(
            check_tone(Some(std::slice::from_ref(&run))),
            CheckClass::Warn
        );
        assert_eq!(
            check_tone(Some(std::slice::from_ref(&passed))),
            CheckClass::Ok
        );
        assert_eq!(
            check_tone(Some(&[run.clone(), failed.clone()])),
            CheckClass::Bad
        );
        assert_eq!(check_note(None), "Checks unavailable");
        assert_eq!(check_note(Some(&[])), "No checks reported");
        assert_eq!(
            check_note(Some(&[run.clone(), failed])),
            "1 check failed · 1 check pending"
        );
        assert_eq!(
            check_note(Some(&[passed.clone(), passed])),
            "2 checks passed"
        );
    }

    #[test]
    fn active_requires_live_connection_and_current_execution() {
        let mut run = running_check();
        for state in [
            "running",
            "started",
            "in_progress",
            "RUNNING",
            "pending",
            "queued",
            "waiting",
            "cancelled",
            "failure",
            "pass",
            "unknown",
        ] {
            run.state = state.to_owned();
            assert_eq!(
                check_active(&run, true, 145),
                matches!(state, "running" | "started" | "in_progress" | "RUNNING")
            );
            assert!(!check_active(&run, true, 146));
            assert!(!check_active(&run, false, 112));
            assert!(!check_active(&run, true, 99));
        }
    }
}
