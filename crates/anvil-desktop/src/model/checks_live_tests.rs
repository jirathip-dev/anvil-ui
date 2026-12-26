use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use anvil_client::look::Tone;
use anvil_client::{AppState, CheckRun, Loadable};
use axum::http::StatusCode;
use axum::http::header::CONTENT_TYPE;
use axum::response::IntoResponse;
use axum::routing::get;
use axum::{Json, Router};
use serde_json::{Value, json};
use tokio::sync::Notify;

use super::backend::DesktopBackend;
use super::live_tests::{serve, url_of, wait_for};
use super::pulls::ChecksView;
use super::route::{PrTab, Route};
use super::tests::{mock_checks, mock_get_pr, mock_repos};

#[derive(Clone, Default)]
struct SlowForge {
    hold_repos: Arc<AtomicBool>,
    release_repos: Arc<Notify>,
    checks_down: Arc<AtomicBool>,
    checks_loads: Arc<AtomicUsize>,
    tick: Arc<Notify>,
}

impl SlowForge {
    fn router(&self) -> Router {
        let (repos, checks, stream) = (self.clone(), self.clone(), self.clone());
        Router::new()
            .route("/api/v1/health", get(support))
            .route("/api/v1/repos", get(move || repos.repos()))
            .route("/api/v1/repos/demo/prs/4", get(mock_get_pr))
            .route(
                "/api/v1/repos/demo/checks/{sha}",
                get(move || checks.checks()),
            )
            .route("/api/v1/stream", get(move || stream.update()))
    }

    async fn repos(self) -> Json<Value> {
        if self.hold_repos.load(Ordering::SeqCst) {
            self.release_repos.notified().await;
        }
        mock_repos().await
    }

    async fn checks(self) -> Result<Json<Value>, StatusCode> {
        self.checks_loads.fetch_add(1, Ordering::SeqCst);
        if self.checks_down.load(Ordering::SeqCst) {
            return Err(StatusCode::INTERNAL_SERVER_ERROR);
        }
        Ok(mock_checks().await)
    }

    async fn update(self) -> impl IntoResponse {
        self.tick.notified().await;
        (
            [(CONTENT_TYPE, "text/event-stream")],
            "event: update\ndata: tick\n\n",
        )
    }
}

async fn support() -> Json<Value> {
    Json(json!({"ok": true, "service": "anvil", "features": ["repos", "prs", "checks"]}))
}

fn head(state: &AppState) -> Option<&Loadable<Vec<CheckRun>>> {
    state.repo("demo").and_then(|r| r.checks.get("abc1234"))
}

fn evidence(state: &AppState) -> (Tone, String) {
    ChecksView::of(head(state)).evidence()
}

#[test]
fn passed_checks_stay_on_screen_through_a_live_update() -> Result<(), &'static str> {
    let forge = SlowForge::default();
    let (_rt, addr) = serve(forge.router()).ok_or("server failed to start")?;
    let mut config = url_of(addr);
    config.retry_base_ms = 50;
    let backend = DesktopBackend::connect(config, None).map_err(|_| "backend failed")?;
    backend.bootstrap(&Route::PrDetail {
        repo: "demo".into(),
        number: 4,
        tab: PrTab::Checks,
        target_comment: None,
    });
    let passed = (Tone::Passed, "1 check passed".to_owned());
    let failed = (Tone::Failed, "Checks unavailable".to_owned());
    let fresh = |s: &AppState| head(s).is_some_and(|c| !c.stale && !c.loading);
    assert!(wait_for(&backend, |s| fresh(s) && evidence(s) == passed));
    let before = forge.checks_loads.load(Ordering::SeqCst);

    forge.hold_repos.store(true, Ordering::SeqCst);
    forge.tick.notify_one();
    assert!(wait_for(&backend, |s| head(s).is_some_and(|c| c.stale)));
    assert_eq!(forge.checks_loads.load(Ordering::SeqCst), before);
    assert_eq!(backend.read_state(evidence), passed);

    forge.hold_repos.store(false, Ordering::SeqCst);
    forge.release_repos.notify_one();
    let reloaded = |s: &AppState| fresh(s) && forge.checks_loads.load(Ordering::SeqCst) > before;
    assert!(wait_for(&backend, |s| evidence(s) != passed || reloaded(s)));
    assert_eq!(backend.read_state(evidence), passed);

    forge.checks_down.store(true, Ordering::SeqCst);
    forge.tick.notify_one();
    assert!(wait_for(&backend, |s| evidence(s) == failed));

    forge.checks_down.store(false, Ordering::SeqCst);
    forge.tick.notify_one();
    assert!(wait_for(&backend, |s| evidence(s) == passed));
    Ok(())
}
