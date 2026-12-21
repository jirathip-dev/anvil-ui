//! Pure-Rust typed HTTP/SSE client, unified diff & Markdown parsers, and deterministic state
//! reducer for Anvil's `/api/v1` API.
//!
//! Shared directly by `crates/anvil-ffi` (`UniFFI` 0.33 Swift 6 bridge for Apple platforms) and
//! native frontends such as `crates/anvil-desktop` (GPUI).

pub mod diff;
pub mod error;
pub mod helpers;
pub mod http;
pub mod markdown;
pub mod models;
pub mod sse;
pub mod state;

pub use diff::{
    DiffFile, DiffFileStatus, DiffHunk, DiffLine, DiffLineKind, EmphasisSpan, SplitRow, anchor_of,
    diff_totals, file_line_count, group_inline_comments, parse_diff, split_rows,
};
pub use error::ClientError;
pub use helpers::{
    DEFAULT_PROMOTE_FROM, DEFAULT_PROMOTE_TO, MergeConfirmation, PromotionPair, PromotionStep,
    build_promotion_pr_request, classify_check_state, is_protected_base, open_promotion_pr,
    parse_leak_hits, parse_settings_list, promotion_pair, sort_checks, summarize_checks,
};
pub use http::{AnvilClient, ClientConfig, encode_path, encode_segment};
pub use markdown::{
    MdBlock, MdContext, MdLinkTarget, MdListItem, MdSpan, parse_inlines, parse_markdown,
};
pub use models::{
    BASE_CAPABILITIES, Baseline, Blob, Branch, BranchProtection, Capabilities, CheckClass,
    CheckRun, CheckSummary, ChecksSummary, CommitDetail, CommitLog, CommitSummary, Compare,
    CreateIssueRequest, CreatePrRequest, DiffSide, DiffStats, FileHit, FileLoc, FileStat,
    ForgeEvent, GatekeeperBaselines, GlobalSearch, Health, Hotspot, Issue, IssueComment,
    LanguageStat, LineAnchor, LineMatch, LocSummary, MirrorPushRequest, MirrorPushResult,
    PrDiffResponse, PullRequest, Ratchet, Readme, RepoFailure, RepoInfo, RepoSearch, RepoStats,
    StatsReport, Tree, TreeEntry, UpdateIssueRequest, UpdatePrRequest, UpdateProtectionRequest,
};
pub use sse::{ConnectionState, SseFrame, SseParser, StreamUpdate};
pub use state::{
    Action, AnvilStore, AppState, BoundedCache, CommitLogKey, DEFAULT_CACHE_CAP, Effect, EventsKey,
    FetchTarget, FilteredList, IssueDetailState, Loadable, PrDetailState, RepoState, SearchKey,
    SearchResult, reduce,
};
