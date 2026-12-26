use anvil_client::{
    Action, AnvilClient, AnvilStore, ClientConfig, ClientError, MergeConfirmation, PullRequest,
};
use axum::http::StatusCode;
use serde_json::{Value, json};

use crate::fake_server::{FakeServer, Recorded};

const SHOWN: &str = "1111111111111111111111111111111111111111";
const PUSHED: &str = "2222222222222222222222222222222222222222";
const HEAD_CHANGED: &str = "PR head changed since review or checks, refresh before merging";

fn at_shown_head() -> Recorded {
    Recorded {
        live_head: Some(SHOWN),
        ..Recorded::default()
    }
}

fn refusing(status: StatusCode, message: &'static str) -> Recorded {
    Recorded {
        merge_refusal: Some((status, message)),
        ..at_shown_head()
    }
}

async fn merge(server: &FakeServer, base: &str) -> Result<PullRequest, ClientError> {
    let client = AnvilClient::new(ClientConfig::new(&server.url))?;
    let confirmation = MergeConfirmation::build(base, base, Some("mira".into()))?;
    client.merge_pr("demo", 10, SHOWN, &confirmation).await
}

fn merge_posts(server: &FakeServer) -> Vec<(String, Value)> {
    let recorded = server.state.rec.lock().unwrap();
    recorded
        .requests
        .iter()
        .filter(|(kind, _)| kind.starts_with("merge"))
        .cloned()
        .collect()
}

fn reviewed_post() -> (String, Value) {
    let body = json!({ "expected_head": SHOWN, "actor": "mira" });
    ("merge_reviewed".into(), body)
}

#[tokio::test]
async fn unchanged_head_merges_through_the_reviewed_route() {
    let server = FakeServer::start_with(at_shown_head()).await;
    assert_eq!(merge(&server, "staging").await.unwrap().state, "merged");
    assert_eq!(merge_posts(&server), vec![reviewed_post()]);
}

#[tokio::test]
async fn push_after_the_sheet_opened_stops_the_merge_on_every_base() {
    for base in ["staging", "main", "master"] {
        let server = FakeServer::start_with(Recorded {
            live_head: Some(PUSHED),
            pr_base: Some(base),
            ..Recorded::default()
        })
        .await;
        assert_eq!(merge(&server, base).await, Err(ClientError::HeadChanged));
        assert_eq!(merge_posts(&server), vec![], "{base}");
    }
}

#[tokio::test]
async fn push_racing_the_request_is_refused_and_never_falls_back() {
    let server = FakeServer::start_with(Recorded {
        push_on_merge: Some(PUSHED),
        ..refusing(StatusCode::CONFLICT, HEAD_CHANGED)
    })
    .await;
    assert_eq!(
        merge(&server, "staging").await,
        Err(ClientError::HeadChanged)
    );
    assert_eq!(merge_posts(&server), vec![reviewed_post()]);
}

#[tokio::test]
async fn older_server_without_the_reviewed_route_falls_back() {
    let server = FakeServer::start_with(refusing(StatusCode::NOT_FOUND, "not found")).await;
    assert_eq!(merge(&server, "staging").await.unwrap().state, "merged");
    let legacy = ("merge_pr".to_owned(), json!({ "actor": "mira" }));
    assert_eq!(merge_posts(&server), vec![reviewed_post(), legacy]);
}

#[tokio::test]
async fn other_refusals_keep_the_server_reason_and_never_fall_back() {
    for (status, reason) in [
        (StatusCode::CONFLICT, "merge conflicts in f.txt"),
        (StatusCode::BAD_REQUEST, "checks: drover/checks=missing"),
        (StatusCode::INTERNAL_SERVER_ERROR, "disk error"),
    ] {
        let server = FakeServer::start_with(refusing(status, reason)).await;
        let expected = ClientError::Http {
            status: status.as_u16(),
            message: reason.into(),
        };
        assert_eq!(merge(&server, "staging").await, Err(expected));
        assert_eq!(merge_posts(&server), vec![reviewed_post()]);
    }
}

#[tokio::test]
async fn protected_base_merges_an_unchanged_head_with_the_typed_confirmation() {
    let server = FakeServer::start_with(Recorded {
        pr_base: Some("main"),
        ..at_shown_head()
    })
    .await;
    assert_eq!(merge(&server, "main").await.unwrap().state, "merged");
    let body = json!({ "actor": "mira", "allow_main": true });
    assert_eq!(merge_posts(&server), vec![("merge_pr".to_owned(), body)]);
}

#[tokio::test]
async fn missing_shown_head_is_rejected_before_any_merge() {
    let server = FakeServer::start_with(at_shown_head()).await;
    let client = AnvilClient::new(ClientConfig::new(&server.url)).unwrap();
    let confirmation = MergeConfirmation::build("staging", "", None).unwrap();
    let refused = client.merge_pr("demo", 10, "", &confirmation).await;
    assert!(matches!(refused, Err(ClientError::InvalidInput { .. })));
    assert_eq!(merge_posts(&server), vec![]);
}

#[tokio::test]
async fn refused_merge_marks_the_shown_pull_request_stale() {
    let server = FakeServer::start_with(at_shown_head()).await;
    let store = AnvilStore::new(AnvilClient::new(ClientConfig::new(&server.url)).unwrap());
    store.load_pr("demo", 10).await.unwrap();
    store.load_pr_diff("demo", 10).await.unwrap();
    store.dispatch(Action::FailingPrsLoaded {
        version: 0,
        result: Ok(Vec::new()),
    });
    assert!(store.read_state(|s| !s.failing_prs.stale));
    server.state.rec.lock().unwrap().live_head = Some(PUSHED);

    let confirmation = MergeConfirmation::build("staging", "", None).unwrap();
    let refused = store.merge_pr("demo", 10, SHOWN, &confirmation).await;
    assert_eq!(refused, Err(ClientError::HeadChanged));
    store.read_state(|s| {
        let detail = s.repo("demo").unwrap().pr_details.peek(&10).unwrap();
        assert!(detail.pr.stale && detail.diff_raw.stale && s.failing_prs.stale);
        assert_eq!(detail.pr.data.as_ref().unwrap().head_sha, SHOWN);
    });
    assert_eq!(store.load_pr("demo", 10).await.unwrap().head_sha, PUSHED);
}
