mod browse;

use std::collections::HashMap;

pub use browse::{
    FfiBaseline, FfiBlob, FfiBranch, FfiChecksSummary, FfiCommitDetail, FfiCommitLog,
    FfiCommitSummary, FfiCompare, FfiDiffFile, FfiDiffFileStatus, FfiDiffHunk, FfiDiffLine,
    FfiDiffLineKind, FfiDiffStats, FfiEmphasisSpan, FfiFileHit, FfiFileLoc, FfiFileStat,
    FfiGatekeeperBaselines, FfiGlobalSearch, FfiHotspot, FfiInlineCommentGroup, FfiLanguageStat,
    FfiLineMatch, FfiLocSummary, FfiPrDiff, FfiRatchet, FfiReadme, FfiRepoFailure, FfiRepoSearch,
    FfiRepoStats, FfiSplitRow, FfiStatsReport, FfiTree, FfiTreeEntry,
};

use anvil_client::{
    AppState, BranchProtection, Capabilities, CheckClass, CheckRun, CheckSummary, ConnectionState,
    DiffSide, ForgeEvent, Health, Issue, IssueComment, LineAnchor, MirrorPushResult, Moved,
    PromotionPair, PromotionStep, PullRequest, RepoInfo, StreamUpdate,
};

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiHealth {
    pub ok: bool,
    pub service: String,
    pub version: Option<String>,
    pub features: Option<Vec<String>>,
}

impl From<Health> for FfiHealth {
    fn from(v: Health) -> Self {
        Self {
            ok: v.ok,
            service: v.service,
            version: v.version,
            features: v.features,
        }
    }
}

/// Answer to whether the code on screen is still what its branch holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiMoved {
    No,
    Yes,
    Unknown,
}

impl From<Moved> for FfiMoved {
    fn from(v: Moved) -> Self {
        match v {
            Moved::No => Self::No,
            Moved::Yes => Self::Yes,
            Moved::Unknown => Self::Unknown,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiCapabilitySource {
    Listed,
    Probed,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiCapabilities {
    pub features: Vec<String>,
    pub source: FfiCapabilitySource,
    pub supports_browse: bool,
    pub supports_protection: bool,
    pub supports_stats: bool,
}

impl From<Capabilities> for FfiCapabilities {
    fn from(v: Capabilities) -> Self {
        Self {
            supports_browse: v.supports_browse(),
            supports_protection: v.supports_protection(),
            supports_stats: v.supports_stats(),
            source: if v.is_listed() {
                FfiCapabilitySource::Listed
            } else {
                FfiCapabilitySource::Probed
            },
            features: v.list(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiRepoInfo {
    pub name: String,
    pub path: String,
    pub default_branch: String,
    pub branches: Vec<String>,
    pub open_issues: u64,
    pub open_prs: u64,
}

impl From<RepoInfo> for FfiRepoInfo {
    fn from(v: RepoInfo) -> Self {
        Self {
            name: v.name,
            path: v.path,
            default_branch: v.default_branch,
            branches: v.branches,
            open_issues: v.open_issues,
            open_prs: v.open_prs,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiIssue {
    pub repo: String,
    pub number: u64,
    pub title: String,
    pub body: String,
    pub state: String,
    pub labels: Vec<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub closed_at: Option<i64>,
}

impl From<Issue> for FfiIssue {
    fn from(v: Issue) -> Self {
        Self {
            repo: v.repo,
            number: v.number,
            title: v.title,
            body: v.body,
            state: v.state,
            labels: v.labels,
            created_at: v.created_at,
            updated_at: v.updated_at,
            closed_at: v.closed_at,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiDiffSide {
    Old,
    New,
}

impl From<DiffSide> for FfiDiffSide {
    fn from(v: DiffSide) -> Self {
        match v {
            DiffSide::Old => Self::Old,
            DiffSide::New => Self::New,
        }
    }
}

impl From<FfiDiffSide> for DiffSide {
    fn from(v: FfiDiffSide) -> Self {
        match v {
            FfiDiffSide::Old => Self::Old,
            FfiDiffSide::New => Self::New,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiLineAnchor {
    pub file_path: String,
    pub line: u64,
    pub side: FfiDiffSide,
}

impl From<LineAnchor> for FfiLineAnchor {
    fn from(v: LineAnchor) -> Self {
        Self {
            file_path: v.file_path,
            line: v.line,
            side: v.side.into(),
        }
    }
}

impl From<FfiLineAnchor> for LineAnchor {
    fn from(v: FfiLineAnchor) -> Self {
        Self {
            file_path: v.file_path,
            line: v.line,
            side: v.side.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiIssueComment {
    pub id: i64,
    pub repo: String,
    pub number: u64,
    pub author: String,
    pub body: String,
    pub created_at: i64,
    pub file_path: Option<String>,
    pub line: Option<u64>,
    pub side: Option<String>,
}

impl From<IssueComment> for FfiIssueComment {
    fn from(v: IssueComment) -> Self {
        Self {
            id: v.id,
            repo: v.repo,
            number: v.number,
            author: v.author,
            body: v.body,
            created_at: v.created_at,
            file_path: v.file_path,
            line: v.line,
            side: v.side,
        }
    }
}

impl From<FfiIssueComment> for IssueComment {
    fn from(v: FfiIssueComment) -> Self {
        Self {
            id: v.id,
            repo: v.repo,
            number: v.number,
            author: v.author,
            body: v.body,
            created_at: v.created_at,
            file_path: v.file_path,
            line: v.line,
            side: v.side,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiPullRequest {
    pub draft: bool,
    pub repo: String,
    pub number: u64,
    pub issue: Option<u64>,
    pub head_branch: String,
    pub base_branch: String,
    pub title: String,
    pub body: String,
    pub head_sha: String,
    pub state: String,
    pub labels: Vec<String>,
    pub merge_sha: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub merged_at: Option<i64>,
}

impl From<PullRequest> for FfiPullRequest {
    fn from(v: PullRequest) -> Self {
        Self {
            draft: v.draft,
            repo: v.repo,
            number: v.number,
            issue: v.issue,
            head_branch: v.head_branch,
            base_branch: v.base_branch,
            title: v.title,
            body: v.body,
            head_sha: v.head_sha,
            state: v.state,
            labels: v.labels,
            merge_sha: v.merge_sha,
            created_at: v.created_at,
            updated_at: v.updated_at,
            merged_at: v.merged_at,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiCheckRun {
    pub repo: String,
    pub sha: String,
    pub name: String,
    pub state: String,
    pub summary: String,
    pub updated_at: i64,
}

impl From<CheckRun> for FfiCheckRun {
    fn from(v: CheckRun) -> Self {
        Self {
            repo: v.repo,
            sha: v.sha,
            name: v.name,
            state: v.state,
            summary: v.summary,
            updated_at: v.updated_at,
        }
    }
}

impl From<FfiCheckRun> for CheckRun {
    fn from(v: FfiCheckRun) -> Self {
        Self {
            repo: v.repo,
            sha: v.sha,
            name: v.name,
            state: v.state,
            summary: v.summary,
            updated_at: v.updated_at,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiCheckClass {
    Bad,
    Warn,
    Other,
    Ok,
}

impl From<CheckClass> for FfiCheckClass {
    fn from(v: CheckClass) -> Self {
        match v {
            CheckClass::Bad => Self::Bad,
            CheckClass::Warn => Self::Warn,
            CheckClass::Other => Self::Other,
            CheckClass::Ok => Self::Ok,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct FfiCheckSummary {
    pub ok: u64,
    pub warn: u64,
    pub bad: u64,
    pub other: u64,
    pub total: u64,
}

impl From<CheckSummary> for FfiCheckSummary {
    fn from(v: CheckSummary) -> Self {
        Self {
            ok: v.ok,
            warn: v.warn,
            bad: v.bad,
            other: v.other,
            total: v.total,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiForgeEvent {
    pub seq: i64,
    pub ts: i64,
    pub repo: String,
    pub kind: String,
    pub actor: String,
    pub data_json: String,
}

impl From<ForgeEvent> for FfiForgeEvent {
    fn from(v: ForgeEvent) -> Self {
        Self {
            seq: v.seq,
            ts: v.ts,
            repo: v.repo,
            kind: v.kind,
            actor: v.actor,
            data_json: serde_json::to_string(&v.data).unwrap_or_else(|_| "{}".to_owned()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiBranchProtection {
    pub repo: String,
    pub protected_branches: Vec<String>,
    pub require_checks: Vec<String>,
    pub owner_token_set: bool,
    pub reject_co_authored_by: bool,
    pub updated_at: Option<i64>,
}

impl From<BranchProtection> for FfiBranchProtection {
    fn from(v: BranchProtection) -> Self {
        Self {
            repo: v.repo,
            protected_branches: v.protected_branches,
            require_checks: v.require_checks,
            owner_token_set: v.owner_token_set,
            reject_co_authored_by: v.reject_co_authored_by,
            updated_at: v.updated_at,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiMirrorPushResult {
    pub sha: String,
}

impl From<MirrorPushResult> for FfiMirrorPushResult {
    fn from(v: MirrorPushResult) -> Self {
        Self { sha: v.sha }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiPromotionPair {
    pub from: String,
    pub to: String,
}

impl From<PromotionPair> for FfiPromotionPair {
    fn from(v: PromotionPair) -> Self {
        Self {
            from: v.from,
            to: v.to,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum FfiPromotionStep {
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

impl From<PromotionStep> for FfiPromotionStep {
    fn from(v: PromotionStep) -> Self {
        match v {
            PromotionStep::Find => Self::Find,
            PromotionStep::Open => Self::Open,
            PromotionStep::Merge { pr_number } => Self::Merge { pr_number },
            PromotionStep::Done {
                pr_number,
                merge_sha,
            } => Self::Done {
                pr_number,
                merge_sha,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiConnectionState {
    Off,
    Live,
    Reconnecting,
    Offline,
}

impl From<ConnectionState> for FfiConnectionState {
    fn from(v: ConnectionState) -> Self {
        match v {
            ConnectionState::Off => Self::Off,
            ConnectionState::Live => Self::Live,
            ConnectionState::Reconnecting => Self::Reconnecting,
            ConnectionState::Offline => Self::Offline,
        }
    }
}

impl From<FfiConnectionState> for ConnectionState {
    fn from(v: FfiConnectionState) -> Self {
        match v {
            FfiConnectionState::Off => Self::Off,
            FfiConnectionState::Live => Self::Live,
            FfiConnectionState::Reconnecting => Self::Reconnecting,
            FfiConnectionState::Offline => Self::Offline,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum FfiStreamUpdate {
    Init,
    Tick,
    Unknown { event: String, data: String },
}

impl From<StreamUpdate> for FfiStreamUpdate {
    fn from(v: StreamUpdate) -> Self {
        match v {
            StreamUpdate::Init => Self::Init,
            StreamUpdate::Tick => Self::Tick,
            StreamUpdate::Unknown { event, data } => Self::Unknown { event, data },
        }
    }
}

impl From<FfiStreamUpdate> for StreamUpdate {
    fn from(v: FfiStreamUpdate) -> Self {
        match v {
            FfiStreamUpdate::Init => Self::Init,
            FfiStreamUpdate::Tick => Self::Tick,
            FfiStreamUpdate::Unknown { event, data } => Self::Unknown { event, data },
        }
    }
}

/// Loading / staleness metadata for one cached slice in [`FfiAppSnapshot`].
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiLoadMeta {
    pub loading: bool,
    pub stale: bool,
    pub error: Option<String>,
}

/// Top-level reducer state snapshot for thin `@Observable` `SwiftUI` views.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiAppSnapshot {
    pub revision: u64,
    pub connection: FfiConnectionState,
    pub capabilities: FfiCapabilities,
    pub stream_ticks: u64,
    pub selected_repo: Option<String>,
    pub repos: Vec<FfiRepoInfo>,
    pub repos_meta: FfiLoadMeta,
    /// True while `repos` is the list an earlier start saved.
    pub repos_saved: bool,
    /// Newest event timestamp per repository.
    pub repo_activity: HashMap<String, i64>,
    pub events: Vec<FfiForgeEvent>,
    pub events_meta: FfiLoadMeta,
    pub last_error: Option<String>,
}

impl From<&AppState> for FfiAppSnapshot {
    fn from(s: &AppState) -> Self {
        let (events, events_meta) = s.global_events().map_or_else(
            || {
                (
                    Vec::new(),
                    FfiLoadMeta {
                        loading: false,
                        stale: true,
                        error: None,
                    },
                )
            },
            |slot| {
                (
                    slot.data
                        .as_ref()
                        .map_or_default(|list| list.iter().cloned().map(Into::into).collect()),
                    FfiLoadMeta {
                        loading: slot.loading,
                        stale: slot.stale,
                        error: slot.error.clone(),
                    },
                )
            },
        );
        Self {
            revision: s.revision,
            connection: s.connection.into(),
            capabilities: s.capabilities.clone().into(),
            stream_ticks: s.stream_ticks,
            selected_repo: s.selected_repo.clone(),
            repos: s
                .repos
                .data
                .as_ref()
                .map_or_default(|list| list.iter().cloned().map(Into::into).collect()),
            repos_meta: FfiLoadMeta {
                loading: s.repos.loading,
                stale: s.repos.stale,
                error: s.repos.error.clone(),
            },
            repos_saved: s.repos_saved,
            repo_activity: s.repo_activity().into_iter().collect(),
            events,
            events_meta,
            last_error: s.last_error.clone(),
        }
    }
}

impl From<AppState> for FfiAppSnapshot {
    fn from(s: AppState) -> Self {
        Self::from(&s)
    }
}
