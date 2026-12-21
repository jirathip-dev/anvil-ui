//! Pure domain helpers exported via `UniFFI` so thin `SwiftUI` views never duplicate diff parsing,
//! check-state classification, merge protection rules, or settings parsing.

use anvil_client::{
    CheckRun, DiffHunk, DiffLine, IssueComment, SchemeChoice, anchor_of, classify_check_state,
    group_inline_comments, is_protected_base, parse_diff, parse_leak_hits, parse_settings_list,
    promotion_pair, sort_checks, split_rows, summarize_checks,
};

use crate::models::{
    FfiCheckClass, FfiCheckRun, FfiCheckSummary, FfiDiffFile, FfiDiffHunk, FfiDiffLine,
    FfiInlineCommentGroup, FfiIssueComment, FfiLineAnchor, FfiPromotionPair, FfiSplitRow,
};

/// Parses a raw unified diff string into structured files, hunks, numbered lines, and emphasis spans.
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI hands exported functions owned values"
)]
#[uniffi::export]
#[must_use]
pub fn parse_unified_diff(raw_diff: String) -> Vec<FfiDiffFile> {
    parse_diff(&raw_diff).into_iter().map(Into::into).collect()
}

/// Builds side-by-side split-view rows for one parsed diff hunk.
#[uniffi::export]
#[must_use]
pub fn build_split_rows(hunk: FfiDiffHunk) -> Vec<FfiSplitRow> {
    let core_hunk: DiffHunk = hunk.into();
    split_rows(&core_hunk).into_iter().map(Into::into).collect()
}

/// Computes the inline PR comment anchor for a parsed diff line (`None` for `\ No newline` markers).
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI hands exported functions owned values"
)]
#[uniffi::export]
#[must_use]
pub fn anchor_of_diff_line(path: String, line: FfiDiffLine) -> Option<FfiLineAnchor> {
    let core_line: DiffLine = line.into();
    anchor_of(&path, &core_line).map(Into::into)
}

/// Groups inline PR comments by `"{side}:{line}:{file_path}"`, sorted oldest first within each bucket.
#[uniffi::export]
#[must_use]
pub fn group_pr_inline_comments(comments: Vec<FfiIssueComment>) -> Vec<FfiInlineCommentGroup> {
    let core: Vec<IssueComment> = comments.into_iter().map(Into::into).collect();
    group_inline_comments(&core)
        .into_iter()
        .map(|(line_key, items)| FfiInlineCommentGroup {
            line_key,
            comments: items.into_iter().map(Into::into).collect(),
        })
        .collect()
}

/// Returns `true` for protected merge bases (`main` or `master`) that require typed confirmation.
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI hands exported functions owned values"
)]
#[uniffi::export]
#[must_use]
pub fn is_protected_merge_base(branch: String) -> bool {
    is_protected_base(&branch)
}

/// Returns a promotion pair (`staging` -> `base`) if `base...head` is eligible for one-click promotion.
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI hands exported functions owned values"
)]
#[uniffi::export]
#[must_use]
pub fn promotion_pair_for_compare(base: String, head: String) -> Option<FfiPromotionPair> {
    promotion_pair(&base, &head).map(Into::into)
}

/// Classifies a free-text Anvil check state into a display bucket.
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI hands exported functions owned values"
)]
#[uniffi::export]
#[must_use]
pub fn classify_check(state: String) -> FfiCheckClass {
    classify_check_state(&state).into()
}

/// Aggregates check run counts by classification.
#[uniffi::export]
#[must_use]
pub fn summarize_check_runs(runs: Vec<FfiCheckRun>) -> FfiCheckSummary {
    let core: Vec<CheckRun> = runs.into_iter().map(Into::into).collect();
    summarize_checks(&core).into()
}

/// Sorts check runs: failing, pending, other, passing, then alphabetically by name.
#[uniffi::export]
#[must_use]
pub fn sort_check_runs(runs: Vec<FfiCheckRun>) -> Vec<FfiCheckRun> {
    let core: Vec<CheckRun> = runs.into_iter().map(Into::into).collect();
    sort_checks(&core).into_iter().map(Into::into).collect()
}

/// Splits comma- or whitespace-separated settings entries, deduplicating while preserving order.
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI hands exported functions owned values"
)]
#[uniffi::export]
#[must_use]
pub fn parse_protection_list(text: String) -> Vec<String> {
    parse_settings_list(&text)
}

/// Extracts secret-leak hits from a mirror push refusal message, if present.
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI hands exported functions owned values"
)]
#[uniffi::export]
#[must_use]
pub fn parse_mirror_leak_hits(message: String) -> Option<Vec<String>> {
    parse_leak_hits(&message)
}

/// Migrates retired scheme keys (`github-dark` -> `clean-dark`, `paper` -> `clean-light`)
/// using [`SchemeChoice::appearance`] in `anvil-client`.
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI hands exported functions owned values"
)]
#[uniffi::export]
#[must_use]
pub fn normalize_scheme_choice(raw: String) -> String {
    SchemeChoice::parse(&raw).appearance().label().to_owned()
}

/// Advances a scheme key to the next choice in cycle order using [`SchemeChoice::next`].
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI hands exported functions owned values"
)]
#[uniffi::export]
#[must_use]
pub fn next_scheme_choice(raw: String) -> String {
    SchemeChoice::parse(&raw).next().label().to_owned()
}

/// Returns the human-readable appearance label for a scheme key using [`SchemeChoice::display_name`].
#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI hands exported functions owned values"
)]
#[uniffi::export]
#[must_use]
pub fn scheme_display_name(raw: String) -> String {
    SchemeChoice::parse(&raw).display_name().to_owned()
}
