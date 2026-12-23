use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Base features supported by every Anvil server without probing.
pub const BASE_CAPABILITIES: [&str; 6] = ["repos", "issues", "prs", "checks", "events", "stream"];

const PROBED_CAPABILITIES: [&str; 3] = ["browse", "protection", "stats"];

/// Response from `GET /api/v1/health`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Health {
    pub ok: bool,
    #[serde(default)]
    pub service: String,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub features: Option<Vec<String>>,
}

/// Capabilities supported by the connected Anvil server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Capabilities {
    features: BTreeSet<String>,
    listed: bool,
    undecided: BTreeSet<&'static str>,
}

impl Default for Capabilities {
    fn default() -> Self {
        Self::new(BASE_CAPABILITIES.iter().copied(), false)
    }
}

impl Capabilities {
    /// Builds a capability set from the given feature names.
    #[must_use]
    pub fn new<I, S>(features: I, listed: bool) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self {
            features: features.into_iter().map(Into::into).collect(),
            listed,
            undecided: BTreeSet::new(),
        }
    }

    #[must_use]
    pub(crate) fn undecided() -> Self {
        Self {
            undecided: PROBED_CAPABILITIES.into(),
            ..Self::default()
        }
    }

    /// False if the last check left a feature unknown, so it should run again.
    #[must_use]
    pub fn is_settled(&self) -> bool {
        self.undecided.is_empty()
    }

    #[must_use]
    pub(crate) fn answer(&self, feature: &str) -> Option<bool> {
        (!self.undecided.contains(feature)).then(|| self.has(feature))
    }

    /// Records a probe answer for `feature`; `None` leaves it unknown.
    pub fn settle(&mut self, feature: &'static str, answer: Option<bool>) {
        match answer {
            Some(supported) => {
                self.undecided.remove(feature);
                if supported {
                    self.features.insert(feature.to_owned());
                } else {
                    self.features.remove(feature);
                }
            }
            None => {
                self.undecided.insert(feature);
            }
        }
    }

    /// Keeps the support recorded in `known` for every feature this check left unknown.
    #[must_use]
    pub fn or_known(mut self, known: &Self) -> Self {
        for feature in &self.undecided {
            if known.has(feature) {
                self.features.insert((*feature).to_owned());
            }
        }
        self
    }

    /// True if the server declared its capabilities directly in `/api/v1/health`.
    #[must_use]
    pub const fn is_listed(&self) -> bool {
        self.listed
    }

    /// True if `feature` is supported.
    #[must_use]
    pub fn has(&self, feature: &str) -> bool {
        self.features.contains(feature)
    }

    /// True if git browsing (`branches`, `tree`, `blob`, `commits`, `commit`, `compare`, `search`) is available.
    #[must_use]
    pub fn supports_browse(&self) -> bool {
        self.has("browse")
    }

    /// True if branch protection endpoints (`GET`/`PATCH /protection`) are available.
    #[must_use]
    pub fn supports_protection(&self) -> bool {
        self.has("protection")
    }

    /// True if code stats (`/stats`) are available.
    #[must_use]
    pub fn supports_stats(&self) -> bool {
        self.has("stats")
    }

    /// Sorted list of all supported feature names.
    #[must_use]
    pub fn list(&self) -> Vec<String> {
        self.features.iter().cloned().collect()
    }
}

/// Summary of a hosted bare repository (`GET /api/v1/repos`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoInfo {
    pub name: String,
    pub path: String,
    pub default_branch: String,
    #[serde(default)]
    pub branches: Vec<String>,
    #[serde(default)]
    pub open_issues: u64,
    #[serde(default)]
    pub open_prs: u64,
}

/// A forge issue.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Issue {
    pub repo: String,
    pub number: u64,
    pub title: String,
    #[serde(default)]
    pub body: String,
    pub state: String,
    #[serde(default)]
    pub labels: Vec<String>,
    pub created_at: i64,
    pub updated_at: i64,
    #[serde(default)]
    pub closed_at: Option<i64>,
}

/// Payload for creating an issue (`POST /api/v1/repos/{repo}/issues`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateIssueRequest {
    pub title: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub labels: Vec<String>,
}

/// Partial update for an existing issue (`PATCH /api/v1/repos/{repo}/issues/{number}`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateIssueRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub labels: Option<Vec<String>>,
}

/// Side of a unified diff an inline PR comment is anchored to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DiffSide {
    Old,
    New,
}

impl DiffSide {
    /// Wire representation (`"old"` or `"new"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Old => "old",
            Self::New => "new",
        }
    }

    /// Parses `"old"` or `"new"`.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "old" => Some(Self::Old),
            "new" => Some(Self::New),
            _ => None,
        }
    }
}

/// Anchor for an inline PR diff comment.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct LineAnchor {
    pub file_path: String,
    pub line: u64,
    pub side: DiffSide,
}

impl LineAnchor {
    /// Stable grouping key (`"{side}:{line}:{file_path}"`), matching `dist/@/lib/comments.js`.
    #[must_use]
    pub fn line_key(&self) -> String {
        format!("{}:{}:{}", self.side.as_str(), self.line, self.file_path)
    }
}

/// A comment on an issue or pull request (general or inline diff-anchored).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueComment {
    pub id: i64,
    pub repo: String,
    pub number: u64,
    pub author: String,
    pub body: String,
    pub created_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side: Option<String>,
}

impl IssueComment {
    /// Returns the parsed [`LineAnchor`] if this is a valid inline PR diff comment.
    #[must_use]
    pub fn anchor(&self) -> Option<LineAnchor> {
        let file_path = self.file_path.as_deref().filter(|s| !s.is_empty())?;
        let line = self.line.filter(|&n| n > 0)?;
        let side = DiffSide::parse(self.side.as_deref()?)?;
        Some(LineAnchor {
            file_path: file_path.to_owned(),
            line,
            side,
        })
    }
}

/// A pull request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequest {
    /// Older Anvil hosts omit this flag.
    #[serde(default)]
    pub draft: bool,
    pub repo: String,
    pub number: u64,
    #[serde(default)]
    pub issue: Option<u64>,
    pub head_branch: String,
    pub base_branch: String,
    pub title: String,
    #[serde(default)]
    pub body: String,
    pub head_sha: String,
    pub state: String,
    #[serde(default)]
    pub labels: Vec<String>,
    #[serde(default)]
    pub merge_sha: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    #[serde(default)]
    pub merged_at: Option<i64>,
}

/// Payload for creating a pull request (`POST /api/v1/repos/{repo}/prs`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreatePrRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issue: Option<u64>,
    pub head_branch: String,
    pub base_branch: String,
    pub title: String,
    #[serde(default)]
    pub body: String,
}

/// Partial update for an existing pull request (`PATCH /api/v1/repos/{repo}/prs/{number}`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdatePrRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
}

/// Raw unified diff response (`GET /api/v1/repos/{repo}/prs/{number}/diff`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrDiffResponse {
    pub diff: String,
}

/// Commit check run (`GET /api/v1/repos/{repo}/checks/{sha}`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckRun {
    pub repo: String,
    pub sha: String,
    pub name: String,
    pub state: String,
    #[serde(default)]
    pub summary: String,
    pub updated_at: i64,
}

/// Display classification of a free-text check state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CheckClass {
    Bad,
    Warn,
    Other,
    Ok,
}

/// Aggregated counts across a slice of check runs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CheckSummary {
    pub ok: u64,
    pub warn: u64,
    pub bad: u64,
    pub other: u64,
    pub total: u64,
}

/// Activity feed event (`GET /api/v1/events`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ForgeEvent {
    pub seq: i64,
    pub ts: i64,
    pub repo: String,
    pub kind: String,
    pub actor: String,
    #[serde(default)]
    pub data: Value,
}

/// Per-repo branch protection configuration (`GET`/`PATCH /api/v1/repos/{repo}/protection`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BranchProtection {
    pub repo: String,
    #[serde(default)]
    pub protected_branches: Vec<String>,
    #[serde(default)]
    pub require_checks: Vec<String>,
    #[serde(default)]
    pub owner_token_set: bool,
    #[serde(default)]
    pub reject_co_authored_by: bool,
    #[serde(default)]
    pub updated_at: Option<i64>,
}

/// Partial update to branch protection (`PATCH /api/v1/repos/{repo}/protection`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateProtectionRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub protected_branches: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub require_checks: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reject_co_authored_by: Option<bool>,
}

/// Request to mirror-push a single branch (`POST /api/v1/repos/{repo}/mirror`).  The client always enforces `leak_check: true` on the wire.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MirrorPushRequest {
    pub remote_url: String,
    pub branch: String,
}

/// Response from `POST /api/v1/repos/{repo}/mirror`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MirrorPushResult {
    pub sha: String,
}

/// Branch metadata (`GET /api/v1/repos/{repo}/branches`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Branch {
    pub name: String,
    pub sha: String,
    pub default: bool,
    pub ahead: u64,
    pub behind: u64,
    pub summary: String,
    pub author: String,
    pub timestamp: i64,
}

/// Single entry inside a git tree (`GET /api/v1/repos/{repo}/tree/{ref}/{path}`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TreeEntry {
    pub name: String,
    pub path: String,
    /// `"tree"`, `"blob"`, or `"commit"` (submodule).
    pub kind: String,
    pub mode: String,
    #[serde(default)]
    pub size: Option<u64>,
    pub sha: String,
}

/// README discovered in a tree directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Readme {
    pub name: String,
    pub path: String,
    pub content: String,
}

/// Directory listing at a git ref (`GET /api/v1/repos/{repo}/tree/{*rest}`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tree {
    #[serde(rename = "ref")]
    pub git_ref: String,
    pub commit: String,
    pub path: String,
    pub sha: String,
    #[serde(default)]
    pub entries: Vec<TreeEntry>,
    #[serde(default)]
    pub readme: Option<Readme>,
}

/// File contents at a git ref (`GET /api/v1/repos/{repo}/blob/{*rest}`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Blob {
    #[serde(rename = "ref")]
    pub git_ref: String,
    pub commit: String,
    pub path: String,
    pub name: String,
    pub sha: String,
    pub size: u64,
    pub binary: bool,
    pub too_large: bool,
    #[serde(default)]
    pub lines: Option<u64>,
    #[serde(default)]
    pub content: Option<String>,
}

/// Commit metadata in logs, details, and compares.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitSummary {
    pub sha: String,
    pub short_sha: String,
    #[serde(default)]
    pub parents: Vec<String>,
    pub author_name: String,
    pub author_email: String,
    pub author_time: i64,
    pub committer_name: String,
    pub committer_email: String,
    pub committer_time: i64,
    pub summary: String,
    #[serde(default)]
    pub body: String,
}

/// Per-file numstat entry in a commit or compare.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileStat {
    pub path: String,
    #[serde(default)]
    pub old_path: Option<String>,
    pub status: String,
    #[serde(default)]
    pub additions: Option<u64>,
    #[serde(default)]
    pub deletions: Option<u64>,
    pub binary: bool,
}

/// Aggregate file/line counts in a commit or compare.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffStats {
    pub files_changed: u64,
    pub additions: u64,
    pub deletions: u64,
}

/// Paginated commit log (`GET /api/v1/repos/{repo}/commits/{*ref}`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitLog {
    #[serde(rename = "ref")]
    pub git_ref: String,
    pub commit: String,
    #[serde(default)]
    pub commits: Vec<CommitSummary>,
    pub has_more: bool,
}

/// Full commit details (`GET /api/v1/repos/{repo}/commit/{sha}`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitDetail {
    #[serde(flatten)]
    pub commit: CommitSummary,
    #[serde(default)]
    pub files: Vec<FileStat>,
    pub stats: DiffStats,
    #[serde(default)]
    pub diff: String,
    #[serde(default)]
    pub diff_truncated: bool,
}

/// Branch comparison (`GET /api/v1/repos/{repo}/compare/{base}...{head}`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Compare {
    pub base: String,
    pub head: String,
    pub base_sha: String,
    pub head_sha: String,
    #[serde(default)]
    pub merge_base: Option<String>,
    pub three_dot: bool,
    pub ahead_by: u64,
    pub behind_by: u64,
    #[serde(default)]
    pub commits: Vec<CommitSummary>,
    #[serde(default)]
    pub files: Vec<FileStat>,
    pub stats: DiffStats,
    #[serde(default)]
    pub diff: String,
    #[serde(default)]
    pub diff_truncated: bool,
}

/// Matched filename in code search.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileHit {
    pub repo: String,
    pub path: String,
}

/// Matched content line in code search.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineMatch {
    pub repo: String,
    pub path: String,
    pub line: u64,
    pub text: String,
}

/// Single-repo search response (`GET /api/v1/repos/{repo}/search`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoSearch {
    pub repo: String,
    #[serde(rename = "ref")]
    pub git_ref: String,
    pub commit: String,
    pub query: String,
    #[serde(default)]
    pub files: Vec<FileHit>,
    #[serde(default)]
    pub matches: Vec<LineMatch>,
    pub truncated: bool,
}

/// Repo skipped during cross-repo search.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoFailure {
    pub repo: String,
    pub error: String,
}

/// Cross-repo search response (`GET /api/v1/search`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GlobalSearch {
    pub query: String,
    #[serde(default)]
    pub files: Vec<FileHit>,
    #[serde(default)]
    pub matches: Vec<LineMatch>,
    pub truncated: bool,
    pub repos_searched: u64,
    #[serde(default)]
    pub repos_failed: Vec<RepoFailure>,
}

/// LOC breakdown by category.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LocSummary {
    pub prod_loc: u64,
    pub test_loc: u64,
    pub docs_loc: u64,
    pub config_loc: u64,
    pub total_loc: u64,
    pub test_pct: f64,
}

/// Per-language LOC and byte totals.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LanguageStat {
    pub language: String,
    pub files: u64,
    pub loc: u64,
    pub bytes: u64,
    pub loc_pct: f64,
    pub bytes_pct: f64,
}

/// Largest file LOC entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileLoc {
    pub path: String,
    pub language: String,
    pub loc: u64,
    pub prod_loc: u64,
    pub test_loc: u64,
}

/// 14-day churn hotspot entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hotspot {
    pub path: String,
    pub commits: u64,
    pub last_commit_time: i64,
}

/// Committed CI ratchet file summary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ratchet {
    pub name: String,
    pub path: String,
    #[serde(default)]
    pub ceiling: Option<f64>,
    #[serde(default)]
    pub values: BTreeMap<String, Value>,
}

/// Committed Gatekeeper allow-list baseline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Baseline {
    pub name: String,
    pub path: String,
    pub count: u64,
    #[serde(default)]
    pub entries: Vec<String>,
}

/// All committed Gatekeeper ratchets and baselines in a repo.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GatekeeperBaselines {
    #[serde(default)]
    pub ratchets: Vec<Ratchet>,
    #[serde(default)]
    pub baselines: Vec<Baseline>,
}

/// Per-commit cached code statistics.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RepoStats {
    pub version: u32,
    pub commit: String,
    pub commit_time: i64,
    pub files: u64,
    pub skipped_files: u64,
    pub loc: LocSummary,
    #[serde(default)]
    pub languages: Vec<LanguageStat>,
    #[serde(default)]
    pub largest_files: Vec<FileLoc>,
    #[serde(default)]
    pub hotspots_14d: Vec<Hotspot>,
    #[serde(default)]
    pub gatekeeper: GatekeeperBaselines,
}

/// Overall check-run summary attached to a stats report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChecksSummary {
    pub state: String,
    pub total: u64,
    pub passed: u64,
    pub failed: u64,
    pub skipped: u64,
    pub pending: u64,
    #[serde(default)]
    pub runs: Vec<CheckRun>,
}

/// Response from `GET /api/v1/repos/{repo}/stats` or `/stats/{*ref}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StatsReport {
    #[serde(rename = "ref")]
    pub git_ref: String,
    pub cached: bool,
    pub computed_at: i64,
    #[serde(flatten)]
    pub stats: RepoStats,
    pub checks: ChecksSummary,
}
