//! UniFFI-exported git browse, search, code stats, and unified diff models.

use anvil_client::{
    Baseline, Blob, Branch, ChecksSummary, CommitDetail, CommitLog, CommitSummary, Compare,
    DiffFile, DiffFileStatus, DiffHunk, DiffLine, DiffLineKind, DiffStats, EmphasisSpan, FileHit,
    FileLoc, FileStat, GatekeeperBaselines, GlobalSearch, Hotspot, LanguageStat, LineMatch,
    LocSummary, Ratchet, Readme, RepoFailure, RepoSearch, RepoStats, SplitRow, StatsReport, Tree,
    TreeEntry,
};

use super::{FfiCheckRun, FfiIssueComment};

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiBranch {
    pub name: String,
    pub sha: String,
    pub default: bool,
    pub ahead: u64,
    pub behind: u64,
    pub summary: String,
    pub author: String,
    pub timestamp: i64,
}

impl From<Branch> for FfiBranch {
    fn from(v: Branch) -> Self {
        Self {
            name: v.name,
            sha: v.sha,
            default: v.default,
            ahead: v.ahead,
            behind: v.behind,
            summary: v.summary,
            author: v.author,
            timestamp: v.timestamp,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiTreeEntry {
    pub name: String,
    pub path: String,
    pub kind: String,
    pub mode: String,
    pub size: Option<u64>,
    pub sha: String,
}

impl From<TreeEntry> for FfiTreeEntry {
    fn from(v: TreeEntry) -> Self {
        Self {
            name: v.name,
            path: v.path,
            kind: v.kind,
            mode: v.mode,
            size: v.size,
            sha: v.sha,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiReadme {
    pub name: String,
    pub path: String,
    pub content: String,
}

impl From<Readme> for FfiReadme {
    fn from(v: Readme) -> Self {
        Self {
            name: v.name,
            path: v.path,
            content: v.content,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiTree {
    pub git_ref: String,
    pub commit: String,
    pub path: String,
    pub sha: String,
    pub entries: Vec<FfiTreeEntry>,
    pub readme: Option<FfiReadme>,
}

impl From<Tree> for FfiTree {
    fn from(v: Tree) -> Self {
        Self {
            git_ref: v.git_ref,
            commit: v.commit,
            path: v.path,
            sha: v.sha,
            entries: v.entries.into_iter().map(Into::into).collect(),
            readme: v.readme.map(Into::into),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiBlob {
    pub git_ref: String,
    pub commit: String,
    pub path: String,
    pub name: String,
    pub sha: String,
    pub size: u64,
    pub binary: bool,
    pub too_large: bool,
    pub lines: Option<u64>,
    pub content: Option<String>,
}

impl From<Blob> for FfiBlob {
    fn from(v: Blob) -> Self {
        Self {
            git_ref: v.git_ref,
            commit: v.commit,
            path: v.path,
            name: v.name,
            sha: v.sha,
            size: v.size,
            binary: v.binary,
            too_large: v.too_large,
            lines: v.lines,
            content: v.content,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiCommitSummary {
    pub sha: String,
    pub short_sha: String,
    pub parents: Vec<String>,
    pub author_name: String,
    pub author_email: String,
    pub author_time: i64,
    pub committer_name: String,
    pub committer_email: String,
    pub committer_time: i64,
    pub summary: String,
    pub body: String,
}

impl From<CommitSummary> for FfiCommitSummary {
    fn from(v: CommitSummary) -> Self {
        Self {
            sha: v.sha,
            short_sha: v.short_sha,
            parents: v.parents,
            author_name: v.author_name,
            author_email: v.author_email,
            author_time: v.author_time,
            committer_name: v.committer_name,
            committer_email: v.committer_email,
            committer_time: v.committer_time,
            summary: v.summary,
            body: v.body,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiFileStat {
    pub path: String,
    pub old_path: Option<String>,
    pub status: String,
    pub additions: Option<u64>,
    pub deletions: Option<u64>,
    pub binary: bool,
}

impl From<FileStat> for FfiFileStat {
    fn from(v: FileStat) -> Self {
        Self {
            path: v.path,
            old_path: v.old_path,
            status: v.status,
            additions: v.additions,
            deletions: v.deletions,
            binary: v.binary,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiDiffStats {
    pub files_changed: u64,
    pub additions: u64,
    pub deletions: u64,
}

impl From<DiffStats> for FfiDiffStats {
    fn from(v: DiffStats) -> Self {
        Self {
            files_changed: v.files_changed,
            additions: v.additions,
            deletions: v.deletions,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiCommitLog {
    pub git_ref: String,
    pub commit: String,
    pub commits: Vec<FfiCommitSummary>,
    pub has_more: bool,
}

impl From<CommitLog> for FfiCommitLog {
    fn from(v: CommitLog) -> Self {
        Self {
            git_ref: v.git_ref,
            commit: v.commit,
            commits: v.commits.into_iter().map(Into::into).collect(),
            has_more: v.has_more,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiCommitDetail {
    pub commit: FfiCommitSummary,
    pub files: Vec<FfiFileStat>,
    pub stats: FfiDiffStats,
    pub diff: String,
    pub diff_truncated: bool,
}

impl From<CommitDetail> for FfiCommitDetail {
    fn from(v: CommitDetail) -> Self {
        Self {
            commit: v.commit.into(),
            files: v.files.into_iter().map(Into::into).collect(),
            stats: v.stats.into(),
            diff: v.diff,
            diff_truncated: v.diff_truncated,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiCompare {
    pub base: String,
    pub head: String,
    pub base_sha: String,
    pub head_sha: String,
    pub merge_base: Option<String>,
    pub three_dot: bool,
    pub ahead_by: u64,
    pub behind_by: u64,
    pub commits: Vec<FfiCommitSummary>,
    pub files: Vec<FfiFileStat>,
    pub stats: FfiDiffStats,
    pub diff: String,
    pub diff_truncated: bool,
}

impl From<Compare> for FfiCompare {
    fn from(v: Compare) -> Self {
        Self {
            base: v.base,
            head: v.head,
            base_sha: v.base_sha,
            head_sha: v.head_sha,
            merge_base: v.merge_base,
            three_dot: v.three_dot,
            ahead_by: v.ahead_by,
            behind_by: v.behind_by,
            commits: v.commits.into_iter().map(Into::into).collect(),
            files: v.files.into_iter().map(Into::into).collect(),
            stats: v.stats.into(),
            diff: v.diff,
            diff_truncated: v.diff_truncated,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiFileHit {
    pub repo: String,
    pub path: String,
}

impl From<FileHit> for FfiFileHit {
    fn from(v: FileHit) -> Self {
        Self {
            repo: v.repo,
            path: v.path,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiLineMatch {
    pub repo: String,
    pub path: String,
    pub line: u64,
    pub text: String,
}

impl From<LineMatch> for FfiLineMatch {
    fn from(v: LineMatch) -> Self {
        Self {
            repo: v.repo,
            path: v.path,
            line: v.line,
            text: v.text,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiRepoSearch {
    pub repo: String,
    pub git_ref: String,
    pub commit: String,
    pub query: String,
    pub files: Vec<FfiFileHit>,
    pub matches: Vec<FfiLineMatch>,
    pub truncated: bool,
}

impl From<RepoSearch> for FfiRepoSearch {
    fn from(v: RepoSearch) -> Self {
        Self {
            repo: v.repo,
            git_ref: v.git_ref,
            commit: v.commit,
            query: v.query,
            files: v.files.into_iter().map(Into::into).collect(),
            matches: v.matches.into_iter().map(Into::into).collect(),
            truncated: v.truncated,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiRepoFailure {
    pub repo: String,
    pub error: String,
}

impl From<RepoFailure> for FfiRepoFailure {
    fn from(v: RepoFailure) -> Self {
        Self {
            repo: v.repo,
            error: v.error,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiGlobalSearch {
    pub query: String,
    pub files: Vec<FfiFileHit>,
    pub matches: Vec<FfiLineMatch>,
    pub truncated: bool,
    pub repos_searched: u64,
    pub repos_failed: Vec<FfiRepoFailure>,
}

impl From<GlobalSearch> for FfiGlobalSearch {
    fn from(v: GlobalSearch) -> Self {
        Self {
            query: v.query,
            files: v.files.into_iter().map(Into::into).collect(),
            matches: v.matches.into_iter().map(Into::into).collect(),
            truncated: v.truncated,
            repos_searched: v.repos_searched,
            repos_failed: v.repos_failed.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiLocSummary {
    pub prod_loc: u64,
    pub test_loc: u64,
    pub docs_loc: u64,
    pub config_loc: u64,
    pub total_loc: u64,
    pub test_pct: f64,
}

impl From<LocSummary> for FfiLocSummary {
    fn from(v: LocSummary) -> Self {
        Self {
            prod_loc: v.prod_loc,
            test_loc: v.test_loc,
            docs_loc: v.docs_loc,
            config_loc: v.config_loc,
            total_loc: v.total_loc,
            test_pct: v.test_pct,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiLanguageStat {
    pub language: String,
    pub files: u64,
    pub loc: u64,
    pub bytes: u64,
    pub loc_pct: f64,
    pub bytes_pct: f64,
}

impl From<LanguageStat> for FfiLanguageStat {
    fn from(v: LanguageStat) -> Self {
        Self {
            language: v.language,
            files: v.files,
            loc: v.loc,
            bytes: v.bytes,
            loc_pct: v.loc_pct,
            bytes_pct: v.bytes_pct,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiFileLoc {
    pub path: String,
    pub language: String,
    pub loc: u64,
    pub prod_loc: u64,
    pub test_loc: u64,
}

impl From<FileLoc> for FfiFileLoc {
    fn from(v: FileLoc) -> Self {
        Self {
            path: v.path,
            language: v.language,
            loc: v.loc,
            prod_loc: v.prod_loc,
            test_loc: v.test_loc,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiHotspot {
    pub path: String,
    pub commits: u64,
    pub last_commit_time: i64,
}

impl From<Hotspot> for FfiHotspot {
    fn from(v: Hotspot) -> Self {
        Self {
            path: v.path,
            commits: v.commits,
            last_commit_time: v.last_commit_time,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiRatchet {
    pub name: String,
    pub path: String,
    pub ceiling: Option<f64>,
    pub values_json: String,
}

impl From<Ratchet> for FfiRatchet {
    fn from(v: Ratchet) -> Self {
        Self {
            name: v.name,
            path: v.path,
            ceiling: v.ceiling,
            values_json: serde_json::to_string(&v.values).unwrap_or_else(|_| "{}".to_owned()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiBaseline {
    pub name: String,
    pub path: String,
    pub count: u64,
    pub entries: Vec<String>,
}

impl From<Baseline> for FfiBaseline {
    fn from(v: Baseline) -> Self {
        Self {
            name: v.name,
            path: v.path,
            count: v.count,
            entries: v.entries,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiGatekeeperBaselines {
    pub ratchets: Vec<FfiRatchet>,
    pub baselines: Vec<FfiBaseline>,
}

impl From<GatekeeperBaselines> for FfiGatekeeperBaselines {
    fn from(v: GatekeeperBaselines) -> Self {
        Self {
            ratchets: v.ratchets.into_iter().map(Into::into).collect(),
            baselines: v.baselines.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiRepoStats {
    pub version: u32,
    pub commit: String,
    pub commit_time: i64,
    pub files: u64,
    pub skipped_files: u64,
    pub loc: FfiLocSummary,
    pub languages: Vec<FfiLanguageStat>,
    pub largest_files: Vec<FfiFileLoc>,
    pub hotspots_14d: Vec<FfiHotspot>,
    pub gatekeeper: FfiGatekeeperBaselines,
}

impl From<RepoStats> for FfiRepoStats {
    fn from(v: RepoStats) -> Self {
        Self {
            version: v.version,
            commit: v.commit,
            commit_time: v.commit_time,
            files: v.files,
            skipped_files: v.skipped_files,
            loc: v.loc.into(),
            languages: v.languages.into_iter().map(Into::into).collect(),
            largest_files: v.largest_files.into_iter().map(Into::into).collect(),
            hotspots_14d: v.hotspots_14d.into_iter().map(Into::into).collect(),
            gatekeeper: v.gatekeeper.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiChecksSummary {
    pub state: String,
    pub total: u64,
    pub passed: u64,
    pub failed: u64,
    pub skipped: u64,
    pub pending: u64,
    pub runs: Vec<FfiCheckRun>,
}

impl From<ChecksSummary> for FfiChecksSummary {
    fn from(v: ChecksSummary) -> Self {
        Self {
            state: v.state,
            total: v.total,
            passed: v.passed,
            failed: v.failed,
            skipped: v.skipped,
            pending: v.pending,
            runs: v.runs.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiStatsReport {
    pub git_ref: String,
    pub cached: bool,
    pub computed_at: i64,
    pub stats: FfiRepoStats,
    pub checks: FfiChecksSummary,
}

impl From<StatsReport> for FfiStatsReport {
    fn from(v: StatsReport) -> Self {
        Self {
            git_ref: v.git_ref,
            cached: v.cached,
            computed_at: v.computed_at,
            stats: v.stats.into(),
            checks: v.checks.into(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiDiffFileStatus {
    Added,
    Modified,
    Deleted,
    Renamed,
    Copied,
    Mode,
}

impl From<DiffFileStatus> for FfiDiffFileStatus {
    fn from(v: DiffFileStatus) -> Self {
        match v {
            DiffFileStatus::Added => Self::Added,
            DiffFileStatus::Modified => Self::Modified,
            DiffFileStatus::Deleted => Self::Deleted,
            DiffFileStatus::Renamed => Self::Renamed,
            DiffFileStatus::Copied => Self::Copied,
            DiffFileStatus::Mode => Self::Mode,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiDiffLineKind {
    Context,
    Add,
    Del,
    NoNewline,
}

impl From<DiffLineKind> for FfiDiffLineKind {
    fn from(v: DiffLineKind) -> Self {
        match v {
            DiffLineKind::Context => Self::Context,
            DiffLineKind::Add => Self::Add,
            DiffLineKind::Del => Self::Del,
            DiffLineKind::NoNewline => Self::NoNewline,
        }
    }
}

impl From<FfiDiffLineKind> for DiffLineKind {
    fn from(v: FfiDiffLineKind) -> Self {
        match v {
            FfiDiffLineKind::Context => Self::Context,
            FfiDiffLineKind::Add => Self::Add,
            FfiDiffLineKind::Del => Self::Del,
            FfiDiffLineKind::NoNewline => Self::NoNewline,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct FfiEmphasisSpan {
    pub start: u64,
    pub end: u64,
}

impl From<EmphasisSpan> for FfiEmphasisSpan {
    fn from(v: EmphasisSpan) -> Self {
        Self {
            start: v.start,
            end: v.end,
        }
    }
}

impl From<FfiEmphasisSpan> for EmphasisSpan {
    fn from(v: FfiEmphasisSpan) -> Self {
        Self {
            start: v.start,
            end: v.end,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiDiffLine {
    pub kind: FfiDiffLineKind,
    pub text: String,
    pub old_line: Option<u64>,
    pub new_line: Option<u64>,
    pub emphasis: Option<FfiEmphasisSpan>,
}

impl From<DiffLine> for FfiDiffLine {
    fn from(v: DiffLine) -> Self {
        Self {
            kind: v.kind.into(),
            text: v.text,
            old_line: v.old_line,
            new_line: v.new_line,
            emphasis: v.emphasis.map(Into::into),
        }
    }
}

impl From<FfiDiffLine> for DiffLine {
    fn from(v: FfiDiffLine) -> Self {
        Self {
            kind: v.kind.into(),
            text: v.text,
            old_line: v.old_line,
            new_line: v.new_line,
            emphasis: v.emphasis.map(Into::into),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiDiffHunk {
    pub header: String,
    pub old_start: u64,
    pub new_start: u64,
    pub section: String,
    pub lines: Vec<FfiDiffLine>,
}

impl From<DiffHunk> for FfiDiffHunk {
    fn from(v: DiffHunk) -> Self {
        Self {
            header: v.header,
            old_start: v.old_start,
            new_start: v.new_start,
            section: v.section,
            lines: v.lines.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<FfiDiffHunk> for DiffHunk {
    fn from(v: FfiDiffHunk) -> Self {
        Self {
            header: v.header,
            old_start: v.old_start,
            new_start: v.new_start,
            section: v.section,
            lines: v.lines.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiDiffFile {
    pub old_path: Option<String>,
    pub new_path: Option<String>,
    pub path: String,
    pub status: FfiDiffFileStatus,
    pub binary: bool,
    pub old_mode: Option<String>,
    pub new_mode: Option<String>,
    pub hunks: Vec<FfiDiffHunk>,
    pub additions: u64,
    pub deletions: u64,
}

impl From<DiffFile> for FfiDiffFile {
    fn from(v: DiffFile) -> Self {
        Self {
            old_path: v.old_path,
            new_path: v.new_path,
            path: v.path,
            status: v.status.into(),
            binary: v.binary,
            old_mode: v.old_mode,
            new_mode: v.new_mode,
            hunks: v.hunks.into_iter().map(Into::into).collect(),
            additions: v.additions,
            deletions: v.deletions,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiSplitRow {
    pub left: Option<FfiDiffLine>,
    pub right: Option<FfiDiffLine>,
    pub meta: Option<String>,
}

impl From<SplitRow> for FfiSplitRow {
    fn from(v: SplitRow) -> Self {
        Self {
            left: v.left.map(Into::into),
            right: v.right.map(Into::into),
            meta: v.meta,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiPrDiff {
    pub raw: String,
    pub files: Vec<FfiDiffFile>,
    pub total_additions: u64,
    pub total_deletions: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiInlineCommentGroup {
    pub line_key: String,
    pub comments: Vec<FfiIssueComment>,
}
