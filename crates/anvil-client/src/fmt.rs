//! Shared formatting and event description helpers across Web, Desktop, and iOS.

use std::collections::{BTreeMap, HashSet};

use crate::helpers::classify_check_state;
use crate::models::{CheckClass, ForgeEvent, PullRequest};
use crate::route::{PrTab, Route};

/// Formats a Unix timestamp (seconds) relative to `now_secs`.
#[must_use]
pub fn ago(ts: i64, now_secs: i64) -> String {
    let diff = now_secs.saturating_sub(ts);
    if diff < 5 {
        return "now".to_owned();
    }
    if diff < 60 {
        return format!("{diff}s");
    }
    if diff < 3_600 {
        return format!("{}m", diff / 60);
    }
    if diff < 86_400 {
        return format!("{}h", diff / 3_600);
    }
    if diff < 86_400 * 14 {
        return format!("{}d", diff / 86_400);
    }
    if diff < 86_400 * 60 {
        return format!("{}w", diff / (86_400 * 7));
    }
    if diff < 86_400 * 365 {
        return format!("{}mo", diff / (86_400 * 30));
    }
    format!("{}y", diff / (86_400 * 365))
}

/// Formats a Unix timestamp (seconds) as UTC `YYYY-MM-DD` for commit day grouping.
#[must_use]
pub fn day(ts: i64) -> String {
    // Howard Hinnant's civil-from-days algorithm (pure integer, no chrono dependency).
    let z = ts.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}-{m:02}-{d:02}")
}

/// Returns the first 7 characters of a git SHA.
#[must_use]
pub fn short_sha(sha: &str) -> String {
    sha.chars().take(7).collect()
}

/// Formats a byte count cleanly (`42 B`, `1.4 KB`, `2.1 MB`).
#[must_use]
pub fn format_size(bytes: u64) -> String {
    const KB: u64 = 1_024;
    const MB: u64 = 1_024 * KB;
    const GB: u64 = 1_024 * MB;
    if bytes < KB {
        format!("{bytes} B")
    } else if bytes < MB {
        format_tenths(bytes, KB, "KB")
    } else if bytes < GB {
        format_tenths(bytes, MB, "MB")
    } else {
        format_tenths(bytes, GB, "GB")
    }
}

fn format_tenths(value: u64, unit: u64, suffix: &str) -> String {
    let whole = value / unit;
    let tenths = ((value % unit).saturating_mul(10)) / unit;
    if tenths == 0 {
        format!("{whole} {suffix}")
    } else {
        format!("{whole}.{tenths} {suffix}")
    }
}

/// Formats an integer with ASCII comma thousands separators (`1,240`).
#[must_use]
pub fn format_count(n: u64) -> String {
    let raw = n.to_string();
    let len = raw.len();
    let mut out = String::with_capacity(len + len / 3);
    for (i, ch) in raw.chars().enumerate() {
        if i > 0 && (len - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// Formats `n` with singular or regular `+s` plural noun.
#[must_use]
pub fn plural(n: u64, singular: &str) -> String {
    if n == 1 {
        format!("1 {singular}")
    } else {
        format!("{} {singular}s", format_count(n))
    }
}

/// Formats a percentage with one decimal when < 10%, else integer.
#[must_use]
pub fn format_pct(value: f64) -> String {
    if !value.is_finite() || value <= 0.0 {
        "0%".to_owned()
    } else if value < 10.0 {
        format!("{value:.1}%")
    } else {
        format!("{value:.0}%")
    }
}

/// Formats a fractional percentage cleanly (`<0.1%` for tiny non-zero values, 1 decimal < 10%).
#[must_use]
pub fn format_stats_pct(value: f64) -> String {
    if !value.is_finite() || value <= 0.0 {
        "0%".to_owned()
    } else if value < 0.1 {
        "<0.1%".to_owned()
    } else if value < 10.0 {
        format!("{value:.1}%")
    } else {
        format!("{value:.0}%")
    }
}

/// Case-insensitive multi-token substring match.
#[must_use]
pub fn filter_matches(haystack: &str, query: &str) -> bool {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return true;
    }
    let lower = haystack.to_lowercase();
    trimmed
        .split_whitespace()
        .all(|term| lower.contains(&term.to_lowercase()))
}

/// Parses comma-separated issue labels, trimming and deduplicating while preserving order.
#[must_use]
pub fn parse_labels(raw: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for part in raw.split(',') {
        let label = part.trim();
        if !label.is_empty() && seen.insert(label.to_owned()) {
            out.push(label.to_owned());
        }
    }
    out
}

/// Maps each repository name to its newest event timestamp.
#[must_use]
pub fn last_activity(events: &[ForgeEvent]) -> BTreeMap<String, i64> {
    let mut last: BTreeMap<String, i64> = BTreeMap::new();
    for ev in events {
        last.entry(ev.repo.clone())
            .and_modify(|ts| {
                if ev.ts > *ts {
                    *ts = ev.ts;
                }
            })
            .or_insert(ev.ts);
    }
    last
}

/// Rendered description of one forge event row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventDescription {
    /// Human-readable detail text. Never contains a commit SHA; see [`Self::sha`].
    pub detail: String,
    /// Shortened commit SHA shown after `detail`, kept separate so every surface can render it
    /// in a monospace `.sha` style instead of flattening it into body-font text.
    pub sha: Option<String>,
    pub target: Option<Route>,
    pub check_class: Option<CheckClass>,
}

/// Describes a [`ForgeEvent`] and derives its click target.
#[must_use]
pub fn describe_event(ev: &ForgeEvent) -> EventDescription {
    let num = ev.data.get("number").and_then(serde_json::Value::as_u64);
    let field = |k: &str| {
        ev.data
            .get(k)
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
    };
    match ev.kind.as_str() {
        "issue.opened" => event_desc(
            format_num_tail(num, field("title")),
            issue_route(&ev.repo, num),
        ),
        "issue.updated" => event_desc(
            format_num_tail(num, field("state")),
            issue_route(&ev.repo, num),
        ),
        "issue.commented" => event_desc(
            num.map_or_else(String::new, |n| format!("#{n}")),
            issue_route(&ev.repo, num),
        ),
        "pr.opened" => event_desc(
            format_num_tail(num, &format!("{} → {}", field("head"), field("base"))),
            pr_route(&ev.repo, num),
        ),
        "pr.edited" => event_desc(
            format_num_tail(num, field("title")),
            pr_route(&ev.repo, num),
        ),
        "pr.commented" => event_desc(
            format_num_tail(num, field("file_path")),
            pr_route(&ev.repo, num),
        ),
        "pr.synchronize" => {
            let sha = field("sha");
            let sha = if sha.is_empty() {
                field("head_sha")
            } else {
                sha
            };
            EventDescription {
                sha: event_sha(sha),
                ..event_desc(format_num_tail(num, ""), pr_route(&ev.repo, num))
            }
        }
        "pr.merged" => event_desc(
            format_num_tail(num, &format!("into {}", field("base"))),
            pr_route(&ev.repo, num),
        ),
        "check.updated" => {
            let state = field("state");
            EventDescription {
                detail: format!("{} {state}", field("name")).trim().to_owned(),
                sha: event_sha(field("sha")),
                target: None,
                check_class: Some(classify_check_state(state)),
            }
        }
        "repo.mirrored" => event_desc(format!("{} → {}", field("branch"), field("remote")), None),
        _ => event_desc(String::new(), None),
    }
}

fn event_desc(detail: String, target: Option<Route>) -> EventDescription {
    EventDescription {
        detail,
        sha: None,
        target,
        check_class: None,
    }
}

fn event_sha(sha: &str) -> Option<String> {
    let sha = sha.trim();
    (!sha.is_empty()).then(|| short_sha(sha))
}

fn issue_route(repo: &str, num: Option<u64>) -> Option<Route> {
    num.map(|number| Route::IssueDetail {
        repo: repo.to_owned(),
        number,
    })
}

fn pr_route(repo: &str, num: Option<u64>) -> Option<Route> {
    num.map(|number| Route::PrDetail {
        repo: repo.to_owned(),
        number,
        tab: PrTab::Conversation,
        target_comment: None,
    })
}

fn format_num_tail(num: Option<u64>, tail: &str) -> String {
    match (num, tail.trim()) {
        (Some(n), "") => format!("#{n}"),
        (Some(n), t) => format!("#{n} {t}"),
        (None, t) => t.to_owned(),
    }
}

/// Splits `text` into matched / unmatched segments for case-insensitive search highlighting.
#[must_use]
pub fn match_segments(text: &str, needle: &str) -> Vec<(String, bool)> {
    let q = needle.trim();
    if q.is_empty() || text.is_empty() {
        return vec![(text.to_owned(), false)];
    }
    let lower_text = text.to_lowercase();
    let lower_q = q.to_lowercase();
    if lower_text.len() != text.len() {
        return vec![(text.to_owned(), lower_text.contains(&lower_q))];
    }
    let mut out = Vec::new();
    let mut cursor = 0;
    while let Some(rel) = lower_text.get(cursor..).and_then(|s| s.find(&lower_q)) {
        let start = cursor + rel;
        let end = start + lower_q.len();
        if start > cursor
            && let Some(seg) = text.get(cursor..start)
        {
            out.push((seg.to_owned(), false));
        }
        if let Some(hit) = text.get(start..end) {
            out.push((hit.to_owned(), true));
        }
        cursor = end;
    }
    if cursor < text.len()
        && let Some(tail) = text.get(cursor..)
    {
        out.push((tail.to_owned(), false));
    }
    if out.is_empty() {
        out.push((text.to_owned(), false));
    }
    out
}

/// Kind-specific payload of a PR conversation timeline event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrTimelineKind {
    Opened,
    Synchronize {
        sha: String,
    },
    Merged {
        merge_sha: String,
    },
    CheckUpdated {
        name: String,
        state: String,
        class: CheckClass,
    },
}

/// One chronological entry on a PR conversation timeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrTimelineEntry {
    pub seq: i64,
    pub ts: i64,
    pub actor: String,
    pub kind: PrTimelineKind,
}

/// Repository events fetched for a PR conversation timeline. Part of the events cache key,
/// so every surface must fetch and read with this same value.
pub const PR_TIMELINE_EVENT_LIMIT: usize = 200;

/// Filters and chronologically sorts repository events relevant to `pr`'s conversation timeline.
///
/// Includes `pr.opened`, `pr.synchronize`, and `pr.merged` matching `pr.number`, plus
/// `check.updated` matching `pr.head_sha` (when non-empty), ordered by `(ts, seq)`.
#[must_use]
pub fn pr_timeline(events: &[ForgeEvent], pr: &PullRequest) -> Vec<PrTimelineEntry> {
    pr_timeline_for_head(events, pr.number, &pr.head_sha)
}

/// Identical selection for FFI callers with a scoped event list and a PR identity.
#[must_use]
pub fn pr_timeline_for_head(
    events: &[ForgeEvent],
    number: u64,
    head: &str,
) -> Vec<PrTimelineEntry> {
    let mut out: Vec<PrTimelineEntry> = events
        .iter()
        .filter_map(|ev| build_pr_timeline_entry(ev, number, head))
        .collect();
    out.sort_by_key(|e| (e.ts, e.seq));
    out
}

fn build_pr_timeline_entry(ev: &ForgeEvent, number: u64, head: &str) -> Option<PrTimelineEntry> {
    let field = |k: &str| {
        ev.data
            .get(k)
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
    };
    let kind = match ev.kind.as_str() {
        "pr.opened" => {
            if ev.data.get("number").and_then(serde_json::Value::as_u64) != Some(number) {
                return None;
            }
            PrTimelineKind::Opened
        }
        "pr.synchronize" => {
            if ev.data.get("number").and_then(serde_json::Value::as_u64) != Some(number) {
                return None;
            }
            let sha = field("sha");
            let sha = if sha.is_empty() {
                field("head_sha")
            } else {
                sha
            };
            PrTimelineKind::Synchronize {
                sha: sha.to_owned(),
            }
        }
        "pr.merged" => {
            if ev.data.get("number").and_then(serde_json::Value::as_u64) != Some(number) {
                return None;
            }
            PrTimelineKind::Merged {
                merge_sha: field("merge_sha").to_owned(),
            }
        }
        "check.updated" => {
            if head.is_empty() || field("sha") != head {
                return None;
            }
            let state = field("state");
            PrTimelineKind::CheckUpdated {
                name: field("name").to_owned(),
                state: state.to_owned(),
                class: classify_check_state(state),
            }
        }
        _ => return None,
    };
    Some(PrTimelineEntry {
        seq: ev.seq,
        ts: ev.ts,
        actor: ev.actor.clone(),
        kind,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn describe_event_exposes_commit_sha_separately_from_detail() {
        let sync = sample_event(
            1,
            10,
            "pr.synchronize",
            "bot",
            json!({"number": 7, "sha": "abcdef0123456789"}),
        );
        let desc = describe_event(&sync);
        assert_eq!(desc.detail, "#7");
        assert_eq!(desc.sha.as_deref(), Some("abcdef0"));

        let head_only = sample_event(
            2,
            11,
            "pr.synchronize",
            "bot",
            json!({"number": 8, "head_sha": "1234567890"}),
        );
        assert_eq!(describe_event(&head_only).sha.as_deref(), Some("1234567"));

        let check = sample_event(
            3,
            12,
            "check.updated",
            "ci",
            json!({"name": "build", "state": "success", "sha": "fedcba9876"}),
        );
        let desc = describe_event(&check);
        assert_eq!(desc.detail, "build success");
        assert_eq!(desc.sha.as_deref(), Some("fedcba9"));
        assert_eq!(desc.check_class, Some(CheckClass::Ok));

        let no_sha = sample_event(4, 13, "check.updated", "ci", json!({"name": "lint"}));
        assert_eq!(describe_event(&no_sha).sha, None);
        let opened = sample_event(5, 14, "pr.opened", "bot", json!({"number": 9}));
        assert_eq!(describe_event(&opened).sha, None);
    }

    fn sample_pr(number: u64, head_sha: &str) -> PullRequest {
        PullRequest {
            draft: false,
            repo: "anvil-ui".into(),
            number,
            issue: None,
            head_branch: "feat".into(),
            base_branch: "staging".into(),
            title: "test".into(),
            body: String::new(),
            head_sha: head_sha.into(),
            state: "open".into(),
            labels: Vec::new(),
            merge_sha: None,
            created_at: 100,
            updated_at: 200,
            merged_at: None,
        }
    }

    fn sample_event(
        seq: i64,
        ts: i64,
        kind: &str,
        actor: &str,
        data: serde_json::Value,
    ) -> ForgeEvent {
        ForgeEvent {
            seq,
            ts,
            repo: "anvil-ui".into(),
            kind: kind.into(),
            actor: actor.into(),
            data,
        }
    }

    fn sample_pr_timeline_events() -> Vec<ForgeEvent> {
        vec![
            sample_event(
                4,
                300,
                "pr.merged",
                "jk",
                json!({"number": 62, "merge_sha": "cafe9999"}),
            ),
            sample_event(
                2,
                200,
                "pr.synchronize",
                "bot",
                json!({"number": 62, "head_sha": "deadbeef123456"}),
            ),
            sample_event(
                1,
                100,
                "pr.opened",
                "alice",
                json!({"number": 62, "head": "feat", "base": "staging"}),
            ),
            sample_event(
                3,
                200,
                "check.updated",
                "ci",
                json!({"sha": "deadbeef123456", "name": "gatekeeper", "state": "success"}),
            ),
            sample_event(5, 150, "pr.opened", "other", json!({"number": 99})),
            sample_event(
                6,
                210,
                "check.updated",
                "ci",
                json!({"sha": "oldsha0000", "name": "gatekeeper", "state": "failure"}),
            ),
            sample_event(
                7,
                220,
                "issue.opened",
                "alice",
                json!({"number": 62, "title": "unrelated issue"}),
            ),
        ]
    }

    #[test]
    fn pr_timeline_filters_to_pr_and_head_checks_in_chronological_order() {
        let pr = sample_pr(62, "deadbeef123456");
        let events = sample_pr_timeline_events();

        let timeline = pr_timeline(&events, &pr);
        let summary: Vec<(&str, &PrTimelineKind)> = timeline
            .iter()
            .map(|e| (e.actor.as_str(), &e.kind))
            .collect();
        assert_eq!(
            summary,
            vec![
                ("alice", &PrTimelineKind::Opened),
                (
                    "bot",
                    &PrTimelineKind::Synchronize {
                        sha: "deadbeef123456".into(),
                    }
                ),
                (
                    "ci",
                    &PrTimelineKind::CheckUpdated {
                        name: "gatekeeper".into(),
                        state: "success".into(),
                        class: CheckClass::Ok,
                    }
                ),
                (
                    "jk",
                    &PrTimelineKind::Merged {
                        merge_sha: "cafe9999".into(),
                    }
                ),
            ]
        );

        // Empty head_sha must never match check.updated events with missing/empty sha.
        let empty_head = sample_pr(62, "");
        let only_check = vec![sample_event(
            8,
            250,
            "check.updated",
            "ci",
            json!({"sha": "", "name": "lint", "state": "pending"}),
        )];
        assert_eq!(pr_timeline(&only_check, &empty_head), Vec::new());
    }
}
