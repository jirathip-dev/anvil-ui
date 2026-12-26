use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use anvil_client::{AppState, ClientConfig};
use axum::http::StatusCode;
use axum::http::header::CONTENT_TYPE;
use axum::response::IntoResponse;
use axum::routing::get;
use axum::{Json, Router};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::Notify;

use super::backend::DesktopBackend;
use super::config::write_private;
use super::route::Route;
use super::tests::{mock_blob, mock_events, mock_repos, unique_test_dir};

const TICKS: usize = 50;

pub(super) fn serve(router: Router) -> Option<(tokio::runtime::Runtime, std::net::SocketAddr)> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .ok()?;
    let addr = rt.block_on(async {
        let listener = TcpListener::bind("127.0.0.1:0").await.ok()?;
        let addr = listener.local_addr().ok()?;
        tokio::spawn(async move {
            drop(axum::serve(listener, router).await);
        });
        Some(addr)
    })?;
    Some((rt, addr))
}

pub(super) fn wait_for(backend: &DesktopBackend, ready: impl Fn(&AppState) -> bool) -> bool {
    let wait = async {
        while !backend.read_state(&ready) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    backend.block_on(async {
        tokio::time::timeout(Duration::from_secs(20), wait)
            .await
            .is_ok()
    })
}

fn lists() -> Router {
    Router::new()
        .route("/api/v1/repos", get(mock_repos))
        .route("/api/v1/events", get(mock_events))
}

pub(super) fn url_of(addr: std::net::SocketAddr) -> ClientConfig {
    ClientConfig::new(format!("http://{addr}"))
}

#[test]
fn repos_and_events_show_while_the_support_check_never_answers() -> Result<(), &'static str> {
    let router = lists()
        .route("/api/v1/health", get(std::future::pending::<()>))
        .fallback(std::future::pending::<()>);
    let (_rt, addr) = serve(router).ok_or("server failed to start")?;
    let backend = DesktopBackend::connect(url_of(addr), None).map_err(|_| "backend failed")?;
    backend.bootstrap(&Route::Repos);
    assert!(wait_for(&backend, |s| {
        s.repos.data.is_some() && s.repo_activity().contains_key("demo")
    }));
    assert!(!backend.read_state(|s| s.capabilities.supports_browse()));
    Ok(())
}

#[test]
fn support_and_a_file_show_while_the_repo_list_never_answers() -> Result<(), &'static str> {
    let router = Router::new()
        .route("/api/v1/repos", get(std::future::pending::<()>))
        .route("/api/v1/health", get(browse_support))
        .route("/api/v1/repos/demo/blob/{*rest}", get(mock_blob));
    let (_rt, addr) = serve(router).ok_or("server failed to start")?;
    let backend = DesktopBackend::connect(url_of(addr), None).map_err(|_| "backend failed")?;
    backend.bootstrap(&Route::Blob {
        repo: "demo".into(),
        rest: "main/src/lib.rs".into(),
        line: None,
    });
    assert!(wait_for(&backend, |s| {
        s.capabilities.supports_browse()
            && s.repo("demo")
                .and_then(|r| r.blobs.peek("main/src/lib.rs"))
                .is_some_and(|blob| blob.data.is_some())
    }));
    assert!(backend.read_state(|s| s.repos.data.is_none()));
    Ok(())
}

#[derive(Clone, Default)]
struct OneFile {
    loads: Arc<AtomicUsize>,
    checks: Arc<AtomicUsize>,
    moved: Arc<AtomicUsize>,
    outage: Arc<AtomicUsize>,
    ticks: Arc<Notify>,
}

impl OneFile {
    fn router(&self) -> Router {
        let (blob, log, stream) = (self.clone(), self.clone(), self.clone());
        lists()
            .route("/api/v1/health", get(browse_support))
            .route(
                "/api/v1/repos/demo/blob/{*rest}",
                get(move || {
                    blob.loads.fetch_add(1, Ordering::SeqCst);
                    mock_blob()
                }),
            )
            .route(
                "/api/v1/repos/demo/commits/{*git_ref}",
                get(move || std::future::ready(log.branch_tip())),
            )
            .route("/api/v1/stream", get(move || stream.burst()))
    }

    fn branch_tip(&self) -> Result<Json<Value>, StatusCode> {
        self.checks.fetch_add(1, Ordering::SeqCst);
        let down = |left: usize| left.checked_sub(1);
        let step = self
            .outage
            .try_update(Ordering::SeqCst, Ordering::SeqCst, down);
        if step.is_ok() {
            return Err(StatusCode::SERVICE_UNAVAILABLE);
        }
        let commit = match self.moved.load(Ordering::SeqCst) {
            0 => "abc1234",
            _ => "def5678",
        };
        Ok(Json(
            json!({"ref": "main", "commit": commit, "commits": [], "has_more": false}),
        ))
    }

    async fn burst(self) -> impl IntoResponse {
        self.ticks.notified().await;
        let burst = "event: update\ndata: tick\n\n".repeat(TICKS);
        ([(CONTENT_TYPE, "text/event-stream")], burst)
    }
}

async fn browse_support() -> Json<Value> {
    Json(json!({"ok": true, "service": "anvil", "features": ["browse"]}))
}

#[test]
fn an_open_file_reloads_only_after_its_branch_moved() -> Result<(), &'static str> {
    let file = OneFile::default();
    let (_rt, addr) = serve(file.router()).ok_or("server failed to start")?;
    let mut config = url_of(addr);
    config.retry_base_ms = 50;
    let backend = DesktopBackend::connect(config, None).map_err(|_| "backend failed")?;
    backend.bootstrap(&Route::Blob {
        repo: "demo".into(),
        rest: "main/src/lib.rs".into(),
        line: None,
    });
    let fresh = |s: &AppState| {
        s.repo("demo")
            .and_then(|r| r.blobs.peek("main/src/lib.rs"))
            .is_some_and(|blob| blob.data.is_some() && !blob.stale)
    };
    assert!(wait_for(&backend, fresh));

    file.ticks.notify_one();
    assert!(wait_for(&backend, |s| {
        file.checks.load(Ordering::SeqCst) == 1 && fresh(s)
    }));
    assert_eq!(file.loads.load(Ordering::SeqCst), 1);

    file.moved.store(1, Ordering::SeqCst);
    file.ticks.notify_one();
    assert!(wait_for(&backend, |s| {
        file.loads.load(Ordering::SeqCst) == 2 && fresh(s)
    }));
    assert_eq!(file.checks.load(Ordering::SeqCst), 2);

    file.outage.store(3, Ordering::SeqCst);
    file.ticks.notify_one();
    assert!(wait_for(&backend, |s| {
        file.loads.load(Ordering::SeqCst) == 3 && fresh(s)
    }));
    assert_eq!(file.checks.load(Ordering::SeqCst), 6);
    Ok(())
}

#[cfg(unix)]
#[test]
fn the_saved_list_is_readable_by_its_owner_only() -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let dir = unique_test_dir("private");
    let path = dir.join("last-repos.json");
    std::fs::create_dir_all(&dir)?;
    std::fs::write(path.with_extension("part"), "left over")?;
    for text in ["first", "second"] {
        write_private(&path, text)?;
        assert_eq!(std::fs::read_to_string(&path)?, text);
        assert_eq!(
            std::fs::metadata(&path)?.permissions().mode() & 0o777,
            0o600
        );
    }
    std::fs::remove_dir_all(&dir)
}

#[test]
fn the_saved_list_is_for_the_same_server_only() -> Result<(), &'static str> {
    let dir = unique_test_dir("saved-list");
    let path = dir.join("last-repos.json");
    let (_rt, addr) = serve(lists()).ok_or("server failed to start")?;
    let connect =
        |config| DesktopBackend::connect(config, Some(path.clone())).map_err(|_| "backend failed");
    let first = connect(url_of(addr))?;
    assert!(first.read_state(|s| s.repos.data.is_none()));
    first.bootstrap(&Route::Repos);
    assert!(wait_for(&first, |_| path.exists()));
    drop(first);

    let next = connect(url_of(addr))?;
    assert!(next.read_state(|s| s.repos_saved && s.repos.data.is_some()));

    next.reconnect(ClientConfig::new("http://127.0.0.1:9"))
        .map_err(|_| "reconnect failed")?;
    assert!(next.read_state(|s| !s.repos_saved && s.repos.data.is_none()));
    assert!(!path.exists());
    drop(next);
    std::fs::remove_dir_all(&dir).ok();
    Ok(())
}
