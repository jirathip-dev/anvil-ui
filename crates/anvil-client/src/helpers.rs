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

const ALLOWED_GIT_SCHEMES: &[&str] = &["https", "http", "ssh", "git", "git+ssh", "ssh+git", "file"];

const REJECTED_PSEUDO_SCHEMES: &[&str] = &[
    "javascript",
    "data",
    "vbscript",
    "mailto",
    "blob",
    "about",
    "http",
    "https",
    "ftp",
    "ssh",
    "git",
    "file",
];

/// Validates a Git remote URL for mirror pushes, supporting both standard Git URL schemes
/// (`https://`, `http://`, `ssh://`, `git://`, `git+ssh://`, `ssh+git://`, `file://`) and
/// SCP-like SSH remotes (`git@host:owner/repo.git`).
///
/// # Errors
/// Returns a user-facing validation error message if the remote URL is empty, malformed,
/// contains whitespace/control characters, begins with `-`, or uses an unsupported scheme.
pub fn validate_git_remote_url(raw: &str) -> Result<String, &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("remote URL is required");
    }
    if trimmed.starts_with('-') {
        return Err("remote URL must not start with '-'");
    }
    if trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("remote URL must not contain whitespace or control characters");
    }
    if let Some((scheme, rest)) = trimmed.split_once("://") {
        validate_scheme_remote(scheme, rest)?;
        return Ok(trimmed.to_owned());
    }
    if let Some((lhs, path)) = split_scp_remote(trimmed) {
        validate_scp_remote(lhs, path)?;
        return Ok(trimmed.to_owned());
    }
    Err("enter a Git URL (e.g. git@host:owner/repo.git or https://host/owner/repo.git)")
}

fn split_scp_remote(trimmed: &str) -> Option<(&str, &str)> {
    if let Some(open) = trimmed.find('[') {
        let before = trimmed.get(..open)?;
        if !before.is_empty() && !before.ends_with('@') {
            return trimmed.split_once(':');
        }
        let after_open = trimmed.get(open..)?;
        let close_rel = after_open.find("]:")?;
        let colon_pos = open + close_rel + 1;
        return Some((trimmed.get(..colon_pos)?, trimmed.get(colon_pos + 1..)?));
    }
    trimmed.split_once(':')
}

fn validate_scheme_remote(scheme: &str, rest: &str) -> Result<(), &'static str> {
    let lower = scheme.to_ascii_lowercase();
    if !ALLOWED_GIT_SCHEMES.contains(&lower.as_str()) {
        return Err("unsupported Git remote scheme");
    }
    if rest.is_empty() {
        return Err("remote URL is missing host or path");
    }
    if lower == "file" {
        return Ok(());
    }
    let authority = rest.split('/').next().unwrap_or("");
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    let host = if host_port.starts_with('[') {
        host_port
            .split_once(']')
            .map_or("", |(inside, _)| inside.strip_prefix('[').unwrap_or(""))
    } else {
        host_port.split(':').next().unwrap_or("")
    };
    if host.is_empty() || host.starts_with('-') {
        return Err("remote URL is missing a valid host");
    }
    Ok(())
}

fn validate_scp_remote(lhs: &str, path: &str) -> Result<(), &'static str> {
    if lhs.is_empty() || lhs.contains('/') || path.is_empty() || path.starts_with("//") {
        return Err("invalid SSH remote; expected git@host:owner/repo.git");
    }
    let host = if let Some((user, host)) = lhs.split_once('@') {
        if user.is_empty() || user.starts_with('-') {
            return Err("SSH remote user is invalid");
        }
        host
    } else {
        let lower = lhs.to_ascii_lowercase();
        if REJECTED_PSEUDO_SCHEMES.contains(&lower.as_str()) {
            return Err("unsupported or incomplete remote URL scheme");
        }
        lhs
    };
    if !is_valid_ssh_host(host) {
        return Err("SSH remote host is invalid");
    }
    Ok(())
}

fn is_valid_ssh_host(host: &str) -> bool {
    if host.is_empty() || host.starts_with('-') {
        return false;
    }
    if let Some(inner) = host.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        return !inner.is_empty()
            && inner
                .bytes()
                .all(|b| b.is_ascii_hexdigit() || b == b':' || b == b'.');
    }
    host.bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

/// Default comment/merge actor name.
pub const DEFAULT_ACTOR: &str = "ui";
/// Maximum valid actor length in characters.
pub const MAX_ACTOR_LEN: usize = 64;
/// Default debounce delay (in milliseconds) before issuing a code search request.
pub const DEFAULT_SEARCH_DELAY_MS: u64 = 200;
/// Maximum configurable code search debounce delay (in milliseconds).
pub const MAX_SEARCH_DELAY_MS: u64 = 5_000;

/// Clamps search debounce delay to `0..=5000` milliseconds.
#[must_use]
pub fn clamp_search_delay_ms(ms: u64) -> u64 {
    ms.min(MAX_SEARCH_DELAY_MS)
}

/// Validates and trims an actor preference matching the SPA schema `/^[\w.@/ -]{1,64}$/`.
#[must_use]
pub fn validate_actor(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_ACTOR_LEN {
        return None;
    }
    if trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '@' | '/' | ' ' | '-'))
    {
        Some(trimmed.to_owned())
    } else {
        None
    }
}

/// Decodes a string preference persisted either via `JSON.stringify` (legacy SPA format, e.g.
/// `"\"alice\""`) or as a plain unquoted string (e.g. `"alice"`).
///
/// Non-string JSON literals (`null`, booleans, numbers, arrays, objects) return `None` so corrupt
/// storage falls back to defaults.
#[must_use]
pub fn decode_pref_string(raw: &str) -> Option<String> {
    match serde_json::from_str::<serde_json::Value>(raw) {
        Ok(serde_json::Value::String(s)) => Some(s),
        Ok(_) => None,
        Err(_) => Some(raw.to_owned()),
    }
}

/// Encodes a string preference as JSON (`"\"alice\""`), compatible with both legacy SPA and
/// current decoders.
#[must_use]
pub fn encode_pref_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| value.to_owned())
}

/// Decodes an unsigned integer preference persisted either as a JSON number (`400`), a JSON
/// string (`"\"400\""`), or a plain string (`"400"`). Rejects negative or non-integer values.
#[must_use]
pub fn decode_pref_u64(raw: &str) -> Option<u64> {
    match serde_json::from_str::<serde_json::Value>(raw) {
        Ok(serde_json::Value::Number(n)) => n.as_u64(),
        Ok(serde_json::Value::String(s)) => s.trim().parse::<u64>().ok(),
        Ok(_) => None,
        Err(_) => raw.trim().parse::<u64>().ok(),
    }
}

/// Target element focus when stepping through search results with Up/Down arrows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchFocusTarget {
    /// Focus the search query input box.
    Input,
    /// Focus the result hit at zero-based index.
    Hit(usize),
}

/// Computes the next focus target for `ArrowDown` (`down == true`) or `ArrowUp` (`down == false`)
/// inside a search container (`current == None` means the search input currently has focus).
#[must_use]
pub fn step_search_focus(
    current: Option<usize>,
    hit_count: usize,
    down: bool,
) -> Option<SearchFocusTarget> {
    if down {
        if hit_count == 0 {
            return None;
        }
        let next = match current {
            None => 0,
            Some(i) => i.saturating_add(1).min(hit_count - 1),
        };
        Some(SearchFocusTarget::Hit(next))
    } else {
        match current {
            None | Some(0) => Some(SearchFocusTarget::Input),
            Some(i) => Some(SearchFocusTarget::Hit(
                i.saturating_sub(1).min(hit_count.saturating_sub(1)),
            )),
        }
    }
}

/// Action taken when pressing Enter inside a search input box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchEnterAction {
    /// Rendered hits match the live input and at least one hit is available: activate first hit.
    OpenFirstHit,
    /// Open or refresh full search results for the live input query.
    OpenFullSearch,
    /// Empty or whitespace-only query: do nothing.
    None,
}

/// Decides whether pressing Enter in a search input opens the first hit or navigates to full
/// search results (matching the previous SPA's freshness check).
#[must_use]
pub fn resolve_search_enter(
    input_value: &str,
    active_query: &str,
    results_loaded: bool,
    has_first_hit: bool,
) -> SearchEnterAction {
    if input_value.trim().is_empty() {
        return SearchEnterAction::None;
    }
    if results_loaded && input_value == active_query && has_first_hit {
        SearchEnterAction::OpenFirstHit
    } else {
        SearchEnterAction::OpenFullSearch
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_pr(number: u64, state: &str, head: &str, base: &str) -> PullRequest {
        PullRequest {
            draft: false,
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

    #[test]
    fn git_remote_url_accepts_ssh_scp_and_standard_git_schemes() {
        let valid = [
            "git@github.com:owner/repo.git",
            "git@forge-local:anvil-ui.git",
            "host.example.com:owner/repo.git",
            "git@[::1]:owner/repo.git",
            "https://github.com/owner/repo.git",
            "http://localhost:8080/owner/repo.git",
            "ssh://git@github.com:2222/owner/repo.git",
            "git://example.com/owner/repo.git",
            "git+ssh://git@example.com/owner/repo.git",
            "file:///srv/git/repo.git",
            "  git@host:owner/repo.git  ",
        ];
        for raw in valid {
            assert_eq!(
                validate_git_remote_url(raw),
                Ok(raw.trim().to_owned()),
                "expected valid remote URL: {raw}"
            );
        }
    }

    #[test]
    fn git_remote_url_rejects_malformed_and_unsafe_inputs() {
        let invalid = [
            "",
            "   ",
            "--upload-pack=evil",
            "javascript:alert(1)",
            "data:text/plain;base64,QQ==",
            "ftp://example.com/repo.git",
            "https://",
            "http:example.com/repo.git",
            "git@:owner/repo.git",
            "git@host:",
            "@host:owner/repo.git",
            "git@-host:owner/repo.git",
            "git@host:owner/repo.git extra",
            "not-a-remote",
        ];
        for raw in invalid {
            assert!(
                validate_git_remote_url(raw).is_err(),
                "expected invalid remote URL: {raw}"
            );
        }
    }

    #[test]
    fn pref_decoders_support_json_and_raw_storage_formats_and_actor_validation() {
        // Legacy SPA JSON-stringified values decode without quotation marks.
        assert_eq!(decode_pref_string("\"alice\""), Some("alice".into()));
        assert_eq!(
            decode_pref_string("\"github-dark\""),
            Some("github-dark".into())
        );
        assert_eq!(decode_pref_string("\"split\""), Some("split".into()));

        // Plain unquoted strings also decode cleanly.
        assert_eq!(decode_pref_string("alice"), Some("alice".into()));
        assert_eq!(
            decode_pref_string("github-dark"),
            Some("github-dark".into())
        );
        assert_eq!(decode_pref_string("split"), Some("split".into()));

        // Non-string JSON literals are rejected.
        for bad in ["null", "true", "false", "123", "{}", "[]"] {
            assert_eq!(decode_pref_string(bad), None, "expected None for {bad}");
        }

        // Numeric preferences decode both JSON numbers and strings, rejecting negatives/floats.
        assert_eq!(decode_pref_u64("400"), Some(400));
        assert_eq!(decode_pref_u64("\"400\""), Some(400));
        assert_eq!(decode_pref_u64("0"), Some(0));
        assert_eq!(decode_pref_u64("-5"), None);
        assert_eq!(decode_pref_u64("1.5"), None);
        assert_eq!(decode_pref_u64("null"), None);

        // Actor validation matches /^[\w.@/ -]{1,64}$/ on trimmed text.
        assert_eq!(
            validate_actor("  alice.dev@team/1 - ok  "),
            Some("alice.dev@team/1 - ok".into())
        );
        assert_eq!(validate_actor(""), None);
        assert_eq!(validate_actor("   "), None);
        assert_eq!(validate_actor("\"alice\""), None);
        assert_eq!(validate_actor("alice<script>"), None);
        assert_eq!(validate_actor(&"a".repeat(65)), None);
        assert_eq!(validate_actor(&"a".repeat(64)), Some("a".repeat(64)));
    }

    #[test]
    fn search_focus_stepping_and_enter_action_match_spa_semantics() {
        // Empty hits: ArrowDown does nothing, ArrowUp stays on input.
        assert_eq!(step_search_focus(None, 0, true), None);
        assert_eq!(
            step_search_focus(None, 0, false),
            Some(SearchFocusTarget::Input)
        );

        // Down from input -> hit 0 -> hit 1 -> hit 2 (clamped at end).
        assert_eq!(
            step_search_focus(None, 3, true),
            Some(SearchFocusTarget::Hit(0))
        );
        assert_eq!(
            step_search_focus(Some(0), 3, true),
            Some(SearchFocusTarget::Hit(1))
        );
        assert_eq!(
            step_search_focus(Some(1), 3, true),
            Some(SearchFocusTarget::Hit(2))
        );
        assert_eq!(
            step_search_focus(Some(2), 3, true),
            Some(SearchFocusTarget::Hit(2))
        );

        // Up from hit 2 -> hit 1 -> hit 0 -> input.
        assert_eq!(
            step_search_focus(Some(2), 3, false),
            Some(SearchFocusTarget::Hit(1))
        );
        assert_eq!(
            step_search_focus(Some(1), 3, false),
            Some(SearchFocusTarget::Hit(0))
        );
        assert_eq!(
            step_search_focus(Some(0), 3, false),
            Some(SearchFocusTarget::Input)
        );

        // Enter opens first hit only when results are loaded, fresh, and non-empty.
        assert_eq!(
            resolve_search_enter("   ", "", false, false),
            SearchEnterAction::None
        );
        assert_eq!(
            resolve_search_enter("foo", "foo", true, true),
            SearchEnterAction::OpenFirstHit
        );
        // Stale results while debounce is pending open full search instead of wrong hit.
        assert_eq!(
            resolve_search_enter("foobar", "foo", true, true),
            SearchEnterAction::OpenFullSearch
        );
        // Still loading or zero hits -> open full search.
        assert_eq!(
            resolve_search_enter("foo", "foo", false, true),
            SearchEnterAction::OpenFullSearch
        );
        assert_eq!(
            resolve_search_enter("foo", "foo", true, false),
            SearchEnterAction::OpenFullSearch
        );
    }
}
