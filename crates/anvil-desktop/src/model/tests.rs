use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use anvil_client::{
    BranchProtection, ClientConfig, ClientError, CommitLogKey, CommitSummary, CreateIssueRequest,
    EmphasisSpan, EventsKey, ForgeEvent, MAX_COLLAPSE_LINES, MIN_COLLAPSE_LINES, MergeConfirmation,
    PromotionPair, SearchKey, UpdateIssueRequest, UpdateProtectionRequest,
};
use axum::extract::Query;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::mpsc;

use super::backend::{BackendEvent, DesktopBackend};
use super::config::{
    CliOutcome, DiffMode, LaunchOverrides, Prefs, SchemeChoice, clamp_collapse_lines, load_prefs,
    parse_launch, save_prefs,
};
use super::controller::{
    ActiveSheet, MoreTabs, UiState, inline_comment_draft_key, issue_comment_draft_key,
    issue_edit_keys, issue_new_keys, repo_settings_keys, validate_mirror_push,
};
use super::fmt::{
    ago, day, describe_event, filter_matches, format_count, format_pct, format_size,
    match_segments, parse_labels, plural, short_sha,
};
use super::highlight::{SyntaxLang, TokenKind, highlight_diff_line, highlight_line};
use super::keys::{
    GO_CHORD_TIMEOUT_MS, GoTarget, KeyAction, KeyInput, KeyState, SearchTarget, step,
};
use super::route::{NavHistory, PrTab, Route, Section};
use super::theme::Palette;

static TEMP_DIR_SEQ: AtomicUsize = AtomicUsize::new(0);

fn unique_test_dir(tag: &str) -> std::path::PathBuf {
    let n = TEMP_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("anvil-desktop-{tag}-{}-{n}", std::process::id()))
}

#[test]
fn config_cli_and_env_precedence_and_token_redaction() {
    let saved = Prefs {
        server_url: "http://saved.local:4100".to_owned(),
        actor: "saved-actor".to_owned(),
        ..Prefs::default()
    };
    let args = vec![
        "--url".to_owned(),
        "http://forge.local:9000".to_owned(),
        "--token".to_owned(),
        "secret-tok-123".to_owned(),
        "--actor".to_owned(),
        "alice".to_owned(),
    ];
    let outcome = parse_launch(
        &args,
        Some("http://ignored:4100"),
        Some("ignored-tok"),
        Some("env-actor"),
        saved.clone(),
        None,
    );
    let Ok(CliOutcome::Run(cfg)) = outcome else {
        assert!(matches!(outcome, Ok(CliOutcome::Run(_))));
        return;
    };
    assert_eq!(cfg.effective_server_url(), "http://forge.local:9000");
    assert_eq!(cfg.token.as_deref(), Some("secret-tok-123"));
    assert_eq!(cfg.effective_actor(), "alice");
    assert_eq!(cfg.saved_prefs.server_url, saved.server_url);
    assert_eq!(cfg.saved_prefs.actor, saved.actor);

    let debug = format!("{cfg:?}");
    assert!(!debug.contains("secret-tok-123"));
    assert!(debug.contains("[REDACTED]"));
    assert!(matches!(
        parse_launch(&["--help".into()], None, None, None, Prefs::default(), None),
        Ok(CliOutcome::Help(_))
    ));
    assert!(
        parse_launch(
            &["--unknown".into()],
            None,
            None,
            None,
            Prefs::default(),
            None
        )
        .is_err()
    );
}

#[test]
fn config_temporary_overrides_are_not_persisted() -> Result<(), &'static str> {
    let saved = Prefs {
        server_url: "http://saved.local:4100".to_owned(),
        actor: "saved-actor".to_owned(),
        ..Prefs::default()
    };
    let args = vec!["--url".to_owned(), "http://other.local:9000".to_owned()];
    let Ok(CliOutcome::Run(cfg)) = parse_launch(&args, None, None, Some("env-actor"), saved, None)
    else {
        return Err("parse_launch should succeed");
    };
    let dir = unique_test_dir("overrides");
    let path = dir.join("prefs.json");
    let mut ui = UiState::new(cfg.saved_prefs, cfg.overrides);
    assert_eq!(ui.effective_server_url(), "http://other.local:9000");
    assert_eq!(ui.effective_actor(), "env-actor");

    ui.prefs.scheme = SchemeChoice::Paper;
    ui.prefs.diff = DiffMode::Split;
    assert!(save_prefs(&path, &ui.prefs).is_ok());
    let reloaded = load_prefs(&path);
    assert_eq!(reloaded.server_url, "http://saved.local:4100");
    assert_eq!(reloaded.actor, "saved-actor");
    assert_eq!(reloaded.scheme, SchemeChoice::CleanLight);
    assert_eq!(reloaded.diff, DiffMode::Split);

    ui.set_persisted_server_url("http://explicit.local:4200".into());
    assert_eq!(ui.effective_server_url(), "http://explicit.local:4200");
    assert_eq!(ui.effective_actor(), "env-actor");
    assert!(save_prefs(&path, &ui.prefs).is_ok());
    let reloaded2 = load_prefs(&path);
    assert_eq!(reloaded2.server_url, "http://explicit.local:4200");
    assert_eq!(reloaded2.actor, "saved-actor");
    drop(std::fs::remove_dir_all(&dir));
    Ok(())
}

#[test]
fn prefs_roundtrip_and_sanitization() {
    let dir = unique_test_dir("prefs");
    let path = dir.join("prefs.json");
    let prefs = Prefs {
        server_url: "http://127.0.0.1:4100".to_owned(),
        scheme: SchemeChoice::Paper,
        diff: DiffMode::Split,
        collapse_lines: clamp_collapse_lines(15),
        actor: "reviewer".to_owned(),
    };
    assert_eq!(prefs.collapse_lines, MIN_COLLAPSE_LINES);
    assert_eq!(
        clamp_collapse_lines(MAX_COLLAPSE_LINES + 500),
        MAX_COLLAPSE_LINES
    );
    assert!(save_prefs(&path, &prefs).is_ok());
    let loaded = load_prefs(&path);
    assert_eq!(
        loaded,
        Prefs {
            scheme: SchemeChoice::CleanLight,
            ..prefs.clone()
        }
    );

    let out_of_range = Prefs {
        collapse_lines: MAX_COLLAPSE_LINES + 99,
        ..prefs
    };
    assert!(save_prefs(&path, &out_of_range).is_ok());
    assert_eq!(load_prefs(&path).collapse_lines, MAX_COLLAPSE_LINES);
    drop(std::fs::remove_dir_all(&dir));
}

#[test]
fn themes_resolve_all_five_schemes() {
    let dark_auto = Palette::resolve(SchemeChoice::Auto, true);
    let light_auto = Palette::resolve(SchemeChoice::Auto, false);
    assert_eq!(dark_auto, Palette::resolve(SchemeChoice::CleanDark, false));
    assert_eq!(light_auto, Palette::resolve(SchemeChoice::CleanLight, true));
    let gh = Palette::resolve(SchemeChoice::GithubDark, false);
    let paper = Palette::resolve(SchemeChoice::Paper, true);
    assert_ne!(gh.bg, paper.bg);
    assert_ne!(gh.stat_color(0), gh.stat_color(1));
}

#[test]
fn nav_history_tracks_back_forward_and_sections() {
    let mut hist = NavHistory::default();
    assert_eq!(hist.current(), &Route::Repos);
    assert!(!hist.can_go_back());
    let tree = Route::repo_home("demo", true);
    assert_eq!(tree.section(), Some(Section::Code));
    assert!(hist.push(tree.clone()));
    assert!(!hist.push(tree));
    assert!(hist.push(Route::Prs {
        repo: "demo".into(),
        all: false
    }));
    assert!(hist.can_go_back());
    assert!(hist.go_back());
    assert!(hist.can_go_forward());
    assert!(hist.go_forward());
    assert_eq!(hist.current().section(), Some(Section::Prs));
}

#[test]
fn keyboard_shortcuts_match_web_ui_and_merge_invariant() {
    let mk = |key: &'static str, now_ms: u64| KeyInput {
        key,
        meta: false,
        ctrl: false,
        alt: false,
        typing: false,
        now_ms,
    };

    let (ks, act) = step(KeyState::default(), &mk("g", 100), GO_CHORD_TIMEOUT_MS);
    assert_eq!(act, None);
    let (ks, act) = step(ks, &mk("p", 500), GO_CHORD_TIMEOUT_MS);
    assert_eq!(act, Some(KeyAction::Go(GoTarget::Prs)));
    let (ks, act) = step(ks, &mk("g", 1000), GO_CHORD_TIMEOUT_MS);
    assert_eq!(act, None);
    let (ks, act) = step(ks, &mk("p", 3000), GO_CHORD_TIMEOUT_MS);
    assert_eq!(act, Some(KeyAction::FileStep(-1)));
    let (ks, act) = step(ks, &mk("m", 3100), GO_CHORD_TIMEOUT_MS);
    assert_eq!(act, Some(KeyAction::OpenMergeSheet));
    assert_eq!(
        step(ks, &mk("1", 3200), GO_CHORD_TIMEOUT_MS).1,
        Some(KeyAction::Tab(PrTab::Conversation))
    );
    assert_eq!(
        step(ks, &mk("2", 3300), GO_CHORD_TIMEOUT_MS).1,
        Some(KeyAction::Tab(PrTab::Files))
    );
    assert_eq!(
        step(ks, &mk("3", 3400), GO_CHORD_TIMEOUT_MS).1,
        Some(KeyAction::Tab(PrTab::Checks))
    );
    let typing_m = KeyInput {
        typing: true,
        ..mk("m", 3500)
    };
    assert_eq!(step(ks, &typing_m, GO_CHORD_TIMEOUT_MS).1, None);
    let cmd_k = KeyInput {
        meta: true,
        ..mk("k", 3600)
    };
    assert_eq!(
        step(ks, &cmd_k, GO_CHORD_TIMEOUT_MS).1,
        Some(KeyAction::Search)
    );
    assert_eq!(
        step(ks, &mk("Escape", 3700), GO_CHORD_TIMEOUT_MS).1,
        Some(KeyAction::Escape)
    );
}

#[test]
fn formatters_dates_counts_filters_and_events() {
    assert_eq!(ago(1_000, 1_030), "30s");
    assert_eq!(ago(1_000, 4_600), "1h");
    assert_eq!(day(0), "1970-01-01");
    assert_eq!(day(1_704_067_200), "2024-01-01");
    assert_eq!(short_sha("abcdef123456"), "abcdef1");
    assert_eq!(format_size(512), "512 B");
    assert_eq!(format_size(2048), "2 KB");
    assert_eq!(format_count(12_345), "12,345");
    assert_eq!(plural(1, "file"), "1 file");
    assert_eq!(plural(3, "file"), "3 files");
    assert_eq!(format_pct(12.34), "12%");
    assert!(filter_matches("Fix OAuth handler", "fix auth"));
    assert!(!filter_matches("Fix OAuth handler", "fix db"));
    assert_eq!(
        parse_labels("bug, ui , bug, docs"),
        vec!["bug", "ui", "docs"]
    );

    let ev = ForgeEvent {
        seq: 1,
        ts: 100,
        repo: "demo".into(),
        kind: "pr.merged".into(),
        actor: "bot".into(),
        data: json!({"number": 7, "base": "main"}),
    };
    assert!(describe_event(&ev).detail.contains("#7"));
    let segs = match_segments("hello World world", "world");
    assert_eq!(segs.iter().filter(|(_, hit)| *hit).count(), 2);
}

#[test]
fn route_from_md_link_maps_shared_markdown_targets() {
    assert_eq!(
        Route::from_md_link(&anvil_client::MdLinkTarget::External(
            "https://example.com".into()
        )),
        None
    );
    assert_eq!(
        Route::from_md_link(&anvil_client::MdLinkTarget::Fragment("sec".into())),
        None
    );
    assert_eq!(
        Route::from_md_link(&anvil_client::MdLinkTarget::Tree {
            repo: "demo".into(),
            git_ref: "main".into(),
            path: "docs".into(),
        }),
        Some(Route::tree("demo", "main", "docs"))
    );
    assert_eq!(
        Route::from_md_link(&anvil_client::MdLinkTarget::Blob {
            repo: "demo".into(),
            git_ref: "main".into(),
            path: "docs/guide.md".into(),
            line: Some(12),
        }),
        Some(Route::blob("demo", "main", "docs/guide.md", Some(12)))
    );
    assert_eq!(
        Route::from_md_link(&anvil_client::MdLinkTarget::Issue {
            repo: "demo".into(),
            number: 42,
        }),
        Some(Route::IssueDetail {
            repo: "demo".into(),
            number: 42,
        })
    );
    assert_eq!(
        Route::from_md_link(&anvil_client::MdLinkTarget::Commit {
            repo: "demo".into(),
            sha: "abcdef1234".into(),
        }),
        Some(Route::Commit {
            repo: "demo".into(),
            sha: "abcdef1234".into(),
        })
    );
}

#[test]
fn syntax_highlighter_tokens_and_emphasis_overlay() {
    assert_eq!(
        SyntaxLang::from_path_or_tag("src/main.rs"),
        SyntaxLang::Rust
    );
    assert_eq!(
        SyntaxLang::from_path_or_tag("app.tsx"),
        SyntaxLang::JavaScript
    );
    let line = "pub fn answer() -> u64 { 42 } // note";
    let spans = highlight_line(SyntaxLang::Rust, line);
    assert!(spans.iter().any(|s| s.kind == TokenKind::Keyword));
    assert!(spans.iter().any(|s| s.kind == TokenKind::Number));
    assert!(spans.iter().any(|s| s.kind == TokenKind::Comment));

    let emp = Some(EmphasisSpan { start: 7, end: 13 });
    let diff_spans = highlight_diff_line(SyntaxLang::Rust, line, emp);
    assert!(
        diff_spans
            .iter()
            .any(|s| s.emphasized && s.start == 7 && s.end == 13)
    );
}

#[test]
fn dismiss_only_top_sheet_and_never_lose_an_active_confirmation() {
    let mut ui = UiState::new(Prefs::default(), LaunchOverrides::default());
    for sheet in [ActiveSheet::Promote, ActiveSheet::Merge] {
        ui.open_sheet(sheet);
        ui.typed_confirm = "main".into();
        ui.busy = Some(super::controller::BusyAction::Merge);
        ui.request_dismiss();
        assert!(!ui.confirm_close);
        assert_eq!(ui.sheet, Some(sheet));
        ui.busy = None;
        ui.request_dismiss();
        assert!(ui.confirm_close);
        ui.request_dismiss();
        assert_eq!(ui.typed_confirm, "main");
        assert!(!ui.confirm_close);
        ui.request_dismiss();
        assert!(ui.close_sheet_if(sheet));
        assert_eq!(ui.typed_confirm, "");
        assert!(ui.sheet.is_none());
    }
}

#[test]
fn ui_state_sheet_guard_and_mirror_push_validation() {
    let mut ui = UiState::new(Prefs::default(), LaunchOverrides::default());
    ui.open_sheet(ActiveSheet::Merge);
    ui.typed_confirm = "main".into();
    ui.more_tabs.toggle();
    assert_eq!(ui.more_tabs, MoreTabs::Open);
    assert!(!ui.close_sheet_if(ActiveSheet::Settings));
    assert_eq!(ui.sheet, Some(ActiveSheet::Merge));
    ui.open_sheet(ActiveSheet::Settings);
    assert!(!ui.close_sheet_if(ActiveSheet::Merge));
    assert_eq!(ui.sheet, Some(ActiveSheet::Settings));
    assert!(ui.close_sheet_if(ActiveSheet::Settings));
    assert!(ui.sheet.is_none());

    assert_eq!(
        validate_mirror_push("   ", None, "main"),
        Err("remote URL is required")
    );
    assert_eq!(
        validate_mirror_push("git@host:o/r.git", Some("   "), "main"),
        Err("branch is required")
    );
    assert_eq!(
        validate_mirror_push(" git@host:o/r.git ", None, "staging"),
        Ok(("git@host:o/r.git".into(), "staging".into()))
    );
}

#[test]
fn search_action_focuses_page_field_on_search_route_instead_of_opening_sheet() {
    let mut ui = UiState::new(Prefs::default(), LaunchOverrides::default());
    assert_eq!(ui.search_target(true), SearchTarget::OpenSheet);
    assert_eq!(ui.search_target(false), SearchTarget::Unavailable);
    assert!(ui.navigate(Route::Search {
        repo: Some("anvil".into()),
        query: "fn main".into(),
    }));
    assert_eq!(ui.search_target(true), SearchTarget::FocusPage);
    assert_eq!(ui.search_target(false), SearchTarget::Unavailable);
}

#[test]
fn ui_state_navigation_collapse_drafts_and_go_targets() {
    let mut ui = UiState::new(Prefs::default(), LaunchOverrides::default());
    ui.open_sheet(ActiveSheet::Merge);
    ui.typed_confirm = "main".into();
    ui.more_tabs.toggle();
    assert_eq!(ui.more_tabs, MoreTabs::Open);
    assert!(ui.navigate(Route::Prs {
        repo: "anvil".into(),
        all: false
    }));
    assert!(ui.sheet.is_none());
    assert_eq!(ui.typed_confirm, "");
    assert_eq!(ui.more_tabs, MoreTabs::Closed);
    assert!(ui.is_diff_file_open("a.rs", 50, false));
    assert!(!ui.is_diff_file_open("big.rs", 500, false));
    assert!(ui.is_diff_file_open("big.rs", 500, true));
    ui.toggle_diff_file("big.rs", 500);
    assert!(ui.is_diff_file_open("big.rs", 500, false));

    let k = issue_comment_draft_key("anvil", 9);
    ui.set_draft(k.clone(), "looks good".into());
    assert_eq!(ui.draft(&k), "looks good");
    ui.clear_draft(&k);
    assert_eq!(ui.draft(&k), "");

    assert_eq!(
        ui.resolve_go(GoTarget::Code, true, true),
        Some(Route::Tree {
            repo: "anvil".into(),
            rest: None
        })
    );
    assert_eq!(ui.resolve_go(GoTarget::Code, false, false), None);
    let _ = (
        inline_comment_draft_key(
            "anvil",
            1,
            &anvil_client::LineAnchor {
                file_path: "a.rs".into(),
                line: 2,
                side: anvil_client::DiffSide::New,
            },
        ),
        issue_edit_keys("anvil", 1),
        issue_new_keys("anvil"),
        repo_settings_keys("anvil"),
    );
}

#[test]
fn protection_saves_only_over_loaded_settings() {
    let mut ui = UiState::new(Prefs::default(), LaunchOverrides::default());
    ui.protect_reject_co_authored = Some(true);
    assert_eq!(ui.protection_patch("demo", None), None);

    let loaded = BranchProtection {
        repo: "demo".into(),
        protected_branches: vec!["main".into(), "release/*".into()],
        require_checks: vec!["ci".into()],
        owner_token_set: true,
        reject_co_authored_by: false,
        updated_at: None,
    };
    let (_, checks_key, _, _) = repo_settings_keys("demo");
    ui.set_draft(checks_key, "ci, lint".into());
    assert_eq!(
        ui.protection_patch("demo", Some(&loaded)),
        Some(UpdateProtectionRequest {
            protected_branches: Some(loaded.protected_branches.clone()),
            require_checks: Some(vec!["ci".into(), "lint".into()]),
            reject_co_authored_by: Some(true),
        })
    );
}

struct MockHarness {
    merge_calls: Arc<AtomicUsize>,
    search_calls: Arc<AtomicUsize>,
    search_tx: mpsc::UnboundedSender<String>,
    list_features: bool,
    open_prs_in_list: bool,
}

fn add_browse_routes(router: Router) -> Router {
    router
        .route("/api/v1/repos/demo/tree/{*rest}", get(mock_tree))
        .route("/api/v1/repos/demo/blob/{*rest}", get(mock_blob))
        .route("/api/v1/repos/demo/commits/{*git_ref}", get(mock_commits))
        .route("/api/v1/repos/demo/commit/{sha}", get(mock_commit_detail))
        .route("/api/v1/repos/demo/compare/{*spec}", get(mock_compare))
        .route("/api/v1/repos/demo/branches", get(mock_branches))
        .route("/api/v1/repos/demo/checks/{sha}", get(mock_checks))
        .route("/api/v1/repos/demo/stats/{*git_ref}", get(mock_stats))
        .route("/api/v1/repos/demo/protection", get(mock_protection))
}

fn add_tracker_routes(
    router: Router,
    open_prs_in_list: bool,
    merge_calls: Arc<AtomicUsize>,
) -> Router {
    router
        .route(
            "/api/v1/repos/demo/issues",
            get(mock_list_issues).post(mock_create_issue),
        )
        .route(
            "/api/v1/repos/demo/issues/10",
            get(mock_get_issue).patch(mock_patch_issue),
        )
        .route(
            "/api/v1/repos/demo/issues/10/comments",
            get(mock_issue_comments),
        )
        .route(
            "/api/v1/repos/demo/prs",
            get(move || async move { mock_list_prs(open_prs_in_list) }).post(mock_create_pr),
        )
        .route(
            "/api/v1/repos/demo/prs/4",
            get(mock_get_pr).patch(mock_patch_pr),
        )
        .route("/api/v1/repos/demo/prs/4/comments", get(mock_pr_comments))
        .route("/api/v1/repos/demo/prs/4/diff", get(mock_pr_diff))
        .route(
            "/api/v1/repos/demo/prs/4/merge",
            post(move |Json(body): Json<Value>| {
                let counter = Arc::clone(&merge_calls);
                async move { mock_merge_pr(&counter, &body) }
            }),
        )
}

fn build_mock_router(harness: MockHarness) -> Router {
    let list_features = harness.list_features;
    let search_calls = harness.search_calls;
    let search_tx = harness.search_tx;
    let repo_search_calls = Arc::clone(&search_calls);
    let repo_search_tx = search_tx.clone();

    let base = Router::new()
        .route(
            "/api/v1/health",
            get(move || async move { mock_health(list_features) }),
        )
        .route("/api/v1/repos", get(mock_repos))
        .route("/api/v1/events", get(mock_events))
        .route(
            "/api/v1/repos/demo/search",
            get(move |Query(params): Query<HashMap<String, String>>| {
                let c = Arc::clone(&repo_search_calls);
                let tx = repo_search_tx.clone();
                async move { mock_repo_search(&c, &tx, &params) }
            }),
        )
        .route(
            "/api/v1/search",
            get(move |Query(params): Query<HashMap<String, String>>| {
                let c = Arc::clone(&search_calls);
                let tx = search_tx.clone();
                async move { mock_global_search(&c, &tx, &params) }
            }),
        );
    let with_browse = add_browse_routes(base);
    add_tracker_routes(with_browse, harness.open_prs_in_list, harness.merge_calls)
}

fn mock_health(list_features: bool) -> Json<Value> {
    if list_features {
        Json(json!({
            "ok": true,
            "service": "anvil",
            "features": ["repos", "issues", "prs", "checks", "events", "stream", "browse", "protection", "stats"]
        }))
    } else {
        Json(json!({ "ok": true, "service": "anvil" }))
    }
}

async fn mock_repos() -> Json<Value> {
    Json(json!([{
        "name": "demo",
        "path": "/srv/demo.git",
        "default_branch": "main",
        "branches": ["main", "staging"],
        "open_issues": 1,
        "open_prs": 1
    }]))
}

async fn mock_events() -> Json<Value> {
    Json(json!([{
        "seq": 1,
        "ts": 1000,
        "repo": "demo",
        "kind": "pr.opened",
        "actor": "alice",
        "data": {"number": 4}
    }]))
}

async fn mock_tree() -> Json<Value> {
    Json(json!({
        "ref": "main",
        "commit": "abc1234",
        "path": "",
        "sha": "tree111",
        "entries": [{
            "name": "lib.rs",
            "path": "src/lib.rs",
            "kind": "blob",
            "mode": "100644",
            "size": 42,
            "sha": "blob111"
        }],
        "readme": null
    }))
}

async fn mock_blob() -> Json<Value> {
    Json(json!({
        "ref": "main",
        "commit": "abc1234",
        "path": "src/lib.rs",
        "name": "lib.rs",
        "sha": "blob111",
        "size": 12,
        "binary": false,
        "too_large": false,
        "lines": 1,
        "content": "fn main() {}\n"
    }))
}

fn sample_commit_json() -> Value {
    json!({
        "sha": "abc1234567",
        "short_sha": "abc1234",
        "parents": [],
        "author_name": "dev",
        "author_email": "dev@local",
        "author_time": 1000,
        "committer_name": "dev",
        "committer_email": "dev@local",
        "committer_time": 1000,
        "summary": "feat: native desktop",
        "body": ""
    })
}

async fn mock_commits() -> Json<Value> {
    Json(json!({
        "ref": "main",
        "commit": "abc1234567",
        "commits": [sample_commit_json()],
        "has_more": false
    }))
}

async fn mock_commit_detail() -> Json<Value> {
    Json(json!({
        "sha": "abc1234567",
        "short_sha": "abc1234",
        "parents": [],
        "author_name": "dev",
        "author_email": "dev@local",
        "author_time": 1000,
        "committer_name": "dev",
        "committer_email": "dev@local",
        "committer_time": 1000,
        "summary": "feat: native desktop",
        "body": "",
        "files": [],
        "stats": {"files_changed": 1, "additions": 3, "deletions": 0},
        "diff": "",
        "diff_truncated": false
    }))
}

async fn mock_compare() -> Json<Value> {
    Json(json!({
        "base": "main",
        "head": "staging",
        "base_sha": "1111111",
        "head_sha": "abc1234",
        "merge_base": "1111111",
        "three_dot": true,
        "ahead_by": 1,
        "behind_by": 0,
        "commits": [sample_commit_json()],
        "files": [],
        "stats": {"files_changed": 1, "additions": 3, "deletions": 0},
        "diff": "",
        "diff_truncated": false
    }))
}

async fn mock_branches() -> Json<Value> {
    Json(json!([{
        "name": "main",
        "sha": "abc1234",
        "default": true,
        "ahead": 0,
        "behind": 0,
        "summary": "init",
        "author": "dev",
        "timestamp": 1000
    }]))
}

async fn mock_checks() -> Json<Value> {
    Json(json!([{
        "id": 1,
        "repo": "demo",
        "sha": "abc1234",
        "name": "gatekeeper",
        "state": "success",
        "summary": "ok",
        "url": "",
        "created_at": 1000,
        "updated_at": 1001
    }]))
}

async fn mock_stats() -> Json<Value> {
    Json(json!({
        "ref": "main",
        "cached": true,
        "computed_at": 1000,
        "version": 1,
        "commit": "abc1234",
        "commit_time": 1000,
        "files": 3,
        "skipped_files": 0,
        "loc": {
            "prod_loc": 100,
            "test_loc": 40,
            "docs_loc": 10,
            "config_loc": 5,
            "total_loc": 155,
            "test_pct": 25.8
        },
        "languages": [],
        "largest_files": [],
        "hotspots_14d": [],
        "gatekeeper": {"ratchets": [], "baselines": []},
        "checks": {
            "state": "success",
            "total": 1,
            "passed": 1,
            "failed": 0,
            "skipped": 0,
            "pending": 0,
            "runs": []
        }
    }))
}

async fn mock_protection() -> Json<Value> {
    Json(json!({
        "repo": "demo",
        "protected_branches": ["main"],
        "require_checks": ["gatekeeper"],
        "reject_co_authored_by": true,
        "owner_token_set": true,
        "updated_at": 1000
    }))
}

fn sample_issue_json() -> Value {
    json!({
        "repo": "demo",
        "number": 10,
        "title": "desktop parity",
        "body": "works",
        "state": "open",
        "labels": ["ui"],
        "created_at": 1000,
        "updated_at": 1000
    })
}

async fn mock_list_issues() -> Json<Value> {
    Json(json!([sample_issue_json()]))
}

async fn mock_get_issue() -> Json<Value> {
    Json(sample_issue_json())
}

async fn mock_issue_comments() -> Json<Value> {
    Json(json!([{
        "id": 1,
        "repo": "demo",
        "number": 10,
        "author": "alice",
        "body": "looks good",
        "created_at": 1001
    }]))
}

async fn mock_create_issue(Json(body): Json<Value>) -> Json<Value> {
    Json(json!({
        "repo": "demo",
        "number": 10,
        "title": body.get("title").and_then(Value::as_str).unwrap_or(""),
        "body": body.get("body").and_then(Value::as_str).unwrap_or(""),
        "state": "open",
        "labels": body.get("labels").cloned().unwrap_or_else(|| json!([])),
        "created_at": 1000,
        "updated_at": 1000
    }))
}

async fn mock_patch_issue(Json(body): Json<Value>) -> Json<Value> {
    Json(json!({
        "repo": "demo",
        "number": 10,
        "title": "updated",
        "body": "b",
        "state": body.get("state").and_then(Value::as_str).unwrap_or("open"),
        "labels": [],
        "created_at": 1000,
        "updated_at": 1005
    }))
}

fn sample_pr_json() -> Value {
    json!({
        "repo": "demo",
        "number": 4,
        "issue": 10,
        "head_branch": "staging",
        "base_branch": "main",
        "title": "release: promote staging to main",
        "body": "",
        "head_sha": "abc1234",
        "state": "open",
        "labels": [],
        "created_at": 1000,
        "updated_at": 1000
    })
}

fn mock_list_prs(include_open: bool) -> Json<Value> {
    if include_open {
        Json(json!([sample_pr_json()]))
    } else {
        Json(json!([]))
    }
}

async fn mock_get_pr() -> Json<Value> {
    Json(sample_pr_json())
}

async fn mock_pr_comments() -> Json<Value> {
    Json(json!([{
        "id": 2,
        "repo": "demo",
        "number": 4,
        "author": "bob",
        "body": "ship it",
        "created_at": 1002
    }]))
}

async fn mock_pr_diff() -> Json<Value> {
    Json(json!({
        "diff": "diff --git a/src/lib.rs b/src/lib.rs\n--- a/src/lib.rs\n+++ b/src/lib.rs\n@@ -1 +1 @@\n-old\n+new\n"
    }))
}

async fn mock_patch_pr(Json(patch): Json<Value>) -> Json<Value> {
    let mut pr = sample_pr_json();
    if let Some(fields) = pr.as_object_mut() {
        for (field, marker) in [("title", "server title"), ("body", "server body")] {
            let value = patch.get(field).cloned().unwrap_or_else(|| json!(marker));
            fields.insert(field.to_owned(), value);
        }
    }
    Json(pr)
}

async fn mock_create_pr() -> Json<Value> {
    Json(sample_pr_json())
}

fn mock_merge_pr(counter: &AtomicUsize, body: &Value) -> Json<Value> {
    if body.get("allow_main").and_then(Value::as_bool) == Some(true) {
        counter.fetch_add(1, Ordering::SeqCst);
    }
    Json(json!({
        "repo": "demo",
        "number": 4,
        "head_branch": "staging",
        "base_branch": "main",
        "title": "release: promote staging to main",
        "body": "",
        "head_sha": "abc1234",
        "state": "merged",
        "labels": [],
        "merge_sha": "def5678",
        "created_at": 1000,
        "updated_at": 1010,
        "merged_at": 1010
    }))
}

fn mock_repo_search(
    calls: &AtomicUsize,
    tx: &mpsc::UnboundedSender<String>,
    params: &HashMap<String, String>,
) -> Json<Value> {
    let q = params.get("q").cloned().unwrap_or_default();
    calls.fetch_add(1, Ordering::SeqCst);
    tx.send(q.clone()).ok();
    Json(json!({
        "repo": "demo",
        "ref": "main",
        "commit": "abc1234",
        "query": q,
        "files": [{"repo": "demo", "path": "src/lib.rs"}],
        "matches": [],
        "truncated": false
    }))
}

fn mock_global_search(
    calls: &AtomicUsize,
    tx: &mpsc::UnboundedSender<String>,
    params: &HashMap<String, String>,
) -> Json<Value> {
    let q = params.get("q").cloned().unwrap_or_default();
    calls.fetch_add(1, Ordering::SeqCst);
    tx.send(q.clone()).ok();
    Json(json!({
        "query": q,
        "files": [{"repo": "demo", "path": "src/lib.rs"}],
        "matches": [],
        "truncated": false,
        "repos_searched": 1,
        "repos_failed": []
    }))
}

pub(super) struct MockServer {
    rt: tokio::runtime::Runtime,
    pub(super) addr: std::net::SocketAddr,
    merge_calls: Arc<AtomicUsize>,
    search_calls: Arc<AtomicUsize>,
    search_rx: mpsc::UnboundedReceiver<String>,
}

pub(super) fn spawn_mock_server(list_features: bool, open_prs_in_list: bool) -> Option<MockServer> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .ok()?;
    let merge_calls = Arc::new(AtomicUsize::new(0));
    let search_calls = Arc::new(AtomicUsize::new(0));
    let (search_tx, search_rx) = mpsc::unbounded_channel();
    let router = build_mock_router(MockHarness {
        merge_calls: Arc::clone(&merge_calls),
        search_calls: Arc::clone(&search_calls),
        search_tx,
        list_features,
        open_prs_in_list,
    });
    let addr = rt.block_on(async {
        let listener = TcpListener::bind("127.0.0.1:0").await.ok()?;
        let addr = listener.local_addr().ok()?;
        tokio::spawn(async move {
            drop(axum::serve(listener, router).await);
        });
        Some(addr)
    })?;
    Some(MockServer {
        rt,
        addr,
        merge_calls,
        search_calls,
        search_rx,
    })
}

#[test]
fn backend_bootstrap_mutations_and_promote_against_mock_server() -> Result<(), &'static str> {
    let server = spawn_mock_server(true, false).ok_or("mock server failed to start")?;
    let backend = DesktopBackend::connect(ClientConfig::new(format!("http://{}", server.addr)))
        .map_err(|_| "backend failed to connect")?;

    let created = backend.block_on(backend.create_issue(
        "demo",
        &CreateIssueRequest {
            title: "desktop parity".into(),
            body: "works".into(),
            labels: vec!["ui".into()],
        },
    ));
    assert_eq!(created.as_ref().map(|i| i.number).ok(), Some(10));

    let closed = backend.block_on(backend.update_issue(
        "demo",
        10,
        &UpdateIssueRequest {
            state: Some("closed".into()),
            ..UpdateIssueRequest::default()
        },
    ));
    assert_eq!(
        closed.as_ref().map(|i| i.state.as_str()).ok(),
        Some("closed")
    );

    assert!(MergeConfirmation::build("main", "wrong", None).is_err());
    let confirmed = MergeConfirmation::build("main", "main", Some("tester".into()))
        .map_err(|_| "valid confirmation must succeed")?;
    let commits = vec![CommitSummary {
        sha: "abc1234567".into(),
        short_sha: "abc1234".into(),
        parents: Vec::new(),
        author_name: "dev".into(),
        author_email: "dev@local".into(),
        author_time: 1000,
        committer_name: "dev".into(),
        committer_email: "dev@local".into(),
        committer_time: 1000,
        summary: "feat: native desktop".into(),
        body: String::new(),
    }];
    let promoted =
        backend.block_on(backend.promote("demo", &confirmed, &commits, &PromotionPair::default()));
    assert_eq!(
        promoted.as_ref().map(|p| p.state.as_str()).ok(),
        Some("merged")
    );
    assert_eq!(server.merge_calls.load(Ordering::SeqCst), 1);

    drop(backend);
    drop(server);
    Ok(())
}

#[test]
fn push_after_opening_the_merge_sheet_stops_the_merge_until_it_is_reloaded()
-> Result<(), &'static str> {
    let server = spawn_mock_server(true, true).ok_or("mock server failed to start")?;
    let backend = DesktopBackend::connect(ClientConfig::new(format!("http://{}", server.addr)))
        .map_err(|_| "backend failed to connect")?;
    let confirmed = MergeConfirmation::build("main", "main", None).map_err(|_| "confirmation")?;
    let mut ui = UiState::new(Prefs::default(), LaunchOverrides::default());
    let submit = |ui: &mut UiState| {
        let shown = ui.merge.as_ref().map_or("", |m| m.head_sha.as_str());
        let result = backend.block_on(backend.merge_pr("demo", 4, shown, &confirmed));
        ui.finish_merge(result);
    };

    ui.open_merge_sheet("0ld0000".into());
    ui.typed_confirm = "main".into();
    submit(&mut ui);
    assert_eq!(server.merge_calls.load(Ordering::SeqCst), 0);
    assert_eq!(ui.sheet, Some(ActiveSheet::Merge));
    assert!(ui.merge.as_ref().is_some_and(|m| m.head_moved));
    let message = ui.error.as_ref().map_or("", |e| e.message.as_str());
    assert!(message.contains("New commits were pushed"), "{message}");
    ui.request_dismiss();
    assert_eq!((ui.sheet, ui.merge.as_ref()), (None, None));

    ui.open_merge_sheet("abc1234".into());
    submit(&mut ui);
    assert_eq!(server.merge_calls.load(Ordering::SeqCst), 1);
    assert!(ui.sheet.is_none() && ui.error.is_none());
    Ok(())
}

#[test]
fn ordinary_merge_failure_keeps_the_sheet_and_the_typed_confirmation() {
    let mut ui = UiState::new(Prefs::default(), LaunchOverrides::default());
    ui.open_merge_sheet("abc1234".into());
    ui.typed_confirm = "main".into();
    ui.finish_merge(Err(ClientError::InvalidInput {
        message: "busy".into(),
    }));
    assert_eq!(ui.typed_confirm, "main");
    assert!(ui.merge.as_ref().is_some_and(|m| !m.head_moved));
}

fn browse_test_routes() -> Vec<Route> {
    vec![
        Route::Events,
        Route::Tree {
            repo: "demo".into(),
            rest: None,
        },
        Route::Blob {
            repo: "demo".into(),
            rest: "main/src/lib.rs".into(),
            line: None,
        },
        Route::Commits {
            repo: "demo".into(),
            git_ref: None,
            skip: 0,
        },
        Route::Commit {
            repo: "demo".into(),
            sha: "abc1234567".into(),
        },
        Route::Compare {
            repo: "demo".into(),
            base: "main".into(),
            head: "staging".into(),
            three_dot: true,
        },
        Route::Branches {
            repo: "demo".into(),
        },
    ]
}

fn tracker_and_meta_test_routes() -> Vec<Route> {
    vec![
        Route::Prs {
            repo: "demo".into(),
            all: false,
        },
        Route::PrDetail {
            repo: "demo".into(),
            number: 4,
            tab: PrTab::Conversation,
            target_comment: None,
        },
        Route::PrDetail {
            repo: "demo".into(),
            number: 4,
            tab: PrTab::Files,
            target_comment: None,
        },
        Route::PrDetail {
            repo: "demo".into(),
            number: 4,
            tab: PrTab::Checks,
            target_comment: None,
        },
        Route::Issues {
            repo: "demo".into(),
            all: false,
        },
        Route::IssueNew {
            repo: "demo".into(),
        },
        Route::IssueDetail {
            repo: "demo".into(),
            number: 10,
        },
        Route::Search {
            repo: Some("demo".into()),
            query: "main".into(),
        },
        Route::Search {
            repo: None,
            query: "main".into(),
        },
        Route::Search {
            repo: None,
            query: "   ".into(),
        },
        Route::Stats {
            repo: "demo".into(),
            git_ref: None,
        },
        Route::Settings {
            repo: "demo".into(),
        },
    ]
}

fn all_test_routes() -> Vec<Route> {
    let mut routes = browse_test_routes();
    routes.extend(tracker_and_meta_test_routes());
    routes
}

fn assert_global_and_search_loaded(s: &anvil_client::AppState) {
    assert!(s.repos.data.is_some());
    for limit in [200, 100] {
        let key = EventsKey { repo: None, limit };
        assert!(s.events.get(&key).and_then(|e| e.data.as_ref()).is_some());
    }
    for repo in [Some("demo".to_owned()), None] {
        let key = SearchKey {
            repo,
            query: "main".into(),
            git_ref: None,
            limit: None,
        };
        assert!(s.searches.get(&key).and_then(|e| e.data.as_ref()).is_some());
    }
}

#[test]
fn stats_route_uses_repo_default_and_honors_explicit_refs() -> Result<(), serde_json::Error> {
    use super::controller::stats_ref;
    let mut state = anvil_client::AppState::default();
    assert_eq!(stats_ref(&state, "sample", None), None);
    state.repos.data = Some(serde_json::from_value(json!([{
        "name":"sample", "default_branch":"staging", "path":"sample.git",
        "branches":["main","staging"], "open_issues":0, "open_prs":0
    }]))?);
    assert_eq!(stats_ref(&state, "sample", None), Some("staging"));
    assert_eq!(stats_ref(&state, "sample", Some("")), Some("staging"));
    assert_eq!(stats_ref(&state, "sample", Some("main")), Some("main"));
    assert_eq!(stats_ref(&state, "unloaded", None), None);
    Ok(())
}

fn assert_repo_slices_loaded(s: &anvil_client::AppState) -> Result<(), &'static str> {
    let r = s
        .repo("demo")
        .ok_or("demo repo state should be populated")?;
    assert!(r.trees.get("main").and_then(|t| t.data.as_ref()).is_some());
    assert!(
        r.blobs
            .get("main/src/lib.rs")
            .and_then(|b| b.data.as_ref())
            .is_some()
    );
    let log_key = CommitLogKey {
        git_ref: "main".into(),
        skip: 0,
        limit: 50,
    };
    assert!(
        r.commits
            .get(&log_key)
            .and_then(|c| c.data.as_ref())
            .is_some()
    );
    assert!(
        r.commit_details
            .get("abc1234567")
            .and_then(|c| c.data.as_ref())
            .is_some()
    );
    assert!(
        r.compares
            .get("main...staging")
            .and_then(|c| c.data.as_ref())
            .is_some()
    );
    assert!(r.branches.data.is_some());
    assert!(r.prs.open.data.is_some());
    assert!(
        r.checks
            .get("abc1234")
            .and_then(|c| c.data.as_ref())
            .is_some()
    );
    let pr = r
        .pr_details
        .get(&4)
        .ok_or("PR #4 detail should be populated")?;
    assert!(pr.pr.data.is_some() && pr.comments.data.is_some() && pr.diff_raw.data.is_some());
    assert!(r.issues.open.data.is_some());
    let issue = r
        .issue_details
        .get(&10)
        .ok_or("issue #10 detail should be populated")?;
    assert!(issue.issue.data.is_some() && issue.comments.data.is_some());
    assert!(
        r.stats
            .get("main")
            .and_then(|st| st.data.as_ref())
            .is_some()
    );
    assert!(r.protection.data.is_some());
    Ok(())
}

#[test]
fn backend_route_fetching_covers_all_routes() -> Result<(), &'static str> {
    let server = spawn_mock_server(true, true).ok_or("mock server failed to start")?;
    let backend = DesktopBackend::connect(ClientConfig::new(format!("http://{}", server.addr)))
        .map_err(|_| "backend failed to connect")?;

    backend.block_on(async {
        backend.bootstrap_route(&Route::Repos).await;
        for route in all_test_routes() {
            backend.fetch_route_now(&route).await;
        }
    });

    backend.read_state(|s| {
        assert_global_and_search_loaded(s);
        assert_repo_slices_loaded(s)
    })?;

    drop(backend);
    drop(server);
    Ok(())
}

fn assert_reconnect_loads_route(
    backend: &DesktopBackend,
    events: &mut mpsc::UnboundedReceiver<BackendEvent>,
    addr: std::net::SocketAddr,
    route: &Route,
) -> Result<(), &'static str> {
    assert!(
        backend
            .reconnect(ClientConfig::new(format!("http://{addr}")))
            .is_ok()
    );
    backend.bootstrap(route);
    let ready = backend.block_on(async {
        tokio::time::timeout(Duration::from_secs(5), async {
            while let Some(ev) = events.recv().await {
                if ev == BackendEvent::CapabilitiesReady {
                    return true;
                }
            }
            false
        })
        .await
        .unwrap_or(false)
    });
    assert!(ready, "bootstrap must emit CapabilitiesReady for {route:?}");
    backend.read_state(|s| {
        assert!(s.capabilities.supports_browse());
        assert!(s.capabilities.supports_stats());
        assert!(s.capabilities.supports_protection());
        let r = s
            .repo("demo")
            .ok_or("repo state should exist after reconnect bootstrap")?;
        match route {
            Route::Tree { .. } => {
                assert!(r.trees.get("main").and_then(|t| t.data.as_ref()).is_some());
            }
            Route::Stats { repo, git_ref } => {
                assert!(
                    super::controller::stats_slot(s, repo, git_ref.as_deref())
                        .and_then(|slot| slot.data.as_ref())
                        .is_some()
                );
            }
            Route::Settings { .. } => assert!(r.protection.data.is_some()),
            _ => {}
        }
        Ok(())
    })
}

#[test]
fn backend_reconnect_keeps_known_support_only_for_the_same_server() -> Result<(), &'static str> {
    let server = spawn_mock_server(false, true).ok_or("mock server failed to start")?;
    let config = ClientConfig::new(format!("http://{}", server.addr));
    let backend = DesktopBackend::connect(config.clone()).map_err(|_| "backend failed")?;
    let mut events = backend
        .take_event_receiver()
        .ok_or("event receiver should be available")?;
    backend.block_on(backend.bootstrap_route(&Route::Repos));
    assert!(backend.read_state(|s| s.capabilities.supports_browse()));
    let announced = backend.block_on(async {
        tokio::time::timeout(Duration::from_secs(5), async {
            while let Some(ev) = events.recv().await {
                if ev == BackendEvent::CapabilitiesChanged {
                    return true;
                }
            }
            false
        })
        .await
        .unwrap_or(false)
    });
    assert!(announced);

    backend.reconnect(config).map_err(|_| "reconnect failed")?;
    assert!(backend.read_state(|s| s.capabilities.supports_browse()));

    backend
        .reconnect(ClientConfig::new("http://127.0.0.1:9"))
        .map_err(|_| "reconnect failed")?;
    assert!(!backend.read_state(|s| s.capabilities.supports_browse()));
    Ok(())
}

#[test]
fn backend_reconnect_repopulates_capability_gated_routes() -> Result<(), &'static str> {
    let modern = spawn_mock_server(true, true).ok_or("modern mock server failed to start")?;
    let legacy = spawn_mock_server(false, true).ok_or("legacy mock server failed to start")?;
    let backend = DesktopBackend::connect(ClientConfig::new(format!("http://{}", modern.addr)))
        .map_err(|_| "backend failed to connect")?;
    let mut events = backend
        .take_event_receiver()
        .ok_or("event receiver should be available")?;

    for route in [
        Route::Tree {
            repo: "demo".into(),
            rest: None,
        },
        Route::Stats {
            repo: "demo".into(),
            git_ref: None,
        },
        Route::Settings {
            repo: "demo".into(),
        },
    ] {
        assert_reconnect_loads_route(&backend, &mut events, modern.addr, &route)?;
    }

    assert_reconnect_loads_route(
        &backend,
        &mut events,
        legacy.addr,
        &Route::Tree {
            repo: "demo".into(),
            rest: None,
        },
    )?;

    drop(backend);
    drop(legacy);
    drop(modern);
    Ok(())
}

#[test]
fn backend_search_debounce_coalesces_rapid_keystrokes() -> Result<(), &'static str> {
    let mut server = spawn_mock_server(true, true).ok_or("mock server failed to start")?;
    let backend = DesktopBackend::connect(ClientConfig::new(format!("http://{}", server.addr)))
        .map_err(|_| "backend failed to connect")?;

    let delay = Duration::from_millis(40);
    for partial in ["h", "he", "hel", "hell", "hello"] {
        backend.schedule_search_after(Some("demo".into()), partial, delay);
    }

    let first_query = server.rt.block_on(async {
        tokio::time::timeout(Duration::from_secs(5), server.search_rx.recv())
            .await
            .ok()
            .flatten()
    });
    assert_eq!(first_query.as_deref(), Some("hello"));
    assert_eq!(server.search_calls.load(Ordering::SeqCst), 1);

    backend.schedule_search_after(Some("demo".into()), "cancelled", delay);
    backend.schedule_search_after(Some("demo".into()), "   ", delay);
    backend.schedule_search_after(Some("demo".into()), "final", delay);
    let second_query = server.rt.block_on(async {
        tokio::time::timeout(Duration::from_secs(5), server.search_rx.recv())
            .await
            .ok()
            .flatten()
    });
    assert_eq!(second_query.as_deref(), Some("final"));
    assert_eq!(server.search_calls.load(Ordering::SeqCst), 2);

    drop(backend);
    drop(server);
    Ok(())
}

#[test]
fn gpui_launch_detaches_open_window_and_activates_app() {
    let ui_src = include_str!("../ui/mod.rs");
    let compact: String = ui_src.chars().filter(|c| !c.is_whitespace()).collect();

    assert!(
        !compact.contains("drop(cx.open_window"),
        "dropping cx.open_window(...) cancels the GPUI 0.3 Task before the window opens"
    );
    assert!(
        ui_src.contains("cx.open_window("),
        "launch() must open the main GPUI window"
    );
    assert!(
        ui_src.contains(".detach_and_log_err(cx)"),
        "cx.open_window(...) Task must be detached with .detach_and_log_err(cx)"
    );
    assert!(
        ui_src.contains("cx.activate(true)"),
        "launch() must foreground the macOS app with cx.activate(true)"
    );
    assert!(
        ui_src.contains("TitlebarOptions") && ui_src.contains("Some(\"Anvil\".into())"),
        "WindowOptions must set the initial Anvil titlebar"
    );
    assert!(
        ui_src.contains("cx.on_window_closed(")
            && ui_src.contains("cx.windows().is_empty()")
            && ui_src.contains("cx.quit()"),
        "launch() must quit cleanly when the last window closes"
    );
}

fn extract_fn_body<'a>(src: &'a str, marker: &str) -> Option<&'a str> {
    let start = src.find(marker)?;
    let tail = &src[start..];
    let open_rel = tail.find('{')?;
    let mut depth = 0usize;
    let mut end_rel = tail.len();
    for (idx, ch) in tail[open_rel..].char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    end_rel = open_rel + idx + 1;
                    break;
                }
            }
            _ => {}
        }
    }
    Some(&tail[..end_rel])
}

const DESKTOP_MONO_TARGETS: &[(&str, &str, &str)] = &[
    (
        "code.rs",
        include_str!("../ui/code.rs"),
        "fn render_blob_code_lines(",
    ),
    (
        "code.rs",
        include_str!("../ui/code.rs"),
        "fn render_tree_header(",
    ),
    (
        "code.rs",
        include_str!("../ui/code.rs"),
        "fn render_tree_entries(",
    ),
    (
        "diffview.rs",
        include_str!("../ui/diffview.rs"),
        "fn render_hunk(",
    ),
    (
        "diffview.rs",
        include_str!("../ui/diffview.rs"),
        "fn render_unified_line(",
    ),
    (
        "diffview.rs",
        include_str!("../ui/diffview.rs"),
        "fn render_split_row(",
    ),
    (
        "markdown.rs",
        include_str!("../ui/markdown.rs"),
        "fn render_code_block(",
    ),
    (
        "commits.rs",
        include_str!("../ui/commits.rs"),
        "fn render_commit(",
    ),
    (
        "commits.rs",
        include_str!("../ui/commits.rs"),
        "fn render_commit_meta(",
    ),
    (
        "commits.rs",
        include_str!("../ui/commits.rs"),
        "fn render_commit_rows(",
    ),
    (
        "commits.rs",
        include_str!("../ui/commits.rs"),
        "fn render_branch_row(",
    ),
    (
        "meta.rs",
        include_str!("../ui/meta.rs"),
        "fn render_line_match(",
    ),
    (
        "meta.rs",
        include_str!("../ui/meta.rs"),
        "fn render_stats_header(",
    ),
    (
        "meta.rs",
        include_str!("../ui/meta.rs"),
        "fn render_mirror_card(",
    ),
    (
        "prs.rs",
        include_str!("../ui/prs.rs"),
        "fn render_closed_merge_box(",
    ),
    ("prs.rs", include_str!("../ui/prs.rs"), "fn rail_link_kv("),
    (
        "prs.rs",
        include_str!("../ui/prs.rs"),
        "fn render_pr_checks(",
    ),
    (
        "sheets.rs",
        include_str!("../ui/sheets.rs"),
        "fn render_help_sheet(",
    ),
    (
        "sheets.rs",
        include_str!("../ui/sheets.rs"),
        "fn render_promote_progress(",
    ),
    (
        "repos.rs",
        include_str!("../ui/repos.rs"),
        "fn render_event_summary(",
    ),
    (
        "prs.rs",
        include_str!("../ui/prs.rs"),
        "fn render_pr_timeline(",
    ),
];

#[test]
fn desktop_typography_uses_system_sans_root_and_mono_for_code_views() {
    let style_src = include_str!("../ui/style.rs");
    assert!(
        style_src.contains("const UI_FONT: &str = \".SystemUIFont\";"),
        "desktop style must define UI_FONT using GPUI's macOS system sans font"
    );
    assert!(
        style_src.contains("const MONO_FONT: &str = \"SF Mono\";"),
        "desktop style must define MONO_FONT for code/diff/SHA/search views"
    );

    let root_render = extract_fn_body(include_str!("../ui/mod.rs"), "fn render(");
    assert!(
        root_render
            .is_some_and(|b| b.contains(".font_family(UI_FONT)") && !b.contains("MONO_FONT")),
        "desktop root view must apply system sans UI_FONT and not MONO_FONT"
    );

    for (name, src) in [
        ("shell.rs", include_str!("../ui/shell.rs")),
        ("issues.rs", include_str!("../ui/issues.rs")),
        ("input.rs", include_str!("../ui/input.rs")),
    ] {
        assert!(
            !src.contains("MONO_FONT"),
            "ordinary UI chrome module {name} must inherit UI_FONT and not use MONO_FONT"
        );
    }
    let repos_src = include_str!("../ui/repos.rs");
    for fn_sig in ["fn render_repos(", "fn render_repo_row("] {
        assert!(
            extract_fn_body(repos_src, fn_sig).is_some_and(|b| !b.contains("MONO_FONT")),
            "repos.rs `{fn_sig}` must stay in system sans UI_FONT"
        );
    }

    for (file, src, fn_sig) in DESKTOP_MONO_TARGETS {
        assert!(
            extract_fn_body(src, fn_sig).is_some_and(|b| b.contains(".font_family(MONO_FONT)")),
            "{file} `{fn_sig}` must apply .font_family(MONO_FONT)"
        );
    }

    let diff_src = include_str!("../ui/diffview.rs");
    for fn_sig in ["fn render_file_header(", "fn render_inline_thread("] {
        assert!(
            extract_fn_body(diff_src, fn_sig).is_some_and(|b| !b.contains("MONO_FONT")),
            "diffview.rs `{fn_sig}` must stay in system sans UI_FONT"
        );
    }
}
