//! Formatting helpers matching `dist/@/lib/fmt.js`, `events.js`, and `parts.js`.

use std::collections::{BTreeMap, HashSet};

use anvil_client::{CheckClass, ForgeEvent, classify_check_state};

use super::route::{PrTab, Route};

/// Formats a Unix timestamp (seconds) relative to `now_secs`.
#[must_use]
pub(crate) fn ago(ts: i64, now_secs: i64) -> String {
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
pub(crate) fn day(ts: i64) -> String {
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
pub(crate) fn short_sha(sha: &str) -> String {
    sha.chars().take(7).collect()
}

/// Formats a byte count cleanly (`42 B`, `1.4 KB`, `2.1 MB`).
#[must_use]
pub(crate) fn format_size(bytes: u64) -> String {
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
pub(crate) fn format_count(n: u64) -> String {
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
pub(crate) fn plural(n: u64, singular: &str) -> String {
    if n == 1 {
        format!("1 {singular}")
    } else {
        format!("{} {singular}s", format_count(n))
    }
}

/// Formats a percentage with one decimal when < 10%, else integer (matches `dist/@/lib/stats.js`).
#[must_use]
pub(crate) fn format_pct(value: f64) -> String {
    if !value.is_finite() || value <= 0.0 {
        "0%".to_owned()
    } else if value < 10.0 {
        format!("{value:.1}%")
    } else {
        format!("{value:.0}%")
    }
}

/// Case-insensitive multi-token substring match matching `dist/@/views/parts.js` `matches`.
#[must_use]
pub(crate) fn filter_matches(haystack: &str, query: &str) -> bool {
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
pub(crate) fn parse_labels(raw: &str) -> Vec<String> {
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
pub(crate) fn last_activity(events: &[ForgeEvent]) -> BTreeMap<String, i64> {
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
    pub detail: String,
    pub target: Option<Route>,
    pub check_class: Option<CheckClass>,
}

/// Describes a [`ForgeEvent`] and derives its click target, matching `dist/@/views/events.js`.
#[must_use]
pub(crate) fn describe_event(ev: &ForgeEvent) -> EventDescription {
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
        "pr.synchronize" => {
            let sha = field("sha");
            let sha = if sha.is_empty() {
                field("head_sha")
            } else {
                sha
            };
            event_desc(
                format_num_tail(num, &short_sha(sha)),
                pr_route(&ev.repo, num),
            )
        }
        "pr.merged" => event_desc(
            format_num_tail(num, &format!("into {}", field("base"))),
            pr_route(&ev.repo, num),
        ),
        "check.updated" => {
            let state = field("state");
            EventDescription {
                detail: format!("{} {state} {}", field("name"), short_sha(field("sha")))
                    .trim()
                    .to_owned(),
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
        target,
        check_class: None,
    }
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
pub(crate) fn match_segments(text: &str, needle: &str) -> Vec<(String, bool)> {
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
