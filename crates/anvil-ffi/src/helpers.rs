use anvil_client::{
    CheckRun, DiffHunk, DiffLine, IssueComment, SchemeChoice, anchor_of, classify_check_state,
    group_inline_comments, is_protected_base, parse_diff, parse_leak_hits, parse_settings_list,
    promotion_pair, sort_checks, split_rows, summarize_checks,
};

use crate::models::{
    FfiCheckClass, FfiCheckRun, FfiCheckSummary, FfiDiffFile, FfiDiffHunk, FfiDiffLine,
    FfiInlineCommentGroup, FfiIssueComment, FfiLineAnchor, FfiPromotionPair, FfiSplitRow,
};

#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI hands exported functions owned values"
)]
#[uniffi::export]
#[must_use]
/// Parses a raw unified diff string into structured files, hunks, numbered lines, and emphasis spans.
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

#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI hands exported functions owned values"
)]
#[uniffi::export]
#[must_use]
/// Computes the inline PR comment anchor for a parsed diff line (`None` for `\ No newline` markers).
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

#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI hands exported functions owned values"
)]
#[uniffi::export]
#[must_use]
/// Returns `true` for protected merge bases (`main` or `master`) that require typed confirmation.
pub fn is_protected_merge_base(branch: String) -> bool {
    is_protected_base(&branch)
}

#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI hands exported functions owned values"
)]
#[uniffi::export]
#[must_use]
/// Returns a promotion pair (`staging` -> `base`) if `base...head` is eligible for one-click promotion.
pub fn promotion_pair_for_compare(base: String, head: String) -> Option<FfiPromotionPair> {
    promotion_pair(&base, &head).map(Into::into)
}

#[derive(Debug, uniffi::Enum)]
pub enum FfiSyntaxRole {
    Plain,
    Keyword,
    TypeName,
    Literal,
    Comment,
    Number,
    Macro,
}

#[derive(Debug, uniffi::Record)]
pub struct FfiCodeRun {
    pub text: String,
    pub role: FfiSyntaxRole,
    pub emphasized: bool,
}

/// Render the shared tokenizer's output as plain text runs, never injected markup.
#[uniffi::export]
#[must_use]
#[allow(clippy::needless_pass_by_value, reason = "UniFFI receives owned text")]
pub fn syntax_runs(
    path: String,
    text: String,
    emphasis: Option<crate::models::FfiEmphasisSpan>,
) -> Vec<FfiCodeRun> {
    use anvil_client::{SyntaxLang, TokenKind, highlight::code_runs};
    code_runs(
        SyntaxLang::from_path_or_tag(&path),
        &text,
        emphasis.map(Into::into),
    )
    .into_iter()
    .map(|run| FfiCodeRun {
        text: run.text.to_owned(),
        emphasized: run.emphasized,
        role: match run.kind {
            TokenKind::Plain => FfiSyntaxRole::Plain,
            TokenKind::Keyword => FfiSyntaxRole::Keyword,
            TokenKind::Type => FfiSyntaxRole::TypeName,
            TokenKind::String => FfiSyntaxRole::Literal,
            TokenKind::Comment => FfiSyntaxRole::Comment,
            TokenKind::Number => FfiSyntaxRole::Number,
            TokenKind::Macro => FfiSyntaxRole::Macro,
        },
    })
    .collect()
}

/// Rendering and navigation both come from the same event description as web and GPUI.
#[derive(Debug, uniffi::Record)]
pub struct FfiActivityRow {
    pub detail: String,
    pub sha: Option<String>,
    pub issue: Option<u64>,
    pub pull: Option<u64>,
    pub check_class: Option<FfiCheckClass>,
}

#[uniffi::export]
#[must_use]
pub fn activity_row(event: crate::models::FfiForgeEvent) -> FfiActivityRow {
    use anvil_client::Route;
    let row = anvil_client::describe_event(&core_event(event));
    let (issue, pull) = match row.target {
        Some(Route::IssueDetail { number, .. }) => (Some(number), None),
        Some(Route::PrDetail { number, .. }) => (None, Some(number)),
        _ => (None, None),
    };
    FfiActivityRow {
        detail: row.detail,
        sha: row.sha,
        issue,
        pull,
        check_class: row.check_class.map(Into::into),
    }
}

fn core_event(event: crate::models::FfiForgeEvent) -> anvil_client::ForgeEvent {
    anvil_client::ForgeEvent {
        seq: event.seq,
        ts: event.ts,
        repo: event.repo,
        kind: event.kind,
        actor: event.actor,
        data: serde_json::from_str(&event.data_json).unwrap_or_default(),
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiTimelineEntry {
    pub seq: i64,
    pub ts: i64,
    pub actor: String,
    pub detail: String,
    pub sha: Option<String>,
    pub check_class: Option<FfiCheckClass>,
}

/// Use the same PR number, SHA and chronology filters as web and GPUI.
#[allow(clippy::needless_pass_by_value, reason = "UniFFI arguments are owned")]
#[uniffi::export]
#[must_use]
pub fn pull_timeline(
    events: Vec<crate::models::FfiForgeEvent>,
    number: u64,
    head: String,
) -> Vec<FfiTimelineEntry> {
    use anvil_client::{PrTimelineKind, short_sha};
    let events: Vec<_> = events.into_iter().map(core_event).collect();
    let short = |value: &str| (!value.is_empty()).then(|| short_sha(value));
    anvil_client::fmt::pr_timeline_for_head(&events, number, &head)
        .into_iter()
        .map(|row| {
            let (detail, sha, check_class) = match row.kind {
                PrTimelineKind::Opened => ("Opened".to_owned(), None, None),
                PrTimelineKind::Synchronize { sha } => ("Updated".to_owned(), short(&sha), None),
                PrTimelineKind::Merged { merge_sha } => {
                    ("Merged".to_owned(), short(&merge_sha), None)
                }
                PrTimelineKind::CheckUpdated { name, state, class } => {
                    (format!("{name} {state}"), None, Some(class.into()))
                }
            };
            FfiTimelineEntry {
                seq: row.seq,
                ts: row.ts,
                actor: row.actor,
                detail,
                sha,
                check_class,
            }
        })
        .collect()
}

/// Keep the stored forge state separate from the label presented in an open PR row.
#[uniffi::export]
#[must_use]
pub fn pull_display_state(state: String, draft: bool) -> String {
    if draft {
        anvil_client::presentation::pull_state(&state, true).to_owned()
    } else {
        state
    }
}

/// A check may animate only when its source is live, current and running.
#[uniffi::export]
#[must_use]
pub fn check_is_active(run: FfiCheckRun, live: bool, now: i64) -> bool {
    anvil_client::presentation::check_active(&run.into(), live, now)
}

#[uniffi::export]
#[must_use]
pub fn check_caption(runs: Vec<FfiCheckRun>) -> String {
    let checks: Vec<CheckRun> = runs.into_iter().map(Into::into).collect();
    anvil_client::presentation::check_caption(&checks)
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiLabelCaption {
    pub names: String,
    pub more: Option<String>,
}

#[allow(clippy::needless_pass_by_value, reason = "UniFFI arguments are owned")]
#[uniffi::export]
#[must_use]
pub fn label_caption(labels: Vec<String>) -> FfiLabelCaption {
    let caption = anvil_client::presentation::label_caption(&labels);
    FfiLabelCaption {
        names: caption.names,
        more: caption.more,
    }
}

#[uniffi::export]
#[must_use]
pub fn check_status_note(runs: Option<Vec<FfiCheckRun>>) -> String {
    let checks = runs.map(|items| items.into_iter().map(CheckRun::from).collect::<Vec<_>>());
    anvil_client::presentation::check_note(checks.as_deref())
}

/// Distinguish a passing result, an active wait, failure and missing evidence.
#[uniffi::export]
#[must_use]
pub fn check_status_tone(runs: Option<Vec<FfiCheckRun>>) -> FfiCheckClass {
    let checks = runs.map(|items| items.into_iter().map(CheckRun::from).collect::<Vec<_>>());
    anvil_client::presentation::check_tone(checks.as_deref()).into()
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiPrForm {
    pub issue: Option<u64>,
    pub error: Option<String>,
}

/// Validate unsubmitted form input before the native shell enables Create.
#[allow(clippy::needless_pass_by_value, reason = "UniFFI arguments are owned")]
#[uniffi::export]
#[must_use]
pub fn validate_pr_form(head: String, base: String, title: String, issue: String) -> FfiPrForm {
    match anvil_client::CreatePrRequest::from_fields(&head, &base, &title, "", &issue) {
        Ok(req) => FfiPrForm {
            issue: req.issue,
            error: None,
        },
        Err(anvil_client::ClientError::InvalidInput { message }) => FfiPrForm {
            issue: None,
            error: Some(message),
        },
        Err(error) => FfiPrForm {
            issue: None,
            error: Some(error.to_string()),
        },
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct FfiPrEdit {
    pub title: Option<String>,
    pub body: Option<String>,
    pub error: Option<String>,
}

/// Validate a PR edit against the values the sheet opened with; only changed fields are kept.
#[allow(clippy::needless_pass_by_value, reason = "UniFFI arguments are owned")]
#[uniffi::export]
#[must_use]
pub fn validate_pr_edit(
    opened_title: String,
    opened_body: String,
    title: String,
    body: String,
) -> FfiPrEdit {
    match anvil_client::UpdatePrRequest::from_edits(&opened_title, &opened_body, &title, &body) {
        Ok(req) => FfiPrEdit {
            title: req.title,
            body: req.body,
            error: None,
        },
        Err(error) => FfiPrEdit {
            title: None,
            body: None,
            error: Some(match error {
                anvil_client::ClientError::InvalidInput { message } => message,
                other => other.to_string(),
            }),
        },
    }
}

#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI hands exported functions owned values"
)]
#[uniffi::export]
#[must_use]
/// Classifies a free-text Anvil check state into a display bucket.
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

#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI hands exported functions owned values"
)]
#[uniffi::export]
#[must_use]
/// Splits comma- or whitespace-separated settings entries, deduplicating while preserving order.
pub fn parse_protection_list(text: String) -> Vec<String> {
    parse_settings_list(&text)
}

#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI hands exported functions owned values"
)]
#[uniffi::export]
#[must_use]
/// Extracts secret-leak hits from a mirror push refusal message, if present.
pub fn parse_mirror_leak_hits(message: String) -> Option<Vec<String>> {
    parse_leak_hits(&message)
}

#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI hands exported functions owned values"
)]
#[uniffi::export]
#[must_use]
/// Migrates retired scheme keys (`github-dark` -> `clean-dark`, `paper` -> `clean-light`) using [`SchemeChoice::appearance`] in `anvil-client`.
pub fn normalize_scheme_choice(raw: String) -> String {
    SchemeChoice::parse(&raw).appearance().label().to_owned()
}

#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI hands exported functions owned values"
)]
#[uniffi::export]
#[must_use]
/// Advances a scheme key to the next choice in cycle order using [`SchemeChoice::next`].
pub fn next_scheme_choice(raw: String) -> String {
    SchemeChoice::parse(&raw).next().label().to_owned()
}

#[allow(
    clippy::needless_pass_by_value,
    reason = "UniFFI hands exported functions owned values"
)]
#[uniffi::export]
#[must_use]
/// Returns the human-readable appearance label for a scheme key using [`SchemeChoice::display_name`].
pub fn scheme_display_name(raw: String) -> String {
    SchemeChoice::parse(&raw).display_name().to_owned()
}
