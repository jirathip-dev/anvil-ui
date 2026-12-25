use axum::Json;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};

use super::{FakeState, dropped, record, sample_commit_json};

pub(super) async fn compare(
    State(st): State<FakeState>,
    headers: HeaderMap,
    Path((repo, spec)): Path<(String, String)>,
) -> Response {
    record(
        &st,
        &headers,
        "compare",
        json!({ "repo": repo, "spec": spec }),
    );
    if let Some(cut) = dropped(&st, "compare") {
        return cut;
    }
    let mut reply = json!({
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
    });
    let changes = st.rec.lock().unwrap().compares.get(&spec).cloned();
    if let (Some(reply), Some(Value::Object(changes))) = (reply.as_object_mut(), changes) {
        reply.extend(changes);
    }
    Json(reply).into_response()
}
