use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::json;

use super::{FakeState, await_gate, dropped, record, sample_commit_json};

#[derive(Deserialize)]
pub(super) struct LogQ {
    limit: Option<usize>,
    skip: Option<usize>,
}

pub(super) async fn list_commits(
    State(st): State<FakeState>,
    headers: HeaderMap,
    Path((repo, git_ref)): Path<(String, String)>,
    Query(q): Query<LogQ>,
) -> Response {
    record(
        &st,
        &headers,
        "commits",
        json!({ "repo": repo, "ref": git_ref, "limit": q.limit, "skip": q.skip }),
    );
    if let Some(cut) = dropped(&st, "commits") {
        return cut;
    }
    let mut commit = sample_commit_json();
    if let Some(map) = commit.as_object_mut() {
        map.insert(
            "summary".into(),
            json!(format!(
                "skip={} limit={}",
                q.skip.unwrap_or(0),
                q.limit.unwrap_or(0)
            )),
        );
    }
    Json(json!({
        "ref": git_ref,
        "commit": st.rec.lock().unwrap().branch_head.unwrap_or("aaaaaaa"),
        "commits": [commit],
        "has_more": false
    }))
    .into_response()
}

pub(super) async fn list_checks(
    State(st): State<FakeState>,
    headers: HeaderMap,
    Path((repo, sha)): Path<(String, String)>,
) -> Response {
    record(&st, &headers, "checks", json!({ "repo": repo, "sha": sha }));
    if let Some(cut) = dropped(&st, "checks") {
        return cut;
    }
    Json(json!([{
        "repo": repo,
        "sha": sha,
        "name": "gatekeeper",
        "state": "pass",
        "summary": "all green",
        "updated_at": 1_700_000_000
    }]))
    .into_response()
}

pub(super) async fn list_branches(
    State(st): State<FakeState>,
    headers: HeaderMap,
    Path(repo): Path<String>,
) -> Response {
    record(&st, &headers, "branches", json!({ "repo": repo }));
    await_gate(&st, "branches").await;
    if let Some(cut) = dropped(&st, "branches") {
        return cut;
    }
    if st.rec.lock().unwrap().browse_404 {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "not found" }))).into_response();
    }
    Json(json!([{
        "name": "staging",
        "sha": "1111111111111111111111111111111111111111",
        "default": true,
        "ahead": 2,
        "behind": 0,
        "summary": "wave 1",
        "author": "dev",
        "timestamp": 1_700_000_000
    }]))
    .into_response()
}
