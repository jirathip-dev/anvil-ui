use std::collections::BTreeSet;
use std::time::Duration;

use anvil_client::{
    AnvilClient, ClientConfig, ClientError, ConnectionState, CreateIssueRequest, CreatePrRequest,
    DiffSide, LineAnchor, MergeConfirmation, MirrorPushRequest, PromotionPair, PromotionStep,
    StreamUpdate, UpdateIssueRequest, UpdatePrRequest, UpdateProtectionRequest,
};
use axum::http::StatusCode;
use serde_json::json;
use tokio::sync::{mpsc, watch};

use crate::fake_server::{FakeServer, Recorded};

async fn assert_browse_and_search(client: &AnvilClient) {
    assert_eq!(client.list_branches("anvil-ui").await.unwrap().len(), 1);
    let tree = client
        .get_tree("anvil-ui", "drover/issue-25/crates")
        .await
        .unwrap();
    assert_eq!(tree.entries.len(), 1);
    let blob = client
        .get_blob("anvil-ui", "staging/src/lib.rs")
        .await
        .unwrap();
    assert_eq!(blob.content.as_deref(), Some("pub fn ok() {}"));
    let log = client
        .list_commits("anvil-ui", "staging", 0, 20)
        .await
        .unwrap();
    assert_eq!(log.commits.len(), 1);
    assert_eq!(
        client
            .get_commit("anvil-ui", "aaaaaaa")
            .await
            .unwrap()
            .stats
            .files_changed,
        1
    );
    assert!(
        client
            .compare("anvil-ui", "main", "staging", true)
            .await
            .unwrap()
            .three_dot
    );
    let repo_search = client
        .search_repo("anvil-ui", "ok", Some("staging"), Some(10))
        .await
        .unwrap();
    assert_eq!(repo_search.matches.len(), 1);
    assert_eq!(
        client
            .search_all("ok", Some(5))
            .await
            .unwrap()
            .repos_searched,
        1
    );
    assert_eq!(
        client
            .get_stats("anvil-ui", None)
            .await
            .unwrap()
            .stats
            .loc
            .prod_loc,
        500
    );
}

async fn assert_issue_endpoints(client: &AnvilClient) {
    assert_eq!(client.list_issues("anvil-ui", true).await.unwrap().len(), 1);
    assert_eq!(client.get_issue("anvil-ui", 25).await.unwrap().number, 25);
    let created = client
        .create_issue(
            "anvil-ui",
            &CreateIssueRequest {
                title: "new issue".into(),
                body: "desc".into(),
                labels: vec!["native".into()],
            },
        )
        .await
        .unwrap();
    assert_eq!(created.title, "new issue");
    let updated = client
        .update_issue(
            "anvil-ui",
            25,
            &UpdateIssueRequest {
                state: Some("closed".into()),
                ..UpdateIssueRequest::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(updated.state, "closed");
    let _ = client.list_issue_comments("anvil-ui", 25).await.unwrap();
    let comment = client
        .create_issue_comment("anvil-ui", 25, "lgtm")
        .await
        .unwrap();
    assert_eq!(comment.author, "native-app");
}

async fn assert_pr_endpoints(client: &AnvilClient) {
    let _ = client.list_prs("anvil-ui", true).await.unwrap();
    let _ = client.get_pr("anvil-ui", 10).await.unwrap();
    let new_pr = client
        .create_pr(
            "anvil-ui",
            &CreatePrRequest {
                issue: Some(25),
                head_branch: "drover/issue-25".into(),
                base_branch: "staging".into(),
                title: "wave 1".into(),
                body: String::new(),
            },
        )
        .await
        .unwrap();
    assert_eq!(new_pr.number, 30);
    let patched_pr = client
        .update_pr(
            "anvil-ui",
            10,
            &UpdatePrRequest {
                title: Some("renamed".into()),
                body: None,
            },
        )
        .await
        .unwrap();
    assert_eq!(patched_pr.title, "renamed");
    let (_, parsed_diff) = client.get_pr_diff_parsed("anvil-ui", 10).await.unwrap();
    assert_eq!(parsed_diff.len(), 1);
    let _ = client.list_pr_comments("anvil-ui", 10).await.unwrap();
    let inline = client
        .create_pr_comment(
            "anvil-ui",
            10,
            "nit",
            Some(&LineAnchor {
                file_path: "src/lib.rs".into(),
                line: 1,
                side: DiffSide::New,
            }),
        )
        .await
        .unwrap();
    assert_eq!(inline.file_path.as_deref(), Some("src/lib.rs"));
    let checks = client.list_checks("anvil-ui", "aaaaaaa").await.unwrap();
    assert_eq!(checks.len(), 1);
}

async fn assert_protection_and_mirror(client: &AnvilClient) {
    let prot = client.get_protection("anvil-ui").await.unwrap();
    assert!(prot.owner_token_set);
    let updated_prot = client
        .update_protection(
            "anvil-ui",
            &UpdateProtectionRequest {
                protected_branches: Some(vec!["main".into(), "staging".into()]),
                require_checks: Some(vec!["gatekeeper".into()]),
                reject_co_authored_by: Some(true),
            },
        )
        .await
        .unwrap();
    assert!(updated_prot.reject_co_authored_by);
    let mirror = client
        .mirror_push(
            "anvil-ui",
            &MirrorPushRequest {
                remote_url: "git@github.com:org/anvil-ui.git".into(),
                branch: "main".into(),
            },
        )
        .await
        .unwrap();
    assert_eq!(mirror.sha, "9999999");
}

#[tokio::test]
async fn exercises_full_rest_surface_and_sends_bearer_token_and_actor() {
    let server = FakeServer::start().await;
    let mut cfg = ClientConfig::new(&server.url);
    cfg.actor = "native-app".into();
    cfg.token = Some("secret-token".into());
    let client = AnvilClient::new(cfg).unwrap();

    let health = client.health().await.unwrap();
    assert!(health.ok && health.service == "anvil");
    let repos = client.list_repos().await.unwrap();
    assert_eq!(repos.first().map(|r| r.name.as_str()), Some("anvil-ui"));
    assert_eq!(
        client
            .list_events(Some("anvil-ui"), 25)
            .await
            .unwrap()
            .len(),
        1
    );

    assert_browse_and_search(&client).await;
    assert_issue_endpoints(&client).await;
    assert_pr_endpoints(&client).await;
    assert_protection_and_mirror(&client).await;

    let recorded = server.state.rec.lock().unwrap();
    assert!(
        recorded
            .auth_headers
            .iter()
            .all(|h| h.as_deref() == Some("Bearer secret-token"))
    );
    let mirror_req = recorded
        .requests
        .iter()
        .find(|(k, _)| k == "mirror_push")
        .map(|(_, v)| v);
    assert_eq!(
        mirror_req.and_then(|v| v.get("leak_check")),
        Some(&json!(true))
    );
    assert_eq!(
        mirror_req.and_then(|v| v.get("actor")),
        Some(&json!("native-app"))
    );
}

#[tokio::test]
async fn mirror_push_exposes_secret_leak_hits_on_refusal() {
    let server = FakeServer::start_with(Recorded {
        leak_refusal: true,
        ..Recorded::default()
    })
    .await;
    let client = AnvilClient::new(ClientConfig::new(&server.url)).unwrap();
    let err = client
        .mirror_push(
            "anvil-ui",
            &MirrorPushRequest {
                remote_url: "git@example.com:r.git".into(),
                branch: "main".into(),
            },
        )
        .await
        .unwrap_err();
    assert_eq!(err.status(), Some(400));
    assert_eq!(
        err.leak_hits(),
        Some(vec![".env".into(), "token.pem".into()])
    );
}

#[tokio::test]
async fn capabilities_detects_listed_or_probed_features() {
    let listed_server = FakeServer::start_with(Recorded {
        health_features: Some(vec!["browse".into(), "stats".into()]),
        ..Recorded::default()
    })
    .await;
    let client = AnvilClient::new(ClientConfig::new(&listed_server.url)).unwrap();
    let repos = client.list_repos().await.unwrap();
    let caps = client.detect_capabilities(&repos).await;
    assert!(caps.is_listed());
    assert!(caps.supports_browse());
    assert!(caps.supports_stats());
    assert!(!caps.supports_protection());

    let probe_server = FakeServer::start_with(Recorded {
        protection_404: true,
        stats_404: true,
        ..Recorded::default()
    })
    .await;
    let client = AnvilClient::new(ClientConfig::new(&probe_server.url)).unwrap();
    let repos = client.list_repos().await.unwrap();
    let caps = client.detect_capabilities(&repos).await;
    assert!(!caps.is_listed());
    assert!(caps.supports_browse());
    assert!(!caps.supports_protection());
    assert!(!caps.supports_stats());
    assert!(caps.is_settled());
}

#[tokio::test]
async fn promote_opens_pr_and_merges_with_allow_main() {
    let server = FakeServer::start().await;
    let client = AnvilClient::new(ClientConfig::new(&server.url)).unwrap();
    let confirm = MergeConfirmation::build("main", "main", None).unwrap();
    let mut steps = Vec::new();
    let merged = client
        .promote("anvil-ui", &confirm, &[], &PromotionPair::default(), |s| {
            steps.push(s);
        })
        .await
        .unwrap();
    assert_eq!(merged.state, "merged");
    assert_eq!(
        steps,
        vec![
            PromotionStep::Find,
            PromotionStep::Open,
            PromotionStep::Merge { pr_number: 30 },
            PromotionStep::Done {
                pr_number: 30,
                merge_sha: Some("fedcba9876543210".into()),
            },
        ]
    );
    let merge_payload = server
        .state
        .rec
        .lock()
        .unwrap()
        .requests
        .iter()
        .find(|(k, _)| k == "merge_pr")
        .map(|(_, v)| v.clone());
    assert_eq!(
        merge_payload.as_ref().and_then(|v| v.get("allow_main")),
        Some(&json!(true))
    );
}

#[tokio::test]
async fn promote_reuses_oldest_open_pr() {
    let reuse_server = FakeServer::start_with(Recorded {
        existing_promo_pr: true,
        ..Recorded::default()
    })
    .await;
    let client = AnvilClient::new(ClientConfig::new(&reuse_server.url)).unwrap();
    let confirm = MergeConfirmation::build("main", "main", None).unwrap();
    let mut steps = Vec::new();
    let merged = client
        .promote("anvil-ui", &confirm, &[], &PromotionPair::default(), |s| {
            steps.push(s);
        })
        .await
        .unwrap();
    assert_eq!(merged.number, 9);
    assert_eq!(
        steps,
        vec![
            PromotionStep::Find,
            PromotionStep::Merge { pr_number: 9 },
            PromotionStep::Done {
                pr_number: 9,
                merge_sha: Some("fedcba9876543210".into()),
            },
        ]
    );
}

struct RunningStream {
    cancel_tx: watch::Sender<bool>,
    state_rx: mpsc::UnboundedReceiver<ConnectionState>,
    upd_rx: mpsc::UnboundedReceiver<StreamUpdate>,
    task: tokio::task::JoinHandle<Result<(), ClientError>>,
}

fn spawn_stream(client: AnvilClient) -> RunningStream {
    let (cancel_tx, cancel_rx) = watch::channel(false);
    let (state_tx, state_rx) = mpsc::unbounded_channel();
    let (upd_tx, upd_rx) = mpsc::unbounded_channel();
    let task = tokio::spawn(async move {
        client
            .run_stream(
                cancel_rx,
                move |s| {
                    let _ = state_tx.send(s).ok();
                },
                move |u| {
                    let _ = upd_tx.send(u).ok();
                },
            )
            .await
    });
    RunningStream {
        cancel_tx,
        state_rx,
        upd_rx,
        task,
    }
}

fn drain_states(rx: &mut mpsc::UnboundedReceiver<ConnectionState>) -> Vec<ConnectionState> {
    let mut states = Vec::new();
    while let Ok(s) = rx.try_recv() {
        states.push(s);
    }
    states
}

#[tokio::test]
async fn sse_stream_delivers_init_and_ticks_and_stops_on_cancel() {
    let server = FakeServer::start().await;
    let client = AnvilClient::new(ClientConfig::new(&server.url)).unwrap();
    let mut stream = spawn_stream(client);

    let first = tokio::time::timeout(Duration::from_secs(3), stream.upd_rx.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(first, StreamUpdate::Init);

    server.send_tick();
    let second = tokio::time::timeout(Duration::from_secs(3), stream.upd_rx.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(second, StreamUpdate::Tick);

    let _prev = stream.cancel_tx.send_replace(true);
    let exit = tokio::time::timeout(Duration::from_secs(3), stream.task)
        .await
        .unwrap()
        .unwrap();
    assert!(exit.is_ok());

    let states = drain_states(&mut stream.state_rx);
    assert!(states.contains(&ConnectionState::Live));
    assert_eq!(states.last().copied(), Some(ConnectionState::Off));
}

#[tokio::test]
async fn sse_stream_stops_immediately_on_terminal_404() {
    let err_server = FakeServer::start_with(Recorded {
        stream_status: Some(StatusCode::NOT_FOUND),
        ..Recorded::default()
    })
    .await;
    let err_client = AnvilClient::new(ClientConfig::new(&err_server.url)).unwrap();
    let (_tx, rx) = watch::channel(false);
    let err = err_client.run_stream(rx, |_| {}, |_| {}).await.unwrap_err();
    assert!(matches!(err, ClientError::Http { status: 404, .. }));
}

#[tokio::test]
async fn merge_pr_rejects_confirmation_for_wrong_base_branch() {
    let server = FakeServer::start().await;
    let client = AnvilClient::new(ClientConfig::new(&server.url)).unwrap();
    let wrong = MergeConfirmation::build("main", "main", None).unwrap();
    let err = client
        .merge_pr("anvil-ui", 10, "aaaaaaa", &wrong)
        .await
        .unwrap_err();
    assert!(matches!(err, ClientError::InvalidInput { .. }));
    let requests = &server.state.rec.lock().unwrap().requests;
    assert!(requests.iter().all(|(k, _)| k != "merge_pr"));
}

#[tokio::test]
async fn path_and_segment_traversal_inputs_fail_before_http() {
    let server = FakeServer::start().await;
    let client = AnvilClient::new(ClientConfig::new(&server.url)).unwrap();

    assert!(matches!(
        client.get_blob("anvil-ui", "main/../../protection").await,
        Err(ClientError::InvalidInput { .. })
    ));
    assert!(matches!(
        client.get_tree("anvil-ui", "main/./src").await,
        Err(ClientError::InvalidInput { .. })
    ));
    assert!(matches!(
        client.list_commits("anvil-ui", "..", 0, 10).await,
        Err(ClientError::InvalidInput { .. })
    ));
    assert!(matches!(
        client.compare("anvil-ui", "main", "../other", true).await,
        Err(ClientError::InvalidInput { .. })
    ));
    assert!(matches!(
        client.get_stats("anvil-ui", Some("main/..")).await,
        Err(ClientError::InvalidInput { .. })
    ));
    assert!(matches!(
        client.list_branches("..").await,
        Err(ClientError::InvalidInput { .. })
    ));
    assert!(matches!(
        client.list_checks("anvil-ui", "..").await,
        Err(ClientError::InvalidInput { .. })
    ));
    assert_eq!(server.state.rec.lock().unwrap().requests.len(), 0);
}

#[tokio::test]
async fn oversized_error_body_preserves_http_status_and_truncates_plain_text() {
    let server = FakeServer::start_with(Recorded {
        protection_oversized_404: true,
        ..Recorded::default()
    })
    .await;
    let mut cfg = ClientConfig::new(&server.url);
    cfg.max_body_bytes = 256;
    let client = AnvilClient::new(cfg).unwrap();

    let err = client.get_protection("anvil-ui").await.unwrap_err();
    assert!(err.is_not_found());
    assert_eq!(err.status(), Some(404));
    assert!(matches!(
        err,
        ClientError::Http { ref message, .. }
            if message.ends_with("...") && message.chars().count() <= 515
    ));
}

struct ScriptedSseServer {
    url: String,
    last_ids: std::sync::Arc<std::sync::Mutex<Vec<Option<String>>>>,
    init_seen: std::sync::Arc<tokio::sync::Notify>,
    live_dropped: std::sync::Arc<tokio::sync::Notify>,
    reconnected: std::sync::Arc<tokio::sync::Notify>,
    task: tokio::task::JoinHandle<()>,
}

fn scripted_sse_response(
    attempt: usize,
    init_seen: std::sync::Arc<tokio::sync::Notify>,
    live_dropped: std::sync::Arc<tokio::sync::Notify>,
) -> axum::response::Response {
    use axum::body::Body;
    use axum::response::{IntoResponse, Response};
    use futures_util::stream;

    match attempt {
        0..=4 => (StatusCode::INTERNAL_SERVER_ERROR, "retry").into_response(),
        5 => {
            let body_stream = stream::iter(vec![Ok::<String, std::io::Error>(
                "id: 42\nevent: update\ndata: init\n\nid: 99\n\n".into(),
            )]);
            let tail = stream::once(async move {
                init_seen.notified().await;
                live_dropped.notify_one();
                Err::<String, std::io::Error>(std::io::Error::new(
                    std::io::ErrorKind::ConnectionReset,
                    "stream dropped",
                ))
            });
            Response::builder()
                .status(StatusCode::OK)
                .header("content-type", "text/event-stream")
                .body(Body::from_stream(futures_util::StreamExt::chain(
                    body_stream,
                    tail,
                )))
                .unwrap()
        }
        6 => Response::builder()
            .status(StatusCode::OK)
            .header("content-type", "text/event-stream")
            .body(Body::from("id:\n\nevent: update\ndata: init\n\n"))
            .unwrap(),
        _ => (StatusCode::NOT_FOUND, "stop").into_response(),
    }
}

async fn start_scripted_sse_server() -> ScriptedSseServer {
    use std::sync::{Arc, Mutex};

    use axum::Router;
    use axum::http::HeaderMap;
    use axum::routing::get;
    use tokio::net::TcpListener;
    use tokio::sync::Notify;

    let last_ids = Arc::new(Mutex::new(Vec::<Option<String>>::new()));
    let init_seen = Arc::new(Notify::new());
    let live_dropped = Arc::new(Notify::new());
    let reconnected = Arc::new(Notify::new());

    let r_ids = Arc::clone(&last_ids);
    let r_init = Arc::clone(&init_seen);
    let r_drop = Arc::clone(&live_dropped);
    let r_reconn = Arc::clone(&reconnected);
    let app = Router::new().route(
        "/api/v1/stream",
        get(move |headers: HeaderMap| {
            let ids = Arc::clone(&r_ids);
            let init_notify = Arc::clone(&r_init);
            let drop_notify = Arc::clone(&r_drop);
            let reconn_notify = Arc::clone(&r_reconn);
            async move {
                let last_id = headers
                    .get("last-event-id")
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_owned);
                let attempt = {
                    let mut guard = ids.lock().unwrap();
                    let cur = guard.len();
                    guard.push(last_id);
                    cur
                };
                if attempt == 6 {
                    reconn_notify.notify_one();
                }
                scripted_sse_response(attempt, init_notify, drop_notify)
            }
        }),
    );

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await.ok();
    });
    ScriptedSseServer {
        url: format!("http://{addr}"),
        last_ids,
        init_seen,
        live_dropped,
        reconnected,
        task,
    }
}

#[tokio::test]
async fn sse_reconnect_resets_backoff_after_live_error_and_persists_last_event_id() {
    use std::sync::Arc;

    let srv = start_scripted_sse_server().await;
    let mut cfg = ClientConfig::new(&srv.url);
    cfg.retry_base_ms = 25;
    cfg.retry_max_ms = 5_000;
    let client = AnvilClient::new(cfg).unwrap();

    let (_cancel_tx, cancel_rx) = watch::channel(false);
    let on_init = Arc::clone(&srv.init_seen);
    let stream_task = tokio::spawn(async move {
        client
            .run_stream(
                cancel_rx,
                |_| {},
                move |u| {
                    if u == StreamUpdate::Init {
                        on_init.notify_one();
                    }
                },
            )
            .await
    });

    tokio::time::timeout(Duration::from_secs(5), srv.live_dropped.notified())
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_millis(400), srv.reconnected.notified())
        .await
        .unwrap();

    let err = tokio::time::timeout(Duration::from_secs(3), stream_task)
        .await
        .unwrap()
        .unwrap()
        .unwrap_err();
    assert!(err.is_not_found());

    let guard = srv.last_ids.lock().unwrap();
    assert_eq!(guard.get(6).and_then(Option::as_deref), Some("99"));
    assert_eq!(guard.get(7).and_then(Option::as_deref), None);
    srv.task.abort();
}

#[tokio::test]
async fn sse_stream_stops_when_cancel_sender_dropped_before_start_or_on_500() {
    let server = FakeServer::start_with(Recorded {
        stream_status: Some(StatusCode::INTERNAL_SERVER_ERROR),
        ..Recorded::default()
    })
    .await;
    let mut cfg = ClientConfig::new(&server.url);
    cfg.retry_base_ms = 1_000;
    cfg.retry_max_ms = 5_000;
    let client = AnvilClient::new(cfg).unwrap();

    let (pre_tx, pre_rx) = watch::channel(false);
    drop(pre_tx);
    let mut pre_states = Vec::new();
    let res = tokio::time::timeout(
        Duration::from_millis(500),
        client.run_stream(pre_rx, |s| pre_states.push(s), |_| {}),
    )
    .await
    .unwrap();
    assert!(res.is_ok());
    assert_eq!(pre_states.last().copied(), Some(ConnectionState::Off));
    assert_eq!(server.state.rec.lock().unwrap().requests.len(), 0);

    let (entered, release) = server.gate("stream");
    let mut stream = spawn_stream(client);
    tokio::time::timeout(Duration::from_secs(2), entered.notified())
        .await
        .unwrap();
    drop(stream.cancel_tx);
    let _ = release.send(()).ok();
    let exit = tokio::time::timeout(Duration::from_millis(500), stream.task)
        .await
        .unwrap()
        .unwrap();
    assert!(exit.is_ok());
    let states = drain_states(&mut stream.state_rx);
    assert_eq!(states.last().copied(), Some(ConnectionState::Off));
    assert_eq!(server.state.rec.lock().unwrap().requests.len(), 1);
}

#[tokio::test]
async fn sse_stream_stops_when_cancel_sender_dropped_during_backoff() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use axum::Router;
    use axum::body::Body;
    use axum::response::Response;
    use axum::routing::get;
    use tokio::net::TcpListener;

    let hits = Arc::new(AtomicUsize::new(0));
    let route_hits = Arc::clone(&hits);
    let app = Router::new().route(
        "/api/v1/stream",
        get(move || {
            let counter = Arc::clone(&route_hits);
            async move {
                counter.fetch_add(1, Ordering::SeqCst);
                Response::builder()
                    .status(StatusCode::OK)
                    .header("content-type", "text/event-stream")
                    .body(Body::from("event: update\ndata: init\n\n"))
                    .unwrap()
            }
        }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server_task = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await.ok();
    });

    let mut cfg = ClientConfig::new(format!("http://{addr}"));
    cfg.retry_base_ms = 10_000;
    cfg.retry_max_ms = 10_000;
    let mut stream = spawn_stream(AnvilClient::new(cfg).unwrap());

    let mut saw_live = false;
    loop {
        let next = tokio::time::timeout(Duration::from_secs(2), stream.state_rx.recv())
            .await
            .unwrap()
            .unwrap();
        if next == ConnectionState::Live {
            saw_live = true;
        } else if saw_live && next == ConnectionState::Reconnecting {
            break;
        }
    }

    drop(stream.cancel_tx);
    let exit = tokio::time::timeout(Duration::from_millis(500), stream.task)
        .await
        .unwrap()
        .unwrap();
    assert!(exit.is_ok());
    assert_eq!(
        drain_states(&mut stream.state_rx).last().copied(),
        Some(ConnectionState::Off)
    );
    assert_eq!(hits.load(Ordering::SeqCst), 1);
    server_task.abort();
}

#[tokio::test]
async fn sse_stream_stops_when_cancel_sender_dropped_mid_stream() {
    let server = FakeServer::start().await;
    let client = AnvilClient::new(ClientConfig::new(&server.url)).unwrap();
    let mut stream = spawn_stream(client);

    let first = tokio::time::timeout(Duration::from_secs(2), stream.upd_rx.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(first, StreamUpdate::Init);

    drop(stream.cancel_tx);
    let exit = tokio::time::timeout(Duration::from_millis(500), stream.task)
        .await
        .unwrap()
        .unwrap();
    assert!(exit.is_ok());

    let states = drain_states(&mut stream.state_rx);
    assert!(states.contains(&ConnectionState::Live));
    assert_eq!(states.last().copied(), Some(ConnectionState::Off));
}

#[tokio::test]
async fn detect_capabilities_for_skips_repos_on_single_repo_deep_link() {
    let server = FakeServer::start().await;
    let client = AnvilClient::new(ClientConfig::new(&server.url)).unwrap();

    let caps = client.detect_capabilities_for(Some("anvil-ui"), None).await;
    assert!(caps.has("browse"));
    assert!(caps.has("protection"));

    let recorded = server.state.rec.lock().unwrap();
    assert!(
        !recorded.requests.iter().any(|(k, _)| k == "repos"),
        "single-repo capability detection must not call /api/v1/repos: {:?}",
        recorded.requests
    );
}

#[tokio::test]
async fn deep_link_detection_reports_dropped_probes_as_unknown() {
    let server = FakeServer::start_with(Recorded {
        dropped: BTreeSet::from(["branches", "stats"]),
        ..Recorded::default()
    })
    .await;
    let client = AnvilClient::new(ClientConfig::new(&server.url)).unwrap();

    let mut caps = client.detect_capabilities_for(Some("anvil-ui"), None).await;
    assert!(caps.supports_protection());
    assert!(!caps.supports_browse());
    let stats = client.detect_stats_for(Some("anvil-ui"), None, &caps).await;
    assert_eq!(stats, None);
    caps.settle("stats", stats);
    assert!(!caps.is_settled());

    server.state.rec.lock().unwrap().dropped.clear();
    let next = client.recheck_capabilities(&caps, &[]).await;
    assert!(next.supports_browse() && next.supports_protection() && next.supports_stats());
    assert!(next.is_settled());
}

#[tokio::test]
async fn recheck_keeps_decided_answers_and_probes_only_unknown_features() {
    let server = FakeServer::start_with(Recorded {
        dropped: BTreeSet::from(["branches"]),
        ..Recorded::default()
    })
    .await;
    let client = AnvilClient::new(ClientConfig::new(&server.url)).unwrap();

    let mut caps = client.detect_capabilities_for(Some("anvil-ui"), None).await;
    let stats = client.detect_stats_for(Some("anvil-ui"), None, &caps).await;
    assert_eq!(stats, Some(true));
    caps.settle("stats", stats);
    assert!(!caps.is_settled());

    {
        let mut rec = server.state.rec.lock().unwrap();
        rec.dropped.clear();
        rec.stats_404 = true;
        rec.requests.clear();
    }
    let next = client.recheck_capabilities(&caps, &[]).await;
    assert!(next.supports_browse() && next.supports_protection() && next.supports_stats());
    assert!(next.is_settled());
    let recorded = server.state.rec.lock().unwrap();
    assert!(
        !recorded
            .requests
            .iter()
            .any(|(k, _)| k == "stats" || k == "protection"),
        "a recheck must not probe decided features again: {:?}",
        recorded.requests
    );
}

#[tokio::test]
async fn draft_blocks_direct_merge_and_reused_promotion_before_post() {
    let server = FakeServer::start_with(Recorded {
        draft_pr: true,
        ..Recorded::default()
    })
    .await;
    let client = AnvilClient::new(ClientConfig::new(&server.url)).unwrap();
    let target = MergeConfirmation::build("staging", "staging", None).unwrap();
    let err = client
        .merge_pr("anvil-ui", 10, "aaaaaaa", &target)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("draft"));
    let main = MergeConfirmation::build("main", "main", None).unwrap();
    let err = client
        .promote("anvil-ui", &main, &[], &PromotionPair::default(), |_| {})
        .await
        .unwrap_err();
    assert!(err.to_string().contains("draft"));
    let requests = &server.state.rec.lock().unwrap().requests;
    assert!(
        requests
            .iter()
            .all(|(kind, _)| !kind.starts_with("merge") && kind != "create_pr")
    );
}
