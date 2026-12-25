use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::convert::Infallible;
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::sse::{Event, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use futures_util::stream;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::{Notify, broadcast, oneshot};
use tokio::task::JoinHandle;

#[derive(Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "integration test server fault-injection toggles"
)]
pub struct Recorded {
    pub requests: Vec<(String, Value)>,
    pub auth_headers: Vec<Option<String>>,
    pub stream_status: Option<StatusCode>,
    pub leak_refusal: bool,
    pub health_features: Option<Vec<String>>,
    pub browse_404: bool,
    pub protection_404: bool,
    pub protection_oversized_404: bool,
    pub stats_404: bool,
    pub existing_promo_pr: bool,
    pub draft_pr: bool,
    pub live_head: Option<&'static str>,
    pub pr_base: Option<&'static str>,
    pub push_on_merge: Option<&'static str>,
    pub merge_refusal: Option<(StatusCode, &'static str)>,
    pub repos_calls: u64,
    pub no_repos: bool,
    pub dropped: BTreeSet<&'static str>,
}

pub struct GateSlot {
    entered: Arc<Notify>,
    release: oneshot::Receiver<()>,
}

#[derive(Clone)]
pub struct FakeState {
    pub rec: Arc<Mutex<Recorded>>,
    pub ticks: broadcast::Sender<String>,
    pub gates: Arc<Mutex<BTreeMap<String, VecDeque<GateSlot>>>>,
}

pub struct FakeServer {
    pub url: String,
    pub state: FakeState,
    task: JoinHandle<()>,
}

impl Drop for FakeServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn build_router(state: FakeState) -> Router {
    browse_routes()
        .merge(issue_pr_routes())
        .route("/api/v1/health", get(health))
        .route("/api/v1/repos", get(list_repos))
        .route("/api/v1/events", get(list_events))
        .route("/api/v1/stream", get(sse_stream))
        .route("/api/v1/search", get(search_all))
        .route("/api/v1/fail-500", get(fail_500))
        .with_state(state)
}

fn browse_routes() -> Router<FakeState> {
    Router::new()
        .route("/api/v1/repos/{repo}/branches", get(list_branches))
        .route("/api/v1/repos/{repo}/tree/{*rest}", get(get_tree))
        .route("/api/v1/repos/{repo}/blob/{*rest}", get(get_blob))
        .route("/api/v1/repos/{repo}/commits/{*git_ref}", get(list_commits))
        .route("/api/v1/repos/{repo}/commit/{sha}", get(get_commit))
        .route("/api/v1/repos/{repo}/compare/{*spec}", get(compare))
        .route("/api/v1/repos/{repo}/search", get(search_repo))
        .route("/api/v1/repos/{repo}/stats", get(get_stats_default))
        .route("/api/v1/repos/{repo}/stats/{*git_ref}", get(get_stats))
}

fn issue_pr_routes() -> Router<FakeState> {
    Router::new()
        .route(
            "/api/v1/repos/{repo}/issues",
            get(list_issues).post(create_issue),
        )
        .route(
            "/api/v1/repos/{repo}/issues/{number}",
            get(get_issue).patch(update_issue),
        )
        .route(
            "/api/v1/repos/{repo}/issues/{number}/comments",
            get(list_comments).post(create_comment),
        )
        .route("/api/v1/repos/{repo}/prs", get(list_prs).post(create_pr))
        .route(
            "/api/v1/repos/{repo}/prs/{number}",
            get(get_pr).patch(update_pr),
        )
        .route("/api/v1/repos/{repo}/prs/{number}/diff", get(pr_diff))
        .route(
            "/api/v1/repos/{repo}/prs/{number}/comments",
            get(list_comments).post(create_pr_comment),
        )
        .route("/api/v1/repos/{repo}/prs/{number}/merge", post(merge_pr))
        .route(
            "/api/v1/repos/{repo}/prs/{number}/merge-reviewed",
            post(merge_reviewed),
        )
        .route("/api/v1/repos/{repo}/checks/{sha}", get(list_checks))
        .route(
            "/api/v1/repos/{repo}/protection",
            get(get_protection).patch(update_protection),
        )
        .route("/api/v1/repos/{repo}/mirror", post(mirror_push))
        .route("/api/v1/repos/{repo}/patch-test", patch(update_protection))
}

impl FakeServer {
    pub async fn start() -> Self {
        Self::start_with(Recorded::default()).await
    }

    pub async fn start_with(initial: Recorded) -> Self {
        let (ticks, _) = broadcast::channel(32);
        let state = FakeState {
            rec: Arc::new(Mutex::new(initial)),
            ticks,
            gates: Arc::new(Mutex::new(BTreeMap::new())),
        };
        let app = build_router(state.clone());
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await.ok();
        });
        Self {
            url: format!("http://{addr}"),
            state,
            task,
        }
    }

    pub fn send_tick(&self) {
        let _ = self.state.ticks.send("tick".into()).ok();
    }

    pub fn gate(&self, key: &str) -> (Arc<Notify>, oneshot::Sender<()>) {
        let entered = Arc::new(Notify::new());
        let (tx, rx) = oneshot::channel();
        self.state
            .gates
            .lock()
            .unwrap()
            .entry(key.to_owned())
            .or_default()
            .push_back(GateSlot {
                entered: Arc::clone(&entered),
                release: rx,
            });
        (entered, tx)
    }
}

async fn await_gate(st: &FakeState, key: &str) {
    let slot = st
        .gates
        .lock()
        .unwrap()
        .get_mut(key)
        .and_then(VecDeque::pop_front);
    if let Some(gate) = slot {
        gate.entered.notify_waiters();
        let _ = gate.release.await.ok();
    }
}

fn record(st: &FakeState, headers: &HeaderMap, key: &str, payload: Value) {
    let auth = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let mut guard = st.rec.lock().unwrap();
    guard.requests.push((key.to_owned(), payload));
    guard.auth_headers.push(auth);
}

fn dropped(st: &FakeState, key: &str) -> Option<Response> {
    let cut = st.rec.lock().unwrap().dropped.contains(key);
    cut.then(|| {
        let reset = stream::once(async { Err::<String, _>(std::io::Error::other("reset")) });
        Response::new(Body::from_stream(reset))
    })
}

async fn fail_500() -> impl IntoResponse {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(json!({ "error": "boom" })),
    )
}

async fn health(State(st): State<FakeState>, headers: HeaderMap) -> Response {
    record(&st, &headers, "health", Value::Null);
    if let Some(cut) = dropped(&st, "health") {
        return cut;
    }
    let features = st.rec.lock().unwrap().health_features.clone();
    match features {
        Some(f) => {
            Json(json!({ "ok": true, "service": "anvil", "version": "0.9.0", "features": f }))
        }
        None => Json(json!({ "ok": true, "service": "anvil" })),
    }
    .into_response()
}

async fn list_repos(State(st): State<FakeState>, headers: HeaderMap) -> Response {
    record(&st, &headers, "repos", Value::Null);
    let call_num = {
        let mut guard = st.rec.lock().unwrap();
        guard.repos_calls += 1;
        guard.repos_calls
    };
    await_gate(&st, "repos").await;
    if let Some(cut) = dropped(&st, "repos") {
        return cut;
    }
    if st.rec.lock().unwrap().no_repos {
        return Json(json!([])).into_response();
    }
    Json(json!([{
        "name": "anvil-ui",
        "path": "/forge/anvil-ui.git",
        "default_branch": "staging",
        "branches": ["main", "staging"],
        "open_issues": call_num,
        "open_prs": 1
    }]))
    .into_response()
}

#[derive(Deserialize)]
struct EventsQ {
    repo: Option<String>,
    limit: Option<usize>,
}

async fn list_events(
    State(st): State<FakeState>,
    headers: HeaderMap,
    Query(q): Query<EventsQ>,
) -> Json<Value> {
    record(
        &st,
        &headers,
        "events",
        json!({ "repo": q.repo, "limit": q.limit }),
    );
    let seq = if q.repo.is_some() { 99 } else { 42 };
    Json(json!([{
        "seq": seq,
        "ts": 1_700_000_000,
        "repo": q.repo.unwrap_or_else(|| "anvil-ui".into()),
        "kind": "pr.open",
        "actor": "ui",
        "data": { "number": 10 }
    }]))
}

async fn sse_stream(State(st): State<FakeState>, headers: HeaderMap) -> Response {
    record(&st, &headers, "stream", Value::Null);
    await_gate(&st, "stream").await;
    if let Some(status) = st.rec.lock().unwrap().stream_status {
        return (status, Json(json!({ "error": "stream refused" }))).into_response();
    }
    let rx = st.ticks.subscribe();
    let initial = stream::once(async {
        Ok::<Event, Infallible>(Event::default().id("1").event("update").data("init"))
    });
    let updates = stream::unfold((rx, 2u64), |(mut rx, seq)| async move {
        loop {
            match rx.recv().await {
                Ok(data) => {
                    let ev = Event::default()
                        .id(seq.to_string())
                        .event("update")
                        .data(data);
                    return Some((Ok::<Event, Infallible>(ev), (rx, seq + 1)));
                }
                Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => return None,
            }
        }
    });
    Sse::new(futures_util::StreamExt::chain(initial, updates)).into_response()
}

async fn list_branches(
    State(st): State<FakeState>,
    headers: HeaderMap,
    Path(repo): Path<String>,
) -> Response {
    record(&st, &headers, "branches", json!({ "repo": repo }));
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

async fn get_tree(
    State(st): State<FakeState>,
    headers: HeaderMap,
    Path((repo, rest)): Path<(String, String)>,
) -> Json<Value> {
    record(&st, &headers, "tree", json!({ "repo": repo, "rest": rest }));
    Json(json!({
        "ref": "staging",
        "commit": "1111111",
        "path": "crates",
        "sha": "2222222",
        "entries": [{
            "name": "lib.rs",
            "path": "crates/lib.rs",
            "kind": "blob",
            "mode": "100644",
            "size": 120,
            "sha": "3333333"
        }],
        "readme": { "name": "README.md", "path": "README.md", "content": "# Anvil" }
    }))
}

async fn get_blob(
    State(st): State<FakeState>,
    headers: HeaderMap,
    Path((repo, rest)): Path<(String, String)>,
) -> Response {
    record(&st, &headers, "blob", json!({ "repo": repo, "rest": rest }));
    let name = rest.rsplit('/').next().unwrap_or_default();
    let (binary, too_large, content) = match name {
        "missing.svg" => return StatusCode::NOT_FOUND.into_response(),
        "busy.svg" => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
        "photo.png" => (true, false, None),
        "vast.svg" => (false, true, None),
        "huge.svg" => (
            false,
            false,
            Some(format!("<svg>{}</svg>", " ".repeat(600_000))),
        ),
        "logo.svg" => (
            false,
            false,
            Some(r#"<svg width="20" height="10"/>"#.to_owned()),
        ),
        _ => (false, false, Some("pub fn ok() {}".to_owned())),
    };
    Json(json!({
        "ref": "staging",
        "commit": "1111111",
        "path": "src/lib.rs",
        "name": "lib.rs",
        "sha": "3333333",
        "size": 12,
        "binary": binary,
        "too_large": too_large,
        "lines": 1,
        "content": content
    }))
    .into_response()
}

#[derive(Deserialize)]
struct LogQ {
    limit: Option<usize>,
    skip: Option<usize>,
}

async fn list_commits(
    State(st): State<FakeState>,
    headers: HeaderMap,
    Path((repo, git_ref)): Path<(String, String)>,
    Query(q): Query<LogQ>,
) -> Json<Value> {
    record(
        &st,
        &headers,
        "commits",
        json!({ "repo": repo, "ref": git_ref, "limit": q.limit, "skip": q.skip }),
    );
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
        "commit": "aaaaaaa",
        "commits": [commit],
        "has_more": false
    }))
}

async fn get_commit(
    State(st): State<FakeState>,
    headers: HeaderMap,
    Path((repo, sha)): Path<(String, String)>,
) -> Json<Value> {
    record(&st, &headers, "commit", json!({ "repo": repo, "sha": sha }));
    let mut obj = sample_commit_json();
    if let Some(map) = obj.as_object_mut() {
        map.insert(
            "files".into(),
            json!([{
                "path": "src/lib.rs",
                "old_path": null,
                "status": "modified",
                "additions": 1,
                "deletions": 1,
                "binary": false
            }]),
        );
        map.insert(
            "stats".into(),
            json!({ "files_changed": 1, "additions": 1, "deletions": 1 }),
        );
        map.insert(
            "diff".into(),
            json!("diff --git a/src/lib.rs b/src/lib.rs\n--- a/src/lib.rs\n+++ b/src/lib.rs\n@@ -1 +1 @@\n-old\n+new\n"),
        );
        map.insert("diff_truncated".into(), json!(false));
    }
    Json(obj)
}

async fn compare(
    State(st): State<FakeState>,
    headers: HeaderMap,
    Path((repo, spec)): Path<(String, String)>,
) -> Json<Value> {
    record(
        &st,
        &headers,
        "compare",
        json!({ "repo": repo, "spec": spec }),
    );
    Json(json!({
        "base": "main",
        "head": "staging",
        "base_sha": "0000000",
        "head_sha": "aaaaaaa",
        "merge_base": "0000000",
        "three_dot": spec.contains("..."),
        "ahead_by": 1,
        "behind_by": 0,
        "commits": [sample_commit_json()],
        "files": [],
        "stats": { "files_changed": 1, "additions": 2, "deletions": 1 },
        "diff": "",
        "diff_truncated": false
    }))
}

#[derive(Deserialize)]
struct SearchQ {
    q: String,
    #[serde(rename = "ref")]
    git_ref: Option<String>,
    limit: Option<usize>,
}

async fn search_repo(
    State(st): State<FakeState>,
    headers: HeaderMap,
    Path(repo): Path<String>,
    Query(q): Query<SearchQ>,
) -> Json<Value> {
    record(
        &st,
        &headers,
        "search_repo",
        json!({ "repo": repo, "q": q.q, "ref": q.git_ref, "limit": q.limit }),
    );
    await_gate(&st, &format!("search_repo:{}", q.q)).await;
    Json(json!({
        "repo": repo,
        "ref": q.git_ref.unwrap_or_else(|| "staging".into()),
        "commit": "aaaaaaa",
        "query": q.q,
        "files": [{ "repo": repo, "path": "src/lib.rs" }],
        "matches": [{ "repo": repo, "path": "src/lib.rs", "line": 4, "text": "pub fn ok() {}" }],
        "truncated": false
    }))
}

async fn search_all(
    State(st): State<FakeState>,
    headers: HeaderMap,
    Query(q): Query<SearchQ>,
) -> Json<Value> {
    record(
        &st,
        &headers,
        "search_all",
        json!({ "q": q.q, "limit": q.limit }),
    );
    Json(json!({
        "query": q.q,
        "files": [{ "repo": "anvil-ui", "path": "src/lib.rs" }],
        "matches": [],
        "truncated": false,
        "repos_searched": 1,
        "repos_failed": []
    }))
}

async fn get_stats_default(
    State(st): State<FakeState>,
    headers: HeaderMap,
    Path(repo): Path<String>,
) -> Response {
    stats_response(&st, &headers, &repo, "staging")
}

async fn get_stats(
    State(st): State<FakeState>,
    headers: HeaderMap,
    Path((repo, git_ref)): Path<(String, String)>,
) -> Response {
    stats_response(&st, &headers, &repo, &git_ref)
}

fn stats_response(st: &FakeState, headers: &HeaderMap, repo: &str, git_ref: &str) -> Response {
    record(
        st,
        headers,
        "stats",
        json!({ "repo": repo, "ref": git_ref }),
    );
    if let Some(cut) = dropped(st, "stats") {
        return cut;
    }
    if st.rec.lock().unwrap().stats_404 {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "no stats" }))).into_response();
    }
    Json(json!({
        "ref": git_ref,
        "cached": true,
        "computed_at": 1_700_000_000,
        "version": 1,
        "commit": "aaaaaaa",
        "commit_time": 1_700_000_000,
        "files": 12,
        "skipped_files": 0,
        "loc": { "prod_loc": 500, "test_loc": 300, "docs_loc": 50, "config_loc": 20, "total_loc": 870, "test_pct": 37.5 },
        "languages": [{ "language": "Rust", "files": 10, "loc": 800, "bytes": 24000, "loc_pct": 92.0, "bytes_pct": 90.0 }],
        "largest_files": [{ "path": "src/http.rs", "language": "Rust", "loc": 300, "prod_loc": 250, "test_loc": 50 }],
        "hotspots_14d": [{ "path": "src/http.rs", "commits": 4, "last_commit_time": 1_700_000_000 }],
        "gatekeeper": { "ratchets": [], "baselines": [] },
        "checks": { "state": "pass", "total": 1, "passed": 1, "failed": 0, "skipped": 0, "pending": 0, "runs": [] }
    }))
    .into_response()
}

#[derive(Deserialize)]
struct OpenQ {
    open: Option<bool>,
}

async fn list_issues(
    State(st): State<FakeState>,
    headers: HeaderMap,
    Path(repo): Path<String>,
    Query(q): Query<OpenQ>,
) -> Json<Value> {
    record(
        &st,
        &headers,
        "issues",
        json!({ "repo": repo, "open": q.open }),
    );
    if q.open == Some(false) {
        Json(json!([
            sample_issue_json(&repo, 25, "open"),
            sample_issue_json(&repo, 24, "closed"),
        ]))
    } else {
        Json(json!([sample_issue_json(&repo, 25, "open")]))
    }
}

async fn get_issue(
    State(st): State<FakeState>,
    headers: HeaderMap,
    Path((repo, number)): Path<(String, u64)>,
) -> Json<Value> {
    record(
        &st,
        &headers,
        "issue",
        json!({ "repo": repo, "number": number }),
    );
    Json(sample_issue_json(&repo, number, "open"))
}

async fn create_issue(
    State(st): State<FakeState>,
    headers: HeaderMap,
    Path(repo): Path<String>,
    Json(body): Json<Value>,
) -> Json<Value> {
    record(&st, &headers, "create_issue", body.clone());
    let mut item = sample_issue_json(&repo, 28, "open");
    if let (Some(t), Some(map)) = (body.get("title"), item.as_object_mut()) {
        map.insert("title".into(), t.clone());
    }
    Json(item)
}

async fn update_issue(
    State(st): State<FakeState>,
    headers: HeaderMap,
    Path((repo, number)): Path<(String, u64)>,
    Json(body): Json<Value>,
) -> Json<Value> {
    record(&st, &headers, "update_issue", body.clone());
    let state = body.get("state").and_then(Value::as_str).unwrap_or("open");
    Json(sample_issue_json(&repo, number, state))
}

async fn list_comments(
    State(st): State<FakeState>,
    headers: HeaderMap,
    Path((repo, number)): Path<(String, u64)>,
) -> Json<Value> {
    record(
        &st,
        &headers,
        "comments",
        json!({ "repo": repo, "number": number }),
    );
    Json(json!([{
        "id": 1,
        "repo": repo,
        "number": number,
        "author": "dev",
        "body": "looks good",
        "created_at": 1_700_000_000
    }]))
}

async fn create_comment(
    State(st): State<FakeState>,
    headers: HeaderMap,
    Path((repo, number)): Path<(String, u64)>,
    Json(body): Json<Value>,
) -> Json<Value> {
    record(&st, &headers, "create_comment", body.clone());
    Json(json!({
        "id": 2,
        "repo": repo,
        "number": number,
        "author": body.get("author").and_then(Value::as_str).unwrap_or("ui"),
        "body": body.get("body").and_then(Value::as_str).unwrap_or(""),
        "created_at": 1_700_000_010
    }))
}

async fn list_prs(
    State(st): State<FakeState>,
    headers: HeaderMap,
    Path(repo): Path<String>,
    Query(q): Query<OpenQ>,
) -> Json<Value> {
    record(
        &st,
        &headers,
        "prs",
        json!({ "repo": repo, "open": q.open }),
    );
    let existing = st.rec.lock().unwrap().existing_promo_pr;
    if st.rec.lock().unwrap().draft_pr {
        let mut pr = sample_pr_json(&repo, 9, "staging", "main", "open", None);
        if let Some(fields) = pr.as_object_mut() {
            fields.insert("draft".to_owned(), json!(true));
        }
        Json(json!([pr]))
    } else if existing {
        Json(json!([
            sample_pr_json(&repo, 12, "staging", "main", "open", None),
            sample_pr_json(&repo, 9, "staging", "main", "open", None),
        ]))
    } else if q.open == Some(false) {
        Json(json!([
            sample_pr_json(&repo, 10, "drover/issue-25", "staging", "open", None),
            sample_pr_json(
                &repo,
                8,
                "drover/issue-20",
                "staging",
                "merged",
                Some("00001111")
            ),
        ]))
    } else {
        Json(json!([sample_pr_json(
            &repo,
            10,
            "drover/issue-25",
            "staging",
            "open",
            None
        )]))
    }
}

async fn get_pr(
    State(st): State<FakeState>,
    headers: HeaderMap,
    Path((repo, number)): Path<(String, u64)>,
) -> Json<Value> {
    record(
        &st,
        &headers,
        "pr",
        json!({ "repo": repo, "number": number }),
    );
    let mut pr = sample_pr_json(&repo, number, "drover/issue-25", "staging", "open", None);
    let rec = st.rec.lock().unwrap();
    if let Some(fields) = pr.as_object_mut() {
        fields.insert("draft".to_owned(), json!(rec.draft_pr));
        if let Some(head) = rec.live_head {
            fields.insert("head_sha".to_owned(), json!(head));
        }
        if let Some(base) = rec.pr_base {
            fields.insert("base_branch".to_owned(), json!(base));
        }
    }
    drop(rec);
    Json(pr)
}

async fn create_pr(
    State(st): State<FakeState>,
    headers: HeaderMap,
    Path(repo): Path<String>,
    Json(body): Json<Value>,
) -> Json<Value> {
    record(&st, &headers, "create_pr", body.clone());
    let head = body
        .get("head_branch")
        .and_then(Value::as_str)
        .unwrap_or("feat");
    let base = body
        .get("base_branch")
        .and_then(Value::as_str)
        .unwrap_or("staging");
    Json(sample_pr_json(&repo, 30, head, base, "open", None))
}

async fn update_pr(
    State(st): State<FakeState>,
    headers: HeaderMap,
    Path((repo, number)): Path<(String, u64)>,
    Json(body): Json<Value>,
) -> Json<Value> {
    record(&st, &headers, "update_pr", body.clone());
    let mut pr = sample_pr_json(&repo, number, "drover/issue-25", "staging", "open", None);
    if let (Some(t), Some(map)) = (body.get("title"), pr.as_object_mut()) {
        map.insert("title".into(), t.clone());
    }
    Json(pr)
}

async fn pr_diff(
    State(st): State<FakeState>,
    headers: HeaderMap,
    Path((repo, number)): Path<(String, u64)>,
) -> Json<Value> {
    record(
        &st,
        &headers,
        "pr_diff",
        json!({ "repo": repo, "number": number }),
    );
    Json(json!({
        "diff": "diff --git a/src/lib.rs b/src/lib.rs\n--- a/src/lib.rs\n+++ b/src/lib.rs\n@@ -1,2 +1,2 @@\n-old_fn()\n+new_fn()\n ok()\n"
    }))
}

async fn create_pr_comment(
    State(st): State<FakeState>,
    headers: HeaderMap,
    Path((repo, number)): Path<(String, u64)>,
    Json(body): Json<Value>,
) -> Json<Value> {
    record(&st, &headers, "create_pr_comment", body.clone());
    Json(json!({
        "id": 3,
        "repo": repo,
        "number": number,
        "author": body.get("author").and_then(Value::as_str).unwrap_or("ui"),
        "body": body.get("body").and_then(Value::as_str).unwrap_or(""),
        "created_at": 1_700_000_020,
        "file_path": body.get("file_path"),
        "line": body.get("line"),
        "side": body.get("side")
    }))
}

async fn merge_pr(
    State(st): State<FakeState>,
    headers: HeaderMap,
    Path((repo, number)): Path<(String, u64)>,
    Json(body): Json<Value>,
) -> Json<Value> {
    record(&st, &headers, "merge_pr", body);
    Json(sample_pr_json(
        &repo,
        number,
        "staging",
        "main",
        "merged",
        Some("fedcba9876543210"),
    ))
}

async fn merge_reviewed(
    State(st): State<FakeState>,
    headers: HeaderMap,
    Path((repo, number)): Path<(String, u64)>,
    Json(body): Json<Value>,
) -> Response {
    record(&st, &headers, "merge_reviewed", body);
    let refusal = {
        let mut rec = st.rec.lock().unwrap();
        if let Some(pushed) = rec.push_on_merge {
            rec.live_head = Some(pushed);
        }
        rec.merge_refusal
    };
    if let Some((status, message)) = refusal {
        return (status, Json(json!({ "error": message }))).into_response();
    }
    let merged = sample_pr_json(&repo, number, "feat", "staging", "merged", Some("fedcba98"));
    Json(merged).into_response()
}

async fn list_checks(
    State(st): State<FakeState>,
    headers: HeaderMap,
    Path((repo, sha)): Path<(String, String)>,
) -> Json<Value> {
    record(&st, &headers, "checks", json!({ "repo": repo, "sha": sha }));
    Json(json!([{
        "repo": repo,
        "sha": sha,
        "name": "gatekeeper",
        "state": "pass",
        "summary": "all green",
        "updated_at": 1_700_000_000
    }]))
}

async fn get_protection(
    State(st): State<FakeState>,
    headers: HeaderMap,
    Path(repo): Path<String>,
) -> Response {
    record(&st, &headers, "protection", json!({ "repo": repo }));
    if let Some(cut) = dropped(&st, "protection") {
        return cut;
    }
    let (plain_404, oversized_404) = {
        let guard = st.rec.lock().unwrap();
        (guard.protection_404, guard.protection_oversized_404)
    };
    if oversized_404 {
        return (StatusCode::NOT_FOUND, "x".repeat(4096)).into_response();
    }
    if plain_404 {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "not found" }))).into_response();
    }
    Json(json!({
        "repo": repo,
        "protected_branches": ["main", "master", "staging"],
        "require_checks": ["gatekeeper"],
        "owner_token_set": true,
        "reject_co_authored_by": false,
        "updated_at": 1_700_000_000
    }))
    .into_response()
}

async fn update_protection(
    State(st): State<FakeState>,
    headers: HeaderMap,
    Path(repo): Path<String>,
    Json(body): Json<Value>,
) -> Json<Value> {
    record(&st, &headers, "update_protection", body.clone());
    Json(json!({
        "repo": repo,
        "protected_branches": body.get("protected_branches").cloned().unwrap_or_else(|| json!(["main", "staging"])),
        "require_checks": body.get("require_checks").cloned().unwrap_or_else(|| json!(["gatekeeper"])),
        "owner_token_set": true,
        "reject_co_authored_by": body.get("reject_co_authored_by").and_then(Value::as_bool).unwrap_or(false),
        "updated_at": 1_700_000_050
    }))
}

async fn mirror_push(
    State(st): State<FakeState>,
    headers: HeaderMap,
    Path(_repo): Path<String>,
    Json(body): Json<Value>,
) -> Response {
    record(&st, &headers, "mirror_push", body);
    if st.rec.lock().unwrap().leak_refusal {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "mirror push refused — potential secret leak detected: .env; token.pem" })),
        )
            .into_response();
    }
    Json(json!({ "sha": "9999999" })).into_response()
}

fn sample_commit_json() -> Value {
    json!({
        "sha": "aaaaaaa000000000000000000000000000000000",
        "short_sha": "aaaaaaa",
        "parents": [],
        "author_name": "dev",
        "author_email": "dev@local",
        "author_time": 1_700_000_000,
        "committer_name": "dev",
        "committer_email": "dev@local",
        "committer_time": 1_700_000_000,
        "summary": "wave 1 commit",
        "body": ""
    })
}

fn sample_issue_json(repo: &str, number: u64, state: &str) -> Value {
    json!({
        "repo": repo,
        "number": number,
        "title": "wave 1",
        "body": "details",
        "state": state,
        "labels": ["native"],
        "created_at": 1_700_000_000,
        "updated_at": 1_700_000_000,
        "closed_at": null
    })
}

fn sample_pr_json(
    repo: &str,
    number: u64,
    head: &str,
    base: &str,
    state: &str,
    merge_sha: Option<&str>,
) -> Value {
    json!({
        "repo": repo,
        "number": number,
        "issue": 25,
        "head_branch": head,
        "base_branch": base,
        "title": "wave 1 pr",
        "body": "",
        "head_sha": "aaaaaaa",
        "state": state,
        "labels": [],
        "merge_sha": merge_sha,
        "created_at": 1_700_000_000,
        "updated_at": 1_700_000_000,
        "merged_at": merge_sha.map(|_| 1_700_000_100)
    })
}
