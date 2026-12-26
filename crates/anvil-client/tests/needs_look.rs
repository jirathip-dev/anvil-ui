use std::sync::{Arc, Mutex};

use anvil_client::{
    AnvilClient, AnvilStore, ClientConfig, FailingPr, NEEDS_LOOK_ROWS, NeedsLook, Route,
    StreamUpdate, needs_look,
};
use axum::extract::State;
use axum::http::{StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::{Json, Router};
use serde_json::{Value, json};
use tokio::net::TcpListener;

const OLD: &str = "1111111111111111111111111111111111111111";
const NEW: &str = "2222222222222222222222222222222222222222";

struct Forge {
    repos: usize,
    failed: Vec<(&'static str, u64)>,
    heads: Vec<&'static str>,
    refusal: Option<StatusCode>,
    asked: Vec<String>,
}

type Shared = Arc<Mutex<Forge>>;

async fn answer(State(forge): State<Shared>, uri: Uri) -> Response {
    let mut forge = forge.lock().unwrap();
    forge.asked.push(uri.path().to_owned());
    match uri.path() {
        "/api/v1/repos" => {
            let repo = |n| {
                json!({
                    "name": format!("repo-{n}"), "path": "", "default_branch": "main",
                    "branches": ["main"], "open_issues": 0, "open_prs": 1
                })
            };
            Json((0..forge.repos).map(repo).collect::<Vec<Value>>()).into_response()
        }
        "/api/v1/prs/failing" => match forge.refusal {
            Some(status) => {
                (status, Json(json!({ "error": "cannot read repo-3" }))).into_response()
            }
            None => Json(forge.failing()).into_response(),
        },
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

impl Forge {
    fn failing(&self) -> Vec<Value> {
        let checks_of = |head: &str| {
            let found = self.failed.iter().find(|(sha, _)| *sha == head);
            found.map_or(0, |(_, count)| *count)
        };
        let row = |(n, head): (usize, &&str)| {
            let count = checks_of(head);
            (count > 0).then(|| {
                json!({
                    "repo": format!("repo-{n}"), "number": n + 1, "title": "Fix ordering",
                    "head_branch": "fix/ordering", "base_branch": "staging", "head_sha": head,
                    "updated_at": 1_798_209_647, "failed_checks": count
                })
            })
        };
        self.heads.iter().enumerate().filter_map(row).collect()
    }
}

async fn forge(repos: usize, open: usize) -> (Shared, AnvilStore) {
    let shared = Arc::new(Mutex::new(Forge {
        repos,
        failed: vec![(OLD, 2)],
        heads: vec![OLD; open],
        refusal: None,
        asked: Vec::new(),
    }));
    let router = Router::new()
        .fallback(answer)
        .with_state(Arc::clone(&shared));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await });
    let client = AnvilClient::new(ClientConfig::new(url)).unwrap();
    (shared, AnvilStore::new(client))
}

fn pulls(store: &AnvilStore) -> Vec<FailingPr> {
    store.read_state(|s| s.failing_prs.data.clone().unwrap())
}

fn problem(store: &AnvilStore) -> Option<String> {
    store.read_state(|s| s.failing_prs.error.clone())
}

#[tokio::test]
async fn shows_five_rows_and_then_all_but_nothing_when_no_checks_failed() {
    for (open, summary, shown) in [
        (0, None, 0),
        (1, Some("2 failed checks"), 1),
        (5, Some("10 failed checks"), 5),
        (12, Some("24 failed checks"), 5),
    ] {
        let (_, store) = forge(12, open).await;
        store.refresh_failing_prs().await;
        assert_eq!(problem(&store), None);
        let pulls = pulls(&store);
        let look = needs_look(&pulls, false);
        assert_eq!(look.as_ref().map(|l| l.summary.as_str()), summary);
        assert_eq!(look.as_ref().map_or(0, |l| l.rows.len()), shown);
        assert_eq!(look.is_some_and(|l| l.has_more), open > NEEDS_LOOK_ROWS);

        let all = needs_look(&pulls, true);
        assert_eq!(all.as_ref().map(|l| l.summary.as_str()), summary);
        assert_eq!(all.as_ref().map_or(0, |l| l.rows.len()), open);
        assert!(!all.is_some_and(|l| l.has_more));
    }
}

#[tokio::test]
async fn a_row_names_its_repo_and_opens_the_pull_request() {
    let (shared, store) = forge(1, 1).await;
    shared.lock().unwrap().failed = vec![(OLD, 1)];
    store.refresh_failing_prs().await;
    let pulls = pulls(&store);
    let Some(NeedsLook { summary, rows, .. }) = needs_look(&pulls, false) else {
        panic!("one pull request needs a look");
    };
    assert_eq!(summary, "1 failed check");
    let row = rows.first().unwrap();
    assert_eq!(row.name(), "repo-0#1");
    assert_eq!(row.branches(), "fix/ordering → staging");
    assert_eq!(row.checks_mark().words.as_deref(), Some("1 failed"));
    assert_eq!(row.checks_mark().label, "Checks failed");
    assert!(matches!(row.route(), Route::PrDetail { repo, number: 1, .. } if repo == "repo-0"));
}

#[tokio::test]
async fn a_pull_request_leaves_when_a_new_commit_passes() {
    let (shared, store) = forge(1, 1).await;
    store.refresh_failing_prs().await;
    assert_eq!(pulls(&store).len(), 1);

    shared.lock().unwrap().heads = vec![NEW];
    store.dispatch(anvil_client::Action::StreamUpdateReceived(
        StreamUpdate::Tick,
    ));
    assert!(store.read_state(|s| s.failing_prs.stale));
    store.refresh_failing_prs().await;
    assert_eq!(needs_look(&pulls(&store), false), None);
}

#[tokio::test]
async fn the_number_of_requests_does_not_grow_with_the_repositories() {
    let mut counts = Vec::new();
    for repos in [1, 60] {
        let (shared, store) = forge(repos, repos).await;
        assert_eq!(store.refresh_repos().await.unwrap().len(), repos);
        store.refresh_failing_prs().await;
        assert_eq!(pulls(&store).len(), repos);
        counts.push(shared.lock().unwrap().asked.clone());
    }
    let once = ["/api/v1/repos", "/api/v1/prs/failing"];
    assert_eq!(counts, [once, once]);
}

#[tokio::test]
async fn a_failed_load_says_so_and_keeps_the_last_rows() {
    let (shared, store) = forge(1, 0).await;
    shared.lock().unwrap().refusal = Some(StatusCode::INTERNAL_SERVER_ERROR);
    store.refresh_failing_prs().await;
    assert!(store.read_state(|s| s.failing_prs.data.is_none() && !s.failing_prs.loading));
    let said = problem(&store).unwrap();
    assert!(said.starts_with("Failed checks could not be loaded"));
    assert!(said.contains("cannot read repo-3"), "{said}");
    assert_eq!(store.read_state(|s| s.last_error.clone()), None);

    {
        let mut forge = shared.lock().unwrap();
        forge.refusal = None;
        forge.heads = vec![OLD];
    }
    store.refresh_failing_prs().await;
    assert_eq!((pulls(&store).len(), problem(&store)), (1, None));

    shared.lock().unwrap().refusal = Some(StatusCode::NOT_FOUND);
    store.refresh_failing_prs().await;
    assert_eq!(pulls(&store).len(), 1);
    assert!(problem(&store).unwrap().contains("Update it"));
}
