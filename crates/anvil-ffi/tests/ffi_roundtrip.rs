use std::convert::Infallible;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anvil_ffi::helpers::{
    anchor_of_diff_line, build_split_rows, classify_check, group_pr_inline_comments,
    is_protected_merge_base, next_scheme_choice, normalize_scheme_choice, parse_mirror_leak_hits,
    parse_protection_list, parse_unified_diff, promotion_pair_for_compare, scheme_display_name,
    sort_check_runs, summarize_check_runs, validate_pr_edit,
};
use anvil_ffi::models::{
    FfiCheckClass, FfiCheckRun, FfiDiffSide, FfiIssueComment, FfiLineAnchor, FfiMoved,
    FfiPromotionStep,
};
use anvil_ffi::{
    AnvilEventListener, AnvilFfiClient, FfiAppSnapshot, FfiConnectionState, FfiError,
    FfiLiveRefresh, FfiStreamUpdate, PromoteListener, StateObserver, ffi_version, saved_list_note,
};
use axum::response::sse::{Event, Sse};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::stream;
use serde_json::json;
use tokio::net::TcpListener;
use tokio::sync::{Notify, broadcast, mpsc};

struct TestObserver {
    snapshots: Mutex<Vec<FfiAppSnapshot>>,
    notify: Notify,
}

impl StateObserver for TestObserver {
    fn on_snapshot(&self, snapshot: FfiAppSnapshot) {
        self.snapshots.lock().unwrap().push(snapshot);
        self.notify.notify_waiters();
    }
}

struct TestStreamListener {
    states: mpsc::UnboundedSender<FfiConnectionState>,
    updates: mpsc::UnboundedSender<FfiStreamUpdate>,
    ends: mpsc::UnboundedSender<Option<FfiError>>,
}

impl AnvilEventListener for TestStreamListener {
    fn on_state_change(&self, state: FfiConnectionState) {
        let _ = self.states.send(state).ok();
    }

    fn on_update(&self, update: FfiStreamUpdate) {
        let _ = self.updates.send(update).ok();
    }

    fn on_end(&self, error: Option<FfiError>) {
        let _ = self.ends.send(error).ok();
    }
}

struct TestPromoteListener {
    steps: Mutex<Vec<FfiPromotionStep>>,
}

impl PromoteListener for TestPromoteListener {
    fn on_step(&self, step: FfiPromotionStep) {
        self.steps.lock().unwrap().push(step);
    }
}

fn mini_pr_json(state: &str, merge_sha: Option<&str>) -> serde_json::Value {
    json!({
        "repo": "demo", "number": 4, "issue": null,
        "head_branch": "staging", "base_branch": "main",
        "title": "release: promote staging to main", "body": "",
        "head_sha": "abc1234", "state": state, "labels": [],
        "merge_sha": merge_sha, "created_at": 1, "updated_at": 2,
        "merged_at": merge_sha.map(|_| 2)
    })
}

fn mini_sse_router(stream_tx: broadcast::Sender<String>) -> Router {
    Router::new().route(
        "/api/v1/stream",
        get(move || {
            let rx = stream_tx.subscribe();
            async move {
                let init = stream::once(async {
                    Ok::<Event, Infallible>(Event::default().event("update").data("init"))
                });
                let ticks = stream::unfold(rx, |mut rx| async move {
                    rx.recv().await.ok().map(|payload| {
                        (
                            Ok::<Event, Infallible>(Event::default().event("update").data(payload)),
                            rx,
                        )
                    })
                });
                Sse::new(futures_util::StreamExt::chain(init, ticks))
            }
        }),
    )
}

fn mini_extra_routes() -> Router {
    Router::new()
        .route(
            "/api/v1/repos/{repo}/prs/{n}",
            get(|| async { Json(mini_pr_json("open", None)) }),
        )
        .route(
            "/api/v1/events",
            get(
                |axum::extract::Query(q): axum::extract::Query<
                    std::collections::HashMap<String, String>,
                >| async move {
                    let seq = if q.contains_key("repo") { 99 } else { 42 };
                    let repo = q.get("repo").cloned().unwrap_or_else(|| "demo".into());
                    Json(json!([{
                        "seq": seq, "ts": 1, "repo": repo,
                        "kind": "pr.open", "actor": "ui", "data": {}
                    }]))
                },
            ),
        )
        .route(
            "/api/v1/repos/{repo}/compare/{*spec}",
            get(|| async {
                Json(json!({
                    "base": "main", "head": "staging", "base_sha": "000", "head_sha": "111",
                    "merge_base": "000", "three_dot": true, "ahead_by": 1, "behind_by": 0,
                    "commits": [], "files": [],
                    "stats": { "files_changed": 1, "additions": 1, "deletions": 1 },
                    "diff": "", "diff_truncated": false
                }))
            }),
        )
}

async fn start_mini_server() -> (
    String,
    broadcast::Sender<String>,
    tokio::task::JoinHandle<()>,
) {
    let (tx, _) = broadcast::channel::<String>(16);
    let app = mini_sse_router(tx.clone())
        .merge(mini_extra_routes())
        .route(
            "/api/v1/health",
            get(|| async {
                Json(json!({ "ok": true, "service": "anvil", "features": ["browse", "protection", "stats"] }))
            }),
        )
        .route(
            "/api/v1/repos",
            get(|| async {
                Json(json!([{
                    "name": "demo", "path": "/forge/demo.git", "default_branch": "staging",
                    "branches": ["main", "staging"], "open_issues": 1, "open_prs": 1
                }]))
            }),
        )
        .route(
            "/api/v1/repos/{repo}/prs",
            get(|| async { Json(json!([mini_pr_json("open", None)])) }),
        )
        .route(
            "/api/v1/repos/{repo}/prs/{n}/diff",
            get(|| async {
                Json(json!({ "diff": "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1 +1 @@\n-old\n+new\n" }))
            }),
        )
        .route(
            "/api/v1/repos/{repo}/prs/{n}/merge",
            post(|| async { Json(mini_pr_json("merged", Some("deadbeef"))) }),
        );

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await.ok();
    });
    (format!("http://{addr}"), tx, task)
}

#[test]
fn exported_pure_helpers_roundtrip_cleanly() {
    assert_eq!(ffi_version(), env!("CARGO_PKG_VERSION"));
    assert!(is_protected_merge_base("main".into()));
    assert!(!is_protected_merge_base("staging".into()));
    assert!(promotion_pair_for_compare("main".into(), "staging".into()).is_some());
    assert!(promotion_pair_for_compare("staging".into(), "feat".into()).is_none());
    assert_eq!(classify_check("pass".into()), FfiCheckClass::Ok);
    assert_eq!(classify_check("running".into()), FfiCheckClass::Warn);
    assert_eq!(classify_check("failed".into()), FfiCheckClass::Bad);
    assert_eq!(
        parse_protection_list("main, staging\nmain".into()),
        vec!["main", "staging"]
    );
    assert_eq!(
        parse_mirror_leak_hits("potential secret leak detected: .env; key.pem".into()),
        Some(vec![".env".into(), "key.pem".into()])
    );
    assert_eq!(normalize_scheme_choice("github-dark".into()), "clean-dark");
    assert_eq!(normalize_scheme_choice("paper".into()), "clean-light");
    assert_eq!(normalize_scheme_choice("auto".into()), "auto");
    assert_eq!(next_scheme_choice("auto".into()), "clean-light");
    assert_eq!(next_scheme_choice("paper".into()), "clean-dark");
    assert_eq!(next_scheme_choice("github-dark".into()), "auto");
    assert_eq!(scheme_display_name("auto".into()), "System");
    assert_eq!(scheme_display_name("paper".into()), "Light");
    assert_eq!(scheme_display_name("github-dark".into()), "Dark");
}

#[test]
fn exported_pr_edit_validation_keeps_only_changed_fields() {
    let edit = |title: &str, body: &str| {
        validate_pr_edit("Fix".into(), "body".into(), title.into(), body.into())
    };
    let unchanged = edit("  Fix ", "body");
    assert_eq!(
        (unchanged.title, unchanged.body, unchanged.error),
        (None, None, None)
    );
    let renamed = edit(" Fix cache ", "body");
    assert_eq!(renamed.title.as_deref(), Some("Fix cache"));
    assert_eq!(renamed.body, None);
    let blank = edit("   ", "new");
    assert_eq!(blank.error.as_deref(), Some("Enter a PR title"));
    assert_eq!((blank.title, blank.body), (None, None));
}

#[test]
fn exported_diff_and_check_helpers_roundtrip_cleanly() {
    let files = parse_unified_diff(
        "diff --git a/x.rs b/x.rs\n--- a/x.rs\n+++ b/x.rs\n@@ -1 +1 @@\n-old\n+new\n".into(),
    );
    assert_eq!(files.len(), 1);
    let hunk = files.first().unwrap().hunks.first().unwrap().clone();
    assert_eq!(build_split_rows(hunk.clone()).len(), 1);
    let add_line = hunk.lines.get(1).unwrap().clone();
    assert_eq!(
        anchor_of_diff_line("x.rs".into(), add_line),
        Some(FfiLineAnchor {
            file_path: "x.rs".into(),
            line: 1,
            side: FfiDiffSide::New,
        })
    );

    let grouped = group_pr_inline_comments(vec![FfiIssueComment {
        id: 1,
        repo: "demo".into(),
        number: 4,
        author: "ui".into(),
        body: "hi".into(),
        created_at: 10,
        file_path: Some("x.rs".into()),
        line: Some(1),
        side: Some("new".into()),
    }]);
    assert_eq!(grouped.len(), 1);

    let runs = vec![
        FfiCheckRun {
            repo: "demo".into(),
            sha: "abc".into(),
            name: "b".into(),
            state: "pass".into(),
            summary: String::new(),
            updated_at: 1,
        },
        FfiCheckRun {
            repo: "demo".into(),
            sha: "abc".into(),
            name: "a".into(),
            state: "fail".into(),
            summary: String::new(),
            updated_at: 1,
        },
    ];
    let sum = summarize_check_runs(runs.clone());
    assert_eq!((sum.ok, sum.bad, sum.total), (1, 1, 2));
    assert_eq!(
        sort_check_runs(runs).first().map(|r| r.name.as_str()),
        Some("a")
    );
}

async fn assert_ffi_stream_receives_init_and_tick(
    client: &AnvilFfiClient,
    tick_tx: &broadcast::Sender<String>,
) {
    let (state_tx, mut state_rx) = mpsc::unbounded_channel();
    let (upd_tx, mut upd_rx) = mpsc::unbounded_channel();
    let (end_tx, _end_rx) = mpsc::unbounded_channel();
    let listener = Arc::new(TestStreamListener {
        states: state_tx,
        updates: upd_tx,
        ends: end_tx,
    });
    let stream_sub = client.start_stream(listener).unwrap();

    assert_eq!(
        tokio::time::timeout(Duration::from_secs(3), upd_rx.recv())
            .await
            .unwrap(),
        Some(FfiStreamUpdate::Init)
    );
    let _ = tick_tx.send("tick".into()).ok();
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(3), upd_rx.recv())
            .await
            .unwrap(),
        Some(FfiStreamUpdate::Tick)
    );
    assert_eq!(client.snapshot().stream_ticks, 1);

    stream_sub.cancel();
    let mut saw_live = false;
    while let Ok(s) = state_rx.try_recv() {
        if s == FfiConnectionState::Live {
            saw_live = true;
        }
    }
    assert!(saw_live);
}

#[tokio::test]
async fn ffi_client_async_actions_observer_sse_and_promote_work_end_to_end() {
    let (url, tick_tx, server_task) = start_mini_server().await;
    assert!(matches!(
        AnvilFfiClient::new("not-a-url".into(), "ui".into(), None),
        Err(FfiError::BadUrl { .. })
    ));

    let client = AnvilFfiClient::new(url, "ios-app".into(), None).unwrap();
    assert_eq!(client.actor(), "ios-app");

    let observer = Arc::new(TestObserver {
        snapshots: Mutex::new(Vec::new()),
        notify: Notify::new(),
    });
    let observer_ref = Arc::clone(&observer);
    let observer_dyn: Arc<dyn StateObserver> = observer_ref;
    let obs_sub = client.subscribe_state(observer_dyn).unwrap();

    assert!(client.health().await.unwrap().ok);
    assert_eq!(client.list_repos().await.unwrap().len(), 1);
    let caps = client.detect_capabilities().await.unwrap();
    assert!(caps.supports_browse && caps.supports_protection && caps.supports_stats);

    let diff = client.get_pr_diff("demo".into(), 4).await.unwrap();
    assert_eq!((diff.total_additions, diff.total_deletions), (1, 1));
    assert_eq!(diff.files.len(), 1);

    let promo_listener = Arc::new(TestPromoteListener {
        steps: Mutex::new(Vec::new()),
    });
    let promo_ref = Arc::clone(&promo_listener);
    let promo_dyn: Arc<dyn PromoteListener> = promo_ref;
    let merged = client
        .promote(
            "demo".into(),
            "main".into(),
            "staging".into(),
            "main".into(),
            Some(promo_dyn),
        )
        .await
        .unwrap();
    assert_eq!(merged.state, "merged");
    assert_eq!(
        *promo_listener.steps.lock().unwrap(),
        vec![
            FfiPromotionStep::Find,
            FfiPromotionStep::Merge { pr_number: 4 },
            FfiPromotionStep::Done {
                pr_number: 4,
                merge_sha: Some("deadbeef".into()),
            },
        ]
    );

    assert_ffi_stream_receives_init_and_tick(&client, &tick_tx).await;
    obs_sub.cancel();
    assert!(!observer.snapshots.lock().unwrap().is_empty());
    server_task.abort();
}

#[tokio::test]
async fn ffi_update_pr_refuses_a_blank_title_in_the_shared_client() {
    let (url, _tick_tx, server_task) = start_mini_server().await;
    let client = AnvilFfiClient::new(url, "ios-app".into(), None).unwrap();
    let blank = client
        .update_pr("demo".into(), 4, Some("   ".into()), None)
        .await
        .unwrap_err();
    assert!(
        matches!(blank, FfiError::InvalidInput { ref message } if message == "Enter a PR title")
    );
    server_task.abort();
}

#[tokio::test]
async fn ffi_merge_pr_verifies_base_branch_and_events_keep_global_snapshot_isolated() {
    let (url, _tick_tx, server_task) = start_mini_server().await;
    let client = AnvilFfiClient::new(url, "ios-app".into(), None).unwrap();

    let mismatch = client
        .merge_pr(
            "demo".into(),
            4,
            "staging".into(),
            "abc1234".into(),
            String::new(),
        )
        .await
        .unwrap_err();
    assert!(matches!(mismatch, FfiError::InvalidInput { .. }));

    let global = client.list_events(None, 50).await.unwrap();
    assert_eq!(global.first().map(|e| e.seq), Some(42));
    assert_eq!(client.snapshot().events.first().map(|e| e.seq), Some(42));

    let scoped = client.list_events(Some("demo".into()), 25).await.unwrap();
    assert_eq!(scoped.first().map(|e| e.seq), Some(99));
    assert_eq!(client.snapshot().events.first().map(|e| e.seq), Some(42));

    server_task.abort();
}

#[tokio::test]
async fn ffi_merge_pr_stops_when_the_shown_head_is_no_longer_live() {
    let (url, _tick_tx, server_task) = start_mini_server().await;
    let client = AnvilFfiClient::new(url, "ios-app".into(), None).unwrap();
    let merge_typing = |typed: &str, head: &str| {
        client.merge_pr("demo".into(), 4, "main".into(), head.into(), typed.into())
    };

    let mistyped = merge_typing("wrong", "abc1234").await.unwrap_err();
    assert!(matches!(mistyped, FfiError::InvalidInput { .. }));
    let refused = merge_typing("main", "0ld0000").await.unwrap_err();
    assert!(
        matches!(refused, FfiError::HeadChanged { ref message } if message.contains("nothing was merged"))
    );
    let merged = merge_typing("main", "abc1234").await.unwrap();
    assert_eq!(merged.state, "merged");
    server_task.abort();
}

#[tokio::test]
async fn ffi_promote_propagates_compare_error_and_cancel_releases_observer() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use axum::http::StatusCode;

    let pr_creates = Arc::new(AtomicUsize::new(0));
    let creates_ref = Arc::clone(&pr_creates);
    let app = Router::new()
        .route(
            "/api/v1/repos/{repo}/prs",
            get(|| async { Json(json!([])) }).post(move || {
                let c = Arc::clone(&creates_ref);
                async move {
                    c.fetch_add(1, Ordering::SeqCst);
                    Json(mini_pr_json("open", None))
                }
            }),
        )
        .route(
            "/api/v1/repos/{repo}/compare/{*spec}",
            get(|| async {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({ "error": "compare failed" })),
                )
            }),
        );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server_task = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await.ok();
    });

    let client = AnvilFfiClient::new(format!("http://{addr}"), "ios-app".into(), None).unwrap();

    let err = client
        .promote(
            "demo".into(),
            "main".into(),
            "staging".into(),
            "main".into(),
            None,
        )
        .await
        .unwrap_err();
    assert!(matches!(err, FfiError::Http { status: 500, .. }));
    assert_eq!(pr_creates.load(Ordering::SeqCst), 0);

    let observer = Arc::new(TestObserver {
        snapshots: Mutex::new(Vec::new()),
        notify: Notify::new(),
    });
    let notified = observer.notify.notified();
    let observer_ref = Arc::clone(&observer);
    let observer_dyn: Arc<dyn StateObserver> = observer_ref;
    let sub = client.subscribe_state(observer_dyn).unwrap();
    tokio::time::timeout(Duration::from_secs(3), notified)
        .await
        .unwrap();
    assert!(Arc::strong_count(&observer) >= 2);
    sub.cancel();
    assert_eq!(Arc::strong_count(&observer), 1);
    drop(sub);

    server_task.abort();
}

#[tokio::test]
async fn ffi_saved_list_shows_until_the_same_server_answers() {
    let (url, _tx, server) = start_mini_server().await;
    let client = |url: &str| AnvilFfiClient::new(url.to_owned(), "ui".into(), None).unwrap();
    let first = client(&url);
    assert_eq!(first.save(), None);
    first.list_repos().await.unwrap();
    first.list_events(None, 200).await.unwrap();
    let saved = first.save().unwrap();

    let next = client(&url);
    assert!(next.restore(saved.clone()));
    let shown = next.snapshot();
    assert!(shown.repos_saved);
    assert_eq!(shown.repos.len(), 1);
    assert_eq!(shown.repo_activity.get("demo"), Some(&1));
    next.list_repos().await.unwrap();
    assert!(!next.snapshot().repos_saved);

    let other = client("http://127.0.0.1:1");
    assert!(!other.restore(saved));
    assert_eq!(other.snapshot().repos, []);
    assert_eq!(saved_list_note(), anvil_client::SAVED_LIST_NOTE);
    server.abort();
}

#[tokio::test]
async fn ffi_live_refresh_repeats_once_for_ticks_that_arrive_meanwhile() {
    let live = FfiLiveRefresh::new();
    assert!(live.request(FfiStreamUpdate::Tick));
    assert!(!live.request(FfiStreamUpdate::Tick));
    live.settle().await;
    assert!(!live.request(FfiStreamUpdate::Tick));
    assert!(live.finish());
    live.settle().await;
    assert!(!live.finish());
}

#[test]
fn ffi_live_refresh_skips_only_the_init_that_follows_the_first_load() {
    let init = |before: &[FfiConnectionState]| {
        let live = FfiLiveRefresh::new();
        for state in before {
            live.on_state(*state);
        }
        (
            live.request(FfiStreamUpdate::Init),
            live.request(FfiStreamUpdate::Init),
        )
    };
    let (connecting, up) = (FfiConnectionState::Reconnecting, FfiConnectionState::Live);
    assert_eq!(init(&[connecting, up]), (false, true));
    assert!(init(&[connecting, connecting, up]).0);
    assert!(init(&[FfiConnectionState::Offline, connecting, up]).0);
}

#[tokio::test]
async fn ffi_branch_check_without_an_answer_is_unknown() {
    let gone = AnvilFfiClient::new("http://127.0.0.1:1".to_owned(), "ui".into(), None).unwrap();
    let check = async |git_ref: &str, commit: &str| {
        gone.has_moved("demo".into(), git_ref.into(), commit.into())
            .await
    };
    assert_eq!(check("staging", "abcdef1").await, FfiMoved::Unknown);
    assert_eq!(check("abcdef1", "abcdef1").await, FfiMoved::No);
}
