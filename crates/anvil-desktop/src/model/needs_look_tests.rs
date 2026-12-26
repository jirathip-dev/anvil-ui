use std::sync::atomic::{AtomicU16, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use anvil_client::{AppState, FailingPr, TICK_GROUP_MS};
use axum::http::header::CONTENT_TYPE;
use axum::http::{StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::{Json, Router};
use serde_json::{Value, json};
use tokio::sync::{Notify, watch};

use super::backend::{BackendEvent, DesktopBackend};
use super::controller::FailingRows;
use super::live_tests::{serve, url_of, wait_for};
use super::needs_look::repo_page_target;
use super::route::Route;

#[derive(Clone, Default)]
struct Forge {
    repos: usize,
    failing: Arc<AtomicUsize>,
    refusal: Arc<AtomicU16>,
    inits: Arc<AtomicUsize>,
    tick: Arc<Notify>,
    held: watch::Sender<bool>,
    slow_health: bool,
    asked: Arc<Mutex<Vec<String>>>,
}

fn pull(n: usize) -> Value {
    json!({
        "repo": format!("repo-{n}"), "number": n, "title": "Fix ordering",
        "head_branch": "fix/ordering", "base_branch": "staging", "head_sha": "abc1234",
        "updated_at": 1000, "failed_checks": 1
    })
}

fn repo(n: usize) -> Value {
    json!({
        "name": format!("repo-{n:02}"), "path": "", "default_branch": "main",
        "branches": ["main"], "open_issues": 0, "open_prs": 1
    })
}

impl Forge {
    fn router(&self) -> Router {
        let forge = self.clone();
        Router::new().fallback(move |uri: Uri| forge.answer(uri))
    }

    async fn answer(self, uri: Uri) -> Response {
        let reply = self.reply(&uri).await;
        if self.slow_health && uri.path() == "/api/v1/health" {
            return std::future::pending().await;
        }
        if uri.path() == "/api/v1/prs/failing" {
            let mut held = self.held.subscribe();
            drop(held.wait_for(|held| !*held).await);
        }
        reply
    }

    async fn reply(&self, uri: &Uri) -> Response {
        if uri.path() == "/api/v1/stream" {
            if self.refusal.load(Ordering::SeqCst) == 503 {
                return StatusCode::SERVICE_UNAVAILABLE.into_response();
            }
            if self.inits.swap(0, Ordering::SeqCst) > 0 {
                let update = "event: update\ndata: init\n\n";
                return ([(CONTENT_TYPE, "text/event-stream")], update).into_response();
            }
            self.tick.notified().await;
            let update = "event: update\ndata: tick\n\n";
            return ([(CONTENT_TYPE, "text/event-stream")], update).into_response();
        }
        let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        asked.push(uri.path().to_owned());
        let failing = self.failing.load(Ordering::SeqCst);
        let refusal = StatusCode::from_u16(self.refusal.load(Ordering::SeqCst));
        match (uri.path(), refusal) {
            ("/api/v1/health", _) => Json(json!({
                "ok": true, "service": "anvil", "features": ["repos", "prs", "failing_prs"]
            }))
            .into_response(),
            ("/api/v1/repos" | "/api/v1/events" | "/api/v1/prs/failing", Ok(status)) => {
                status.into_response()
            }
            ("/api/v1/repos", _) => {
                Json((0..self.repos).map(repo).collect::<Vec<_>>()).into_response()
            }
            ("/api/v1/events", _) => Json(json!([])).into_response(),
            ("/api/v1/prs/failing", _) => {
                Json((1..=failing).map(pull).collect::<Vec<_>>()).into_response()
            }
            _ => StatusCode::NOT_FOUND.into_response(),
        }
    }

    fn open(&self) -> Option<(tokio::runtime::Runtime, DesktopBackend)> {
        let (rt, addr) = serve(self.router())?;
        let mut config = url_of(addr);
        config.retry_base_ms = 50;
        let backend = DesktopBackend::connect(config, None).ok()?;
        backend.bootstrap(&Route::Repos);
        Some((rt, backend))
    }

    fn dashboard_requests(&self) -> [usize; 3] {
        let asked = self.requests();
        ["/api/v1/repos", "/api/v1/events", "/api/v1/prs/failing"]
            .map(|path| asked.iter().filter(|p| *p == path).count())
    }

    fn requests(&self) -> Vec<String> {
        let mut asked = self
            .asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        asked.sort();
        asked
    }
}

fn settled(state: &AppState) -> bool {
    let feeds = state.events_for(None, 200);
    state.repos.data.is_some()
        && state.failing_prs.data.is_some()
        && feeds.is_some_and(|feed| feed.data.is_some())
        && state.capabilities.is_settled()
}

fn shown(state: &AppState) -> Option<usize> {
    state.failing_prs.data.as_ref().map(Vec::len)
}

#[test]
fn repos_asks_once_for_all_failing_pull_requests() -> Result<(), &'static str> {
    let mut requests = Vec::new();
    for repos in [1, 60] {
        let forge = Forge {
            repos,
            failing: Arc::new(AtomicUsize::new(repos)),
            ..Forge::default()
        };
        let (_rt, backend) = forge.open().ok_or("the app did not start")?;
        assert!(wait_for(&backend, settled));
        assert_eq!(backend.read_state(shown), Some(repos));
        requests.push(forge.requests());
    }
    assert_eq!(requests.first(), requests.last());
    let asked = requests.first().ok_or("no requests")?;
    let failing = asked.iter().filter(|path| path.ends_with("/prs/failing"));
    assert_eq!(failing.count(), 1);
    Ok(())
}

#[test]
fn a_refused_dashboard_is_asked_for_once_at_startup_and_again_on_a_live_update()
-> Result<(), &'static str> {
    for status in [404, 500] {
        let forge = Forge {
            repos: 1,
            failing: Arc::new(AtomicUsize::new(1)),
            refusal: Arc::new(AtomicU16::new(status)),
            ..Forge::default()
        };
        let (_rt, backend) = forge.open().ok_or("the app did not start")?;
        let mut events = backend.take_event_receiver().ok_or("no events")?;
        let ready = async {
            while events.recv().await.ok_or("closed")? != BackendEvent::CapabilitiesReady {}
            Ok::<_, &'static str>(())
        };
        let ready = async { tokio::time::timeout(Duration::from_secs(20), ready).await };
        backend.block_on(ready).map_err(|_| "not ready")??;
        backend.capabilities_known(&Route::Repos);
        backend.block_on(backend.loads_idle());
        assert_eq!(forge.dashboard_requests(), [1, 1, 1], "{status}");
        assert!(backend.read_state(|s| s.failing_prs.error.is_some()));

        forge.refusal.store(0, Ordering::SeqCst);
        forge.tick.notify_one();
        assert!(wait_for(&backend, |s| settled(s) && shown(s) == Some(1)));
        assert_eq!(forge.dashboard_requests(), [2, 2, 2], "{status}");
    }
    Ok(())
}

#[test]
fn a_server_that_is_down_at_startup_fills_the_page_once_it_is_up() -> Result<(), &'static str> {
    let forge = Forge {
        repos: 1,
        failing: Arc::new(AtomicUsize::new(1)),
        refusal: Arc::new(AtomicU16::new(503)),
        inits: Arc::new(AtomicUsize::new(1)),
        ..Forge::default()
    };
    let (_rt, backend) = forge.open().ok_or("the app did not start")?;
    assert!(wait_for(&backend, |s| {
        s.repos.error.is_some() && s.failing_prs.error.is_some()
    }));
    forge.refusal.store(0, Ordering::SeqCst);
    assert!(wait_for(&backend, |s| settled(s) && shown(s) == Some(1)));
    assert_eq!(backend.read_state(|s| s.stream_ticks), 0);
    Ok(())
}

#[test]
fn a_live_update_removes_a_fixed_pull_request_and_reports_a_failed_load() -> Result<(), &'static str>
{
    let forge = Forge {
        repos: 1,
        failing: Arc::new(AtomicUsize::new(1)),
        ..Forge::default()
    };
    let (_rt, backend) = forge.open().ok_or("the app did not start")?;
    assert!(wait_for(&backend, |s| settled(s) && shown(s) == Some(1)));

    forge.failing.store(0, Ordering::SeqCst);
    forge.tick.notify_one();
    assert!(wait_for(&backend, |s| shown(s) == Some(0)));
    assert_eq!(backend.read_state(|s| s.failing_prs.error.clone()), None);

    forge.refusal.store(500, Ordering::SeqCst);
    forge.tick.notify_one();
    assert!(wait_for(&backend, |s| s.failing_prs.error.is_some()));
    Ok(())
}

#[test]
fn a_live_update_during_the_first_load_is_followed_by_another_load() -> Result<(), &'static str> {
    let forge = Forge {
        repos: 1,
        failing: Arc::new(AtomicUsize::new(1)),
        held: watch::Sender::new(true),
        ..Forge::default()
    };
    let (_rt, backend) = forge.open().ok_or("the app did not start")?;
    let mut events = backend.take_event_receiver().ok_or("no events")?;
    assert!(wait_for(&backend, |s| {
        s.repos.data.is_some() && s.failing_prs.loading && forge.dashboard_requests() == [1, 1, 1]
    }));

    forge.failing.store(0, Ordering::SeqCst);
    forge.tick.notify_one();
    let refreshed = async {
        while events.recv().await.ok_or("closed")? != BackendEvent::StreamTick {}
        Ok::<_, &'static str>(())
    };
    let too_early = Duration::from_millis(TICK_GROUP_MS * 3);
    let early = async { tokio::time::timeout(too_early, refreshed).await };
    assert!(backend.block_on(early).is_err());
    assert_eq!(backend.read_state(|s| s.stream_ticks), 1);

    forge.held.send_replace(false);
    assert!(wait_for(&backend, |s| settled(s) && shown(s) == Some(0)));
    assert_eq!(forge.dashboard_requests(), [2, 2, 2]);
    Ok(())
}

#[test]
fn slow_support_detection_does_not_hold_back_a_live_update() -> Result<(), &'static str> {
    let forge = Forge {
        repos: 1,
        failing: Arc::new(AtomicUsize::new(1)),
        slow_health: true,
        ..Forge::default()
    };
    let (_rt, backend) = forge.open().ok_or("the app did not start")?;
    assert!(wait_for(&backend, |s| shown(s) == Some(1)));
    forge.failing.store(0, Ordering::SeqCst);
    forge.tick.notify_one();
    assert!(wait_for(&backend, |s| shown(s) == Some(0)));
    assert!(backend.read_state(|s| s.known_capabilities.is_none()));
    Ok(())
}

#[test]
fn a_server_that_never_answered_does_not_hold_back_the_next_one() -> Result<(), &'static str> {
    let silent = Forge {
        held: watch::Sender::new(true),
        ..Forge::default()
    };
    let (_silent, backend) = silent.open().ok_or("the app did not start")?;
    assert!(wait_for(&backend, |s| s.failing_prs.loading));

    let next = Forge {
        repos: 1,
        failing: Arc::new(AtomicUsize::new(1)),
        ..Forge::default()
    };
    let (_next, addr) = serve(next.router()).ok_or("no second server")?;
    backend
        .reconnect(url_of(addr))
        .map_err(|_| "no reconnect")?;
    backend.bootstrap(&Route::Repos);
    assert!(wait_for(&backend, |s| settled(s) && shown(s) == Some(1)));
    next.failing.store(0, Ordering::SeqCst);
    next.tick.notify_one();
    assert!(wait_for(&backend, |s| shown(s) == Some(0)));
    Ok(())
}

fn page(pulls: usize) -> Option<AppState> {
    let mut state = AppState::default();
    let failing: Vec<FailingPr> =
        serde_json::from_value((1..=pulls).map(pull).collect::<Vec<_>>().into()).ok()?;
    state.failing_prs.set_fresh(failing);
    let repos = serde_json::from_value((0..2).map(repo).collect::<Vec<_>>().into()).ok()?;
    state.repos.set_fresh(repos);
    Some(state)
}

#[test]
fn the_keyboard_walks_through_failing_pull_requests_and_then_repos() -> Result<(), &'static str> {
    let state = page(12).ok_or("bad fixture")?;
    let opened = |query: &str, rows: FailingRows, idx: usize| {
        let route = repo_page_target(&state, query, rows, idx)?;
        let number = match &route {
            Route::PrDetail { number, .. } => Some(*number),
            _ => None,
        };
        Some((route.repo()?.to_owned(), number))
    };
    let named = |name: &str, number| Some((name.to_owned(), number));
    assert_eq!(opened("", FailingRows::First, 0), named("repo-1", Some(1)));
    assert_eq!(opened("", FailingRows::First, 4), named("repo-5", Some(5)));
    assert_eq!(opened("", FailingRows::First, 5), named("repo-00", None));
    assert_eq!(opened("", FailingRows::All, 11), named("repo-12", Some(12)));
    assert_eq!(opened("", FailingRows::All, 13), named("repo-01", None));
    assert_eq!(opened("", FailingRows::All, 14), None);
    assert_eq!(
        opened("repo-01", FailingRows::First, 0),
        named("repo-01", None)
    );
    Ok(())
}
