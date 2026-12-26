use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anvil_ffi::AnvilFfiClient;
use anvil_ffi::client::needs_look::needs_look;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::get;
use axum::{Json, Router};
use serde_json::json;
use tokio::net::TcpListener;

#[tokio::test]
async fn a_failed_refresh_keeps_the_rows_and_names_the_problem() {
    let down = Arc::new(AtomicBool::new(false));
    let refused = Arc::clone(&down);
    let failing = move || async move {
        if refused.load(Ordering::SeqCst) {
            return StatusCode::BAD_GATEWAY.into_response();
        }
        Json(json!([{
            "repo": "atlas", "number": 13, "title": "Fix ordering", "head_branch": "fix/ordering",
            "base_branch": "staging", "head_sha": "abc1234", "updated_at": 7, "failed_checks": 1
        }]))
        .into_response()
    };
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let router = Router::new().route("/api/v1/prs/failing", get(failing));
    let server = tokio::spawn(async move { axum::serve(listener, router).await });
    let client = AnvilFfiClient::new(url, "ios-app".into(), None).unwrap();

    let loaded = client.failing_prs().await;
    assert_eq!(loaded.problem, None);
    let look = needs_look(loaded.pulls.clone(), false).unwrap();
    assert_eq!(
        (look.title.as_str(), look.summary.as_str(), look.show_all),
        ("Needs a look", "1 failed check", None)
    );
    let row = look.rows.first().unwrap();
    assert_eq!(
        (row.name.as_str(), row.branches.as_str()),
        ("atlas#13", "fix/ordering → staging")
    );
    assert_eq!(row.checks.words.as_deref(), Some("1 failed"));

    down.store(true, Ordering::SeqCst);
    let kept = client.failing_prs().await;
    assert_eq!(kept.pulls, loaded.pulls);
    assert!(
        kept.problem
            .unwrap()
            .starts_with("Failed checks could not be loaded")
    );
    server.abort();
}
