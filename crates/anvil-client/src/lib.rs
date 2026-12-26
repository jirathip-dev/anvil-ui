pub mod diff;
pub mod error;
pub mod fmt;
pub mod helpers;
pub mod highlight;
pub mod http;
#[cfg(target_arch = "wasm32")]
mod http_wasm;
pub mod icons;
pub mod image;
pub mod keys;
pub mod live;
pub mod look;
pub mod markdown;
mod merge_offer;
pub mod models;
mod needs_look;
pub mod presentation;
pub mod route;
pub mod saved;
pub mod sse;
pub mod state;
pub mod stats;
pub mod theme;

pub use diff::{
    DiffFile, DiffFileStatus, DiffHunk, DiffLine, DiffLineKind, EmphasisSpan, SplitRow, anchor_of,
    diff_totals, file_line_count, group_inline_comments, parse_diff, split_rows,
};
pub use error::ClientError;
pub use fmt::{
    EventDescription, PR_TIMELINE_EVENT_LIMIT, PrTimelineEntry, PrTimelineKind, ago, day,
    describe_event, filter_matches, format_count, format_pct, format_size, format_stats_pct,
    last_activity, match_segments, parse_labels, plural, pr_timeline, short_sha,
};
pub use helpers::{
    DEFAULT_ACTOR, DEFAULT_PROMOTE_FROM, DEFAULT_PROMOTE_TO, DEFAULT_SEARCH_DELAY_MS,
    MAX_ACTOR_LEN, MAX_SEARCH_DELAY_MS, MergeConfirmation, PromotionPair, PromotionStep,
    SearchEnterAction, SearchFocusTarget, build_promotion_pr_request, clamp_search_delay_ms,
    classify_check_state, decode_pref_string, decode_pref_u64, encode_pref_string,
    is_protected_base, open_promotion_pr, parse_leak_hits, parse_settings_list, promotion_pair,
    resolve_search_enter, sort_checks, step_search_focus, summarize_checks, validate_actor,
    validate_git_remote_url,
};
pub use highlight::{HighlightSpan, SyntaxLang, TokenKind, highlight_diff_line, highlight_line};
pub use http::{AnvilClient, ClientConfig, encode_path, encode_segment};
pub use image::{MAX_IMAGE_BYTES, MAX_IMAGE_SIDE, SvgImage};
pub use keys::{
    GO_CHORD_TIMEOUT_MS, GoTarget, HELP_ENTRIES, KeyAction, KeyInput, KeyState, SearchTarget,
    search_target, step,
};
pub use live::{LiveRefresh, LoadGuard, Moved, RunningLoads, TICK_GROUP_MS};
pub use markdown::{
    MdBlock, MdContext, MdImage, MdImageSource, MdLinkTarget, MdListItem, MdSource, MdSpan,
    parse_inlines, parse_markdown,
};
pub use merge_offer::{MergeOffers, ShownPull};
pub use models::{
    BASE_CAPABILITIES, Baseline, Blob, Branch, BranchProtection, Capabilities, CheckClass,
    CheckRun, CheckSummary, ChecksSummary, CommitDetail, CommitLog, CommitSummary, Compare,
    CreateIssueRequest, CreatePrRequest, DiffSide, DiffStats, FileHit, FileLoc, FileStat,
    ForgeEvent, GatekeeperBaselines, GlobalSearch, Health, Hotspot, Issue, IssueComment,
    LanguageStat, LineAnchor, LineMatch, LocSummary, MirrorPushRequest, MirrorPushResult,
    PrDiffResponse, PullRequest, Ratchet, Readme, RepoFailure, RepoInfo, RepoSearch, RepoStats,
    StatsReport, Tree, TreeEntry, UpdateIssueRequest, UpdatePrRequest, UpdateProtectionRequest,
};
pub use needs_look::{
    FailingPr, NEEDS_LOOK_ROWS, NEEDS_LOOK_TITLE, NeedsLook, SHOW_ALL_LABEL, look_problem,
    needs_look,
};
pub use route::{
    NavHistory, PrTab, Route, Section, WebRoute, hash_id, parse_url, query_param, valid_repo,
};
pub use saved::{SAVED_LIST_NOTE, SavedServer};
pub use sse::{
    ConnectionState, DEFAULT_IDLE_PAUSE_MINS, MAX_IDLE_PAUSE_MINS, ReconnectBackoff, SseFrame,
    SseParser, StreamRefreshTracker, StreamUpdate, VisibilityStreamAction, clamp_idle_pause_mins,
    idle_pause_delay_ms, visibility_stream_action,
};
pub use state::{
    Action, AnvilStore, AppState, BoundedCache, CommitLogKey, DEFAULT_CACHE_CAP,
    DEFAULT_PR_DIFF_CACHE_CAP, Effect, EventsKey, FetchTarget, FilteredList, IssueDetailState,
    Loadable, PrDetailState, PrDiffCache, RepoState, SearchKey, SearchResult, reduce,
};
pub use stats::{
    BarSegment, LanguageRow, SLOTS, SplitPart, bar_segments, language_slots, normalize_languages,
    normalize_loc_split,
};
pub use theme::{
    DEFAULT_COLLAPSE_LINES, DiffMode, MAX_COLLAPSE_LINES, MIN_COLLAPSE_LINES, Palette, RgbaColor,
    SchemeChoice, clamp_collapse_lines,
};
