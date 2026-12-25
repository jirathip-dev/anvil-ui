use std::collections::BTreeSet;
use std::time::Duration;

use anvil_client::{
    Action, AnvilClient, AnvilStore, AppState, BoundedCache, Capabilities, ClientConfig,
    CommitLogKey, ConnectionState, CreateIssueRequest, FetchTarget, MergeConfirmation,
    MirrorPushRequest, PullRequest, RepoState, SearchKey, SearchResult, StreamUpdate,
    UpdateProtectionRequest, reduce,
};
use tokio::sync::{mpsc, watch};

use crate::fake_server::{FakeServer, Recorded};

async fn assert_store_stream_ticks(store: &AnvilStore, server: &FakeServer) {
    let mut rev_rx = store.subscribe();
    let (cancel_tx, cancel_rx) = watch::channel(false);
    let (upd_tx, mut upd_rx) = mpsc::unbounded_channel();
    let stream_store = store.clone();
    let stream_task = tokio::spawn(async move {
        stream_store
            .run_stream(
                cancel_rx,
                |_| {},
                move |u| {
                    let _ = upd_tx.send(u).ok();
                },
            )
            .await
    });

    assert_eq!(
        tokio::time::timeout(Duration::from_secs(3), upd_rx.recv())
            .await
            .unwrap(),
        Some(StreamUpdate::Init)
    );
    server.send_tick();
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(3), upd_rx.recv())
            .await
            .unwrap(),
        Some(StreamUpdate::Tick)
    );

    let live_snap = store.snapshot();
    assert_eq!(live_snap.connection, ConnectionState::Live);
    assert_eq!(live_snap.stream_ticks, 1);
    assert!(
        live_snap
            .repo("anvil-ui")
            .unwrap()
            .commit_details
            .get("aaaaaaa")
            .is_some_and(|c| !c.stale)
    );
    assert!(*rev_rx.borrow_and_update() > 0);

    let _prev = cancel_tx.send_replace(true);
    let exit = tokio::time::timeout(Duration::from_secs(3), stream_task)
        .await
        .unwrap()
        .unwrap();
    assert!(exit.is_ok());
}

async fn assert_issue_and_pr_writes(store: &AnvilStore) {
    let created = store
        .create_issue(
            "anvil-ui",
            &CreateIssueRequest {
                title: "follow-up".into(),
                body: String::new(),
                labels: Vec::new(),
            },
        )
        .await
        .unwrap();
    assert_eq!(created.number, 28);
    let after_create = store.snapshot();
    assert!(after_create.repos.stale);
    let repo_after = after_create.repo("anvil-ui").unwrap();
    assert!(repo_after.issues.open.stale);
    assert!(repo_after.issues.all.stale);
    assert!(
        repo_after
            .issue_details
            .get(&28)
            .is_some_and(|d| !d.issue.stale)
    );

    let confirm = MergeConfirmation::build("staging", "", None).unwrap();
    let _ = store
        .merge_pr("anvil-ui", 10, "aaaaaaa", &confirm)
        .await
        .unwrap();
    let after_merge = store.snapshot();
    let repo_merged = after_merge.repo("anvil-ui").unwrap();
    let merged = repo_merged.pr_details.get(&10).unwrap();
    assert_eq!(
        merged.pr.data.as_ref().map(|p| p.state.as_str()),
        Some("merged")
    );
    assert!(repo_merged.checks.get("aaaaaaa").is_some_and(|c| c.stale));
}

async fn assert_protection_and_mirror_writes(store: &AnvilStore) {
    let _ = store
        .update_protection(
            "anvil-ui",
            &UpdateProtectionRequest {
                reject_co_authored_by: Some(true),
                ..UpdateProtectionRequest::default()
            },
        )
        .await
        .unwrap();
    let _ = store
        .mirror_push(
            "anvil-ui",
            &MirrorPushRequest {
                remote_url: "git@example.com:a/b.git".into(),
                branch: "main".into(),
            },
        )
        .await
        .unwrap();
    assert!(store.read_state(|s| {
        s.repo("anvil-ui")
            .and_then(|r| r.protection.data.as_ref())
            .is_some_and(|p| p.reject_co_authored_by)
    }));
}

#[tokio::test]
async fn store_updates_state_across_reads_mutations_and_sse_ticks() {
    let server = FakeServer::start().await;
    let client = AnvilClient::new(ClientConfig::new(&server.url)).unwrap();
    let store = AnvilStore::new(client);

    assert_eq!(store.refresh_repos().await.unwrap().len(), 1);
    let caps = store.detect_capabilities().await;
    assert!(caps.supports_browse() && caps.supports_protection() && caps.supports_stats());

    let _ = store.dispatch(Action::SelectRepo(Some("anvil-ui".into())));
    let _ = store.load_issues("anvil-ui", true).await.unwrap();
    let _ = store.load_pr("anvil-ui", 10).await.unwrap();
    let _ = store.load_pr_diff("anvil-ui", 10).await.unwrap();
    let _ = store.load_checks("anvil-ui", "aaaaaaa").await.unwrap();
    let _ = store.load_commit("anvil-ui", "aaaaaaa").await.unwrap();

    let snap = store.snapshot();
    assert_eq!(snap.selected_repo.as_deref(), Some("anvil-ui"));
    let repo = snap.repo("anvil-ui").unwrap();
    assert_eq!(repo.active_issues().data.as_ref().map(Vec::len), Some(1));
    assert!(!repo.active_issues().stale);
    let pr_detail = repo.pr_details.get(&10).unwrap();
    assert_eq!(pr_detail.diff_files.len(), 1);
    assert_eq!(
        repo.checks
            .get("aaaaaaa")
            .and_then(|c| c.data.as_ref())
            .map(Vec::len),
        Some(1)
    );
    assert!(repo.commit_details.get("aaaaaaa").is_some_and(|c| !c.stale));

    assert_issue_and_pr_writes(&store).await;
    assert_protection_and_mirror_writes(&store).await;
    assert_store_stream_ticks(&store, &server).await;
}

fn optional_support(caps: &Capabilities) -> [bool; 3] {
    [
        caps.supports_browse(),
        caps.supports_protection(),
        caps.supports_stats(),
    ]
}

fn store_for(server: &FakeServer) -> AnvilStore {
    let mut config = ClientConfig::new(&server.url);
    config.retry_base_ms = 50;
    AnvilStore::new(AnvilClient::new(config).unwrap())
}

#[tokio::test]
async fn cold_store_detects_probed_capabilities_on_the_first_call() {
    let server = FakeServer::start().await;
    let store = store_for(&server);
    assert!(store.read_state(|s| s.repos.data.is_none()));

    let caps = store.detect_capabilities().await;
    assert_eq!(optional_support(&caps), [true; 3]);
    assert!(caps.is_settled() && !caps.is_listed());
    assert_eq!(store.read_state(|s| s.capabilities.clone()), caps);
}

#[tokio::test]
async fn failed_capability_checks_keep_known_support_until_one_succeeds() {
    let server = FakeServer::start().await;
    let store = store_for(&server);
    store.detect_capabilities().await;
    store.refresh_repos().await.unwrap();

    for dropped in [
        BTreeSet::from(["branches", "protection", "stats"]),
        BTreeSet::from(["health", "repos", "branches", "protection", "stats"]),
    ] {
        server.state.rec.lock().unwrap().dropped = dropped;
        let caps = store.detect_capabilities().await;
        assert_eq!(optional_support(&caps), [true; 3]);
        assert!(!caps.is_settled());
    }

    {
        let mut rec = server.state.rec.lock().unwrap();
        rec.dropped.clear();
        rec.protection_404 = true;
        rec.stats_404 = true;
    }
    let caps = store.detect_capabilities().await;
    assert_eq!(optional_support(&caps), [true, false, false]);
    assert!(caps.is_settled());
}

#[tokio::test]
async fn empty_repo_list_leaves_capabilities_unknown() {
    let server = FakeServer::start_with(Recorded {
        no_repos: true,
        ..Recorded::default()
    })
    .await;
    let store = store_for(&server);
    assert_eq!(store.refresh_repos().await.unwrap().len(), 0);
    let caps = store.detect_capabilities().await;
    assert_eq!(optional_support(&caps), [false; 3]);
    assert!(!caps.is_settled());

    server.state.rec.lock().unwrap().no_repos = false;
    let caps = store.detect_capabilities().await;
    assert_eq!(optional_support(&caps), [true; 3]);
}

#[tokio::test]
async fn server_without_optional_routes_hides_them() {
    let server = FakeServer::start_with(Recorded {
        browse_404: true,
        protection_404: true,
        stats_404: true,
        ..Recorded::default()
    })
    .await;
    let store = store_for(&server);
    let known = Capabilities::new(["browse", "protection", "stats"], false);
    store.dispatch(Action::CapabilitiesDetected(known));

    let caps = store.detect_capabilities().await;
    assert_eq!(optional_support(&caps), [false; 3]);
    assert!(caps.is_settled());
}

#[tokio::test]
async fn live_stream_rechecks_unknown_capabilities_until_settled() {
    let server = FakeServer::start_with(Recorded {
        dropped: BTreeSet::from(["repos"]),
        ..Recorded::default()
    })
    .await;
    let store = store_for(&server);
    assert!(!store.detect_capabilities().await.is_settled());
    server.state.rec.lock().unwrap().dropped.clear();

    let mut revisions = store.subscribe();
    let (cancel_tx, cancel_rx) = watch::channel(false);
    let stream = tokio::spawn({
        let store = store.clone();
        async move { store.run_stream(cancel_rx, |_| {}, |_| {}).await }
    });
    tokio::time::timeout(Duration::from_secs(5), async {
        while !store.read_state(|s| s.capabilities.is_settled()) {
            revisions.changed().await.unwrap();
        }
    })
    .await
    .unwrap();
    assert_eq!(
        store.read_state(|s| optional_support(&s.capabilities)),
        [true; 3]
    );

    let _prev = cancel_tx.send_replace(true);
    assert!(stream.await.unwrap().is_ok());
}

#[tokio::test]
async fn dropped_async_fetch_clears_loading_flag() {
    let server = FakeServer::start().await;
    let (entered, _release) = server.gate("repos");
    let client = AnvilClient::new(ClientConfig::new(&server.url)).unwrap();
    let store = AnvilStore::new(client);

    let inflight = tokio::spawn({
        let store = store.clone();
        async move { store.refresh_repos().await }
    });
    tokio::time::timeout(Duration::from_secs(3), entered.notified())
        .await
        .unwrap();
    assert!(store.read_state(|s| s.repos.loading));

    inflight.abort();
    assert!(inflight.await.is_err());
    assert!(!store.read_state(|s| s.repos.loading));
    assert!(store.read_state(|s| s.repos.stale));
}

#[tokio::test]
async fn out_of_order_search_replies_keep_latest_query_active_and_fresh() {
    let server = FakeServer::start().await;
    let (foo_entered, foo_release) = server.gate("search_repo:foo");
    let client = AnvilClient::new(ClientConfig::new(&server.url)).unwrap();
    let store = AnvilStore::new(client);

    let slow_foo = tokio::spawn({
        let store = store.clone();
        async move { store.search_repo("anvil-ui", "foo", None, None).await }
    });
    tokio::time::timeout(Duration::from_secs(3), foo_entered.notified())
        .await
        .unwrap();

    let _ = store
        .search_repo("anvil-ui", "foobar", None, None)
        .await
        .unwrap();
    foo_release.send(()).unwrap();
    let _ = slow_foo.await.unwrap().unwrap();

    let active_query = store.read_state(|s| match s.active_search() {
        Some(slot) if !slot.stale && !slot.loading => match slot.data.as_ref() {
            Some(SearchResult::Repo(r)) => Some(r.query.clone()),
            _ => None,
        },
        _ => None,
    });
    assert_eq!(active_query.as_deref(), Some("foobar"));

    let foo_key = SearchKey {
        repo: Some("anvil-ui".into()),
        query: "foo".into(),
        git_ref: None,
        limit: None,
    };
    assert!(store.read_state(|s| s.searches.contains_key(&foo_key)));
}

#[tokio::test]
async fn overlapping_same_slot_fetches_ignore_stale_reply() {
    let server = FakeServer::start().await;
    let (first_entered, first_release) = server.gate("repos");
    let client = AnvilClient::new(ClientConfig::new(&server.url)).unwrap();
    let store = AnvilStore::new(client);

    let first = tokio::spawn({
        let store = store.clone();
        async move { store.refresh_repos().await }
    });
    tokio::time::timeout(Duration::from_secs(3), first_entered.notified())
        .await
        .unwrap();

    let second = store.refresh_repos().await.unwrap();
    assert_eq!(second.first().map(|r| r.open_issues), Some(2));

    first_release.send(()).unwrap();
    let first_res = first.await.unwrap().unwrap();
    assert_eq!(first_res.first().map(|r| r.open_issues), Some(1));

    let stored = store.read_state(|s| {
        (
            s.repos.loading,
            s.repos.stale,
            s.repos
                .data
                .as_ref()
                .and_then(|v| v.first())
                .map(|r| r.open_issues),
        )
    });
    assert_eq!(stored, (false, false, Some(2)));
}

#[tokio::test]
async fn cache_keys_isolate_open_all_filters_and_commit_pages() {
    let server = FakeServer::start().await;
    let client = AnvilClient::new(ClientConfig::new(&server.url)).unwrap();
    let store = AnvilStore::new(client);

    let _ = store.load_issues("anvil-ui", true).await.unwrap();
    let _ = store.load_issues("anvil-ui", false).await.unwrap();
    let _ = store.load_prs("anvil-ui", true).await.unwrap();
    let _ = store.load_prs("anvil-ui", false).await.unwrap();
    let _ = store
        .load_commits("anvil-ui", "staging", 0, 20)
        .await
        .unwrap();
    let _ = store
        .load_commits("anvil-ui", "staging", 20, 20)
        .await
        .unwrap();

    store.read_state(|s| {
        let repo = s.repo("anvil-ui").unwrap();
        assert_eq!(repo.issues.open.data.as_ref().map(Vec::len), Some(1));
        assert_eq!(repo.issues.all.data.as_ref().map(Vec::len), Some(2));
        assert_eq!(repo.prs.open.data.as_ref().map(Vec::len), Some(1));
        assert_eq!(repo.prs.all.data.as_ref().map(Vec::len), Some(2));

        let page = |skip| {
            let key = CommitLogKey {
                git_ref: "staging".into(),
                skip,
                limit: 20,
            };
            repo.commits
                .get(&key)
                .and_then(|c| c.data.as_ref())
                .and_then(|log| log.commits.first())
                .map(|c| c.summary.as_str())
        };
        assert_eq!(page(0), Some("skip=0 limit=20"));
        assert_eq!(page(20), Some("skip=20 limit=20"));
    });
}

#[tokio::test]
async fn cache_keys_isolate_event_scopes_and_commit_sha_checks() {
    let server = FakeServer::start().await;
    let client = AnvilClient::new(ClientConfig::new(&server.url)).unwrap();
    let store = AnvilStore::new(client);

    let _ = store.refresh_events(None, 50).await.unwrap();
    let _ = store.refresh_events(Some("anvil-ui"), 25).await.unwrap();
    let _ = store.load_checks("anvil-ui", "sha-1").await.unwrap();
    let _ = store.load_checks("anvil-ui", "sha-2").await.unwrap();

    store.read_state(|s| {
        let global_seq = s
            .global_events()
            .and_then(|e| e.data.as_ref())
            .and_then(|v| v.first())
            .map(|e| e.seq);
        let repo_seq = s
            .events_for(Some("anvil-ui"), 25)
            .and_then(|e| e.data.as_ref())
            .and_then(|v| v.first())
            .map(|e| e.seq);
        assert_eq!(global_seq, Some(42));
        assert_eq!(repo_seq, Some(99));

        let repo = s.repo("anvil-ui").unwrap();
        let check_sha = |sha| {
            repo.checks
                .get(sha)
                .and_then(|c| c.data.as_ref())
                .and_then(|v| v.first())
                .map(|r| r.sha.as_str())
        };
        assert_eq!(check_sha("sha-1"), Some("sha-1"));
        assert_eq!(check_sha("sha-2"), Some("sha-2"));
    });
}

#[tokio::test]
async fn cache_keys_isolate_default_stats_from_explicit_head_ref() {
    let server = FakeServer::start().await;
    let client = AnvilClient::new(ClientConfig::new(&server.url)).unwrap();
    let store = AnvilStore::new(client);

    let _ = store.load_stats("anvil-ui", None).await.unwrap();
    let _ = store.load_stats("anvil-ui", Some("HEAD")).await.unwrap();

    store.read_state(|s| {
        let repo = s.repo("anvil-ui").unwrap();
        let default_ref = repo
            .stats
            .get("")
            .and_then(|entry| entry.data.as_ref())
            .map(|stats| stats.git_ref.as_str());
        let head_ref = repo
            .stats
            .get("HEAD")
            .and_then(|entry| entry.data.as_ref())
            .map(|stats| stats.git_ref.as_str());
        assert_eq!(default_ref, Some("staging"));
        assert_eq!(head_ref, Some("HEAD"));
    });
}

fn assert_repo_caches_after_merge(repo: &RepoState) {
    assert!(repo.branches.stale);
    assert!(repo.issues.open.stale);
    assert!(repo.prs.open.stale);
    assert!(repo.checks.peek("aaaaaaa").is_some_and(|c| c.stale));
    assert!(repo.trees.peek("staging").is_some_and(|t| t.stale));
    assert!(
        repo.blobs
            .peek("staging/README.md")
            .is_some_and(|b| b.stale)
    );
    let commit_key = CommitLogKey {
        git_ref: "staging".into(),
        skip: 0,
        limit: 20,
    };
    assert!(repo.commits.peek(&commit_key).is_some_and(|c| c.stale));
    assert!(
        repo.compares
            .peek("main...staging")
            .is_some_and(|c| c.stale)
    );
    assert!(repo.stats.peek("").is_some_and(|st| st.stale));

    let detail = repo.pr_details.peek(&10).unwrap();
    assert!(!detail.pr.stale);
    assert_eq!(
        detail.pr.data.as_ref().map(|p| p.state.as_str()),
        Some("merged")
    );
    assert!(detail.diff_raw.stale);
    assert!(detail.comments.stale);
    assert!(
        repo.commit_details
            .peek("aaaaaaa")
            .is_some_and(|c| !c.stale && c.immutable)
    );
}

#[tokio::test]
async fn merge_pr_marks_repo_mutable_caches_stale_and_keeps_immutable_commits_fresh() {
    let server = FakeServer::start().await;
    let client = AnvilClient::new(ClientConfig::new(&server.url)).unwrap();
    let store = AnvilStore::new(client);

    let _ = store.refresh_repos().await.unwrap();
    let _ = store.load_branches("anvil-ui").await.unwrap();
    let _ = store.load_issues("anvil-ui", true).await.unwrap();
    let _ = store.load_prs("anvil-ui", true).await.unwrap();
    let _ = store.load_pr("anvil-ui", 10).await.unwrap();
    let _ = store.load_pr_diff("anvil-ui", 10).await.unwrap();
    let _ = store.load_pr_comments("anvil-ui", 10).await.unwrap();
    let _ = store.load_checks("anvil-ui", "aaaaaaa").await.unwrap();
    let _ = store.load_tree("anvil-ui", "staging").await.unwrap();
    let _ = store
        .load_blob("anvil-ui", "staging/README.md")
        .await
        .unwrap();
    let _ = store
        .load_commits("anvil-ui", "staging", 0, 20)
        .await
        .unwrap();
    let _ = store.load_commit("anvil-ui", "aaaaaaa").await.unwrap();
    let _ = store
        .load_compare("anvil-ui", "main", "staging", true)
        .await
        .unwrap();
    let _ = store.load_stats("anvil-ui", None).await.unwrap();
    let _ = store
        .search_repo("anvil-ui", "foo", None, None)
        .await
        .unwrap();

    let confirm = MergeConfirmation::build("staging", "", None).unwrap();
    let _ = store
        .merge_pr("anvil-ui", 10, "aaaaaaa", &confirm)
        .await
        .unwrap();

    store.read_state(|s| {
        assert!(s.repos.stale);
        let search_key = SearchKey {
            repo: Some("anvil-ui".into()),
            query: "foo".into(),
            git_ref: None,
            limit: None,
        };
        assert!(s.searches.peek(&search_key).is_some_and(|e| e.stale));
        assert_repo_caches_after_merge(s.repo("anvil-ui").unwrap());
    });
}

fn sample_pr(number: u64) -> PullRequest {
    PullRequest {
        draft: false,
        repo: "demo".into(),
        number,
        issue: None,
        title: format!("PR #{number}"),
        body: String::new(),
        state: "open".into(),
        head_branch: format!("feat-{number}"),
        base_branch: "staging".into(),
        head_sha: format!("sha-{number}"),
        merge_sha: None,
        labels: Vec::new(),
        created_at: 1,
        updated_at: 1,
        merged_at: None,
    }
}

#[test]
fn pr_detail_entries_pin_past_cap_while_loading_and_evict_when_finished() {
    let mut state = AppState::default();
    let repo_state = RepoState {
        pr_details: BoundedCache::with_cap(2),
        ..RepoState::default()
    };
    let _ = state.repo_states.insert("demo".into(), repo_state);

    for number in [1u64, 2, 3] {
        let _ = reduce(
            &mut state,
            Action::FetchStarted {
                target: FetchTarget::PrDetail {
                    repo: "demo".into(),
                    number,
                },
            },
        );
    }
    let v1 = state
        .repo("demo")
        .unwrap()
        .pr_details
        .peek(&1)
        .unwrap()
        .pr
        .version;
    assert_eq!(state.repo("demo").unwrap().pr_details.len(), 3);

    let _ = reduce(
        &mut state,
        Action::PrDetailLoaded {
            repo: "demo".into(),
            number: 1,
            version: v1,
            result: Ok(sample_pr(1)),
        },
    );
    let repo = state.repo("demo").unwrap();
    assert_eq!(repo.pr_details.len(), 2);
    assert!(!repo.pr_details.contains_key(&1));
    assert!(repo.pr_details.contains_key(&2));
    assert!(repo.pr_details.contains_key(&3));
}

#[test]
fn issue_detail_entries_pin_past_cap_and_evict_when_cancelled() {
    let mut state = AppState::default();
    let repo_state = RepoState {
        issue_details: BoundedCache::with_cap(2),
        ..RepoState::default()
    };
    let _ = state.repo_states.insert("demo".into(), repo_state);

    for number in [10u64, 11, 12] {
        let _ = reduce(
            &mut state,
            Action::FetchStarted {
                target: FetchTarget::IssueDetail {
                    repo: "demo".into(),
                    number,
                },
            },
        );
    }
    let v10 = state
        .repo("demo")
        .unwrap()
        .issue_details
        .peek(&10)
        .unwrap()
        .issue
        .version;
    assert_eq!(state.repo("demo").unwrap().issue_details.len(), 3);
    let _ = reduce(
        &mut state,
        Action::FetchCancelled {
            target: FetchTarget::IssueDetail {
                repo: "demo".into(),
                number: 10,
            },
            version: v10,
        },
    );
    let repo = state.repo("demo").unwrap();
    assert_eq!(repo.issue_details.len(), 2);
    assert!(!repo.issue_details.contains_key(&10));
    assert!(repo.issue_details.contains_key(&11));
    assert!(repo.issue_details.contains_key(&12));
}

#[test]
fn cancel_cached_evicts_over_cap_entries_without_promoting_cancelled_key() {
    let mut state = AppState::default();
    let repo_state = RepoState {
        trees: BoundedCache::with_cap(2),
        ..RepoState::default()
    };
    let _ = state.repo_states.insert("demo".into(), repo_state);

    for key in ["t0", "t1", "t2"] {
        let _ = reduce(
            &mut state,
            Action::FetchStarted {
                target: FetchTarget::Tree {
                    repo: "demo".into(),
                    key: key.into(),
                },
            },
        );
    }
    assert_eq!(state.repo("demo").unwrap().trees.len(), 3);
    let v0 = state
        .repo("demo")
        .unwrap()
        .trees
        .peek("t0")
        .unwrap()
        .version;

    let _ = reduce(
        &mut state,
        Action::FetchCancelled {
            target: FetchTarget::Tree {
                repo: "demo".into(),
                key: "t0".into(),
            },
            version: v0,
        },
    );
    let repo = state.repo("demo").unwrap();
    assert_eq!(repo.trees.len(), 2);
    assert!(!repo.trees.contains_key("t0"));
    assert!(repo.trees.contains_key("t1"));
    assert!(repo.trees.contains_key("t2"));
}

#[tokio::test]
async fn store_subscribe_is_monotonic_and_skips_no_op_dispatches() {
    let server = FakeServer::start().await;
    let client = AnvilClient::new(ClientConfig::new(&server.url)).unwrap();
    let store = AnvilStore::new(client);
    let mut rev_rx = store.subscribe();
    assert_eq!(*rev_rx.borrow_and_update(), 0);

    let _ = store.dispatch(Action::StreamUpdateReceived(StreamUpdate::Unknown {
        event: "noop".into(),
        data: String::new(),
    }));
    let _ = store.dispatch(Action::SelectRepo(None));
    let _ = store.dispatch(Action::ClearError);
    assert!(!rev_rx.has_changed().unwrap());
    assert_eq!(store.read_state(|s| s.revision), 0);

    let watch_task = tokio::spawn(async move {
        let mut seen = Vec::new();
        let mut last = 0u64;
        while rev_rx.changed().await.is_ok() {
            let next = *rev_rx.borrow_and_update();
            assert!(next > last, "revision regressed: {next} <= {last}");
            last = next;
            seen.push(next);
            if next >= 64 {
                break;
            }
        }
        seen
    });

    let mut handles = Vec::new();
    for i in 0..64u64 {
        let store = store.clone();
        handles.push(tokio::spawn(async move {
            let _ = store.dispatch(Action::ErrorRaised(format!("err-{i}")));
        }));
    }
    for handle in handles {
        handle.await.unwrap();
    }

    let seen = tokio::time::timeout(Duration::from_secs(3), watch_task)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(seen.last().copied(), Some(64));
    assert_eq!(store.read_state(|s| s.revision), 64);
}
