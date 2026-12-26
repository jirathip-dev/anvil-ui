use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anvil_client::{
    Action, AnvilClient, AnvilStore, Capabilities, ClientConfig, ConnectionState, FetchTarget,
    LiveRefresh, Moved, RunningLoads, StreamRefreshTracker, StreamUpdate,
};
use axum::http::StatusCode;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinSet;

use crate::fake_server::FakeServer;

const TICKS: u32 = 50;

fn client_for(url: &str) -> AnvilClient {
    AnvilClient::new(ClientConfig::new(url)).unwrap()
}

fn requests(server: &FakeServer, key: &str) -> usize {
    let rec = server.state.rec.lock().unwrap();
    rec.requests.iter().filter(|(name, _)| name == key).count()
}

fn drop_replies(server: &FakeServer, key: &'static str, down: bool) {
    let mut rec = server.state.rec.lock().unwrap();
    if down {
        rec.dropped.insert(key);
    } else {
        rec.dropped.remove(key);
    }
}

fn tree() -> FetchTarget {
    FetchTarget::Tree {
        repo: "anvil-ui".into(),
        key: "staging/crates".into(),
    }
}

#[tokio::test(start_paused = true)]
async fn fifty_ticks_in_a_second_share_a_few_refreshes_that_all_finish() {
    let live = LiveRefresh::default();
    let counts = Arc::new((AtomicUsize::new(0), AtomicUsize::new(0)));
    let mut clock = tokio::time::interval(Duration::from_secs(1) / TICKS);
    let mut runs = JoinSet::new();
    for _ in 0..TICKS {
        clock.tick().await;
        let (live, counts) = (live.clone(), Arc::clone(&counts));
        runs.spawn(async move {
            live.run(|| async {
                counts.0.fetch_add(1, Ordering::SeqCst);
                tokio::task::yield_now().await;
                counts.1.fetch_add(1, Ordering::SeqCst);
            })
            .await;
        });
    }
    while let Some(run) = runs.join_next().await {
        run.unwrap();
    }

    let started = counts.0.load(Ordering::SeqCst);
    assert!(
        (2..=3).contains(&started),
        "{started} refreshes for {TICKS} ticks"
    );
    assert_eq!(counts.1.load(Ordering::SeqCst), started);
}

#[tokio::test]
async fn a_burst_on_the_stream_asks_the_server_only_a_few_times() {
    let server = FakeServer::start().await;
    let store = AnvilStore::new(client_for(&server.url));
    let live = LiveRefresh::default();
    let (cancel_tx, cancel_rx) = watch::channel(false);
    let (run_tx, mut run_rx) = mpsc::unbounded_channel();
    let stream = tokio::spawn({
        let store = store.clone();
        async move {
            let refresh_store = store.clone();
            let on_update = move |update| {
                if update != StreamUpdate::Tick {
                    return;
                }
                let (live, store) = (live.clone(), refresh_store.clone());
                let run = tokio::spawn(async move {
                    live.run(|| async {
                        store.refresh_repos().await.unwrap();
                        store.refresh_events(None, 200).await.unwrap();
                    })
                    .await;
                });
                run_tx.send(run).unwrap();
            };
            store.run_stream(cancel_rx, |_| {}, on_update).await
        }
    });
    let mut revisions = store.subscribe();
    while !store.read_state(|s| s.connection == ConnectionState::Live) {
        revisions.changed().await.unwrap();
    }

    for _ in 0..TICKS {
        server.send_tick();
    }
    for _ in 0..TICKS {
        run_rx.recv().await.unwrap().await.unwrap();
    }
    let runs = requests(&server, "repos");
    assert!(
        (1..=3).contains(&runs),
        "{runs} refreshes for {TICKS} ticks"
    );
    assert_eq!(requests(&server, "events"), runs);
    assert!(store.read_state(|s| !s.repos.stale && !s.repos.loading));

    cancel_tx.send_replace(true);
    assert!(stream.await.unwrap().is_ok());
}

#[tokio::test]
async fn a_tick_during_a_refresh_runs_one_more_after_it() {
    let live = LiveRefresh::default();
    assert!(live.request());
    assert!(!live.request());
    live.settle().await;
    assert!(!live.request());
    assert!(!live.request());
    assert!(live.finish());
    live.settle().await;
    assert!(!live.finish());
    assert!(live.request());
}

#[tokio::test]
async fn a_refresh_waits_for_running_loads() {
    let loads = RunningLoads::default();
    loads.idle().await;
    let (first, second) = (loads.begin(), loads.begin());
    drop(first);
    let waiting = tokio::spawn({
        let loads = loads.clone();
        async move { loads.idle().await }
    });
    tokio::task::yield_now().await;
    assert!(!waiting.is_finished());
    drop(second);
    waiting.await.unwrap();
}

#[tokio::test]
async fn code_reloads_only_after_its_branch_has_moved() {
    let server = FakeServer::start().await;
    server.state.rec.lock().unwrap().branch_head = Some("1111111");
    let store = AnvilStore::new(client_for(&server.url));
    assert_eq!(store.confirm_code(&tree()).await, Moved::Yes);
    store.load_tree("anvil-ui", "staging/crates").await.unwrap();

    let stale = || {
        store.read_state(|s| {
            let trees = &s.repo("anvil-ui").unwrap().trees;
            trees.peek("staging/crates").unwrap().stale
        })
    };
    let open = store.open_checks();
    store.dispatch(Action::StreamUpdateReceived(StreamUpdate::Tick));
    assert!(stale());
    assert_eq!(store.confirm_code(&tree()).await, Moved::No);
    assert!(!stale());

    store.dispatch(Action::StreamUpdateReceived(StreamUpdate::Tick));
    drop_replies(&server, "commits", true);
    assert!(!open.has_changed().unwrap());
    assert_eq!(store.confirm_code(&tree()).await, Moved::Unknown);
    assert!(stale(), "a failed check must not mark the code fresh");
    assert!(open.has_changed().unwrap());

    drop_replies(&server, "commits", false);
    server.state.rec.lock().unwrap().branch_head = Some("2222222");
    assert_eq!(store.confirm_code(&tree()).await, Moved::Yes);
    assert!(stale());
    assert_eq!(requests(&server, "tree"), 1);
}

#[tokio::test]
async fn a_check_without_an_answer_is_unknown_and_pinned_commits_need_none() {
    let server = FakeServer::start().await;
    let client = client_for(&server.url);
    let check =
        async |git_ref: &str, commit: &str| client.has_moved("anvil-ui", git_ref, commit).await;
    assert_eq!(check("staging", "bbbbbbb").await, Moved::Yes);
    assert_eq!(check("staging", "aaaaaaa").await, Moved::No);
    let asked = requests(&server, "commits");
    assert_eq!(check("bbbbbbb", "bbbbbbbcc").await, Moved::No);
    assert_eq!(requests(&server, "commits"), asked);

    drop_replies(&server, "commits", true);
    assert_eq!(check("staging", "aaaaaaa").await, Moved::Unknown);
    assert_eq!(check("staging", "bbbbbbb").await, Moved::Unknown);
}

#[tokio::test]
async fn a_push_during_an_outage_is_found_once_the_server_recovers() {
    let server = FakeServer::start().await;
    let mut config = ClientConfig::new(&server.url);
    config.retry_base_ms = 50;
    let client = AnvilClient::new(config).unwrap();
    drop_replies(&server, "commits", true);
    drop_replies(&server, "branches", true);
    let (code, picker) = (client.clone(), client.clone());
    let moved = tokio::spawn(async move {
        code.until_known(|| code.has_moved("anvil-ui", "staging", "bbbbbbb"))
            .await
    });
    let (_refresh, refreshes) = watch::channel(0);
    let (show, mut shown) = mpsc::unbounded_channel();
    let listed = tokio::spawn(async move {
        let show = |names| show.send(names).unwrap();
        picker.follow_branches("anvil-ui", refreshes, show).await;
    });
    while requests(&server, "commits") < 2 || requests(&server, "branches") < 2 {
        tokio::task::yield_now().await;
    }
    assert!(!moved.is_finished() && shown.is_empty());
    drop_replies(&server, "commits", false);
    drop_replies(&server, "branches", false);
    assert!(moved.await.unwrap());
    let names = shown.recv().await.unwrap();
    assert!(names.iter().any(|branch| branch.default));
    listed.abort();
}

#[tokio::test]
async fn refreshes_never_cut_a_slow_branch_list_short_and_share_one_more() {
    let server = FakeServer::start().await;
    let (_, answer) = server.gate("branches");
    let (refresh, refreshes) = watch::channel(0);
    let (show, mut shown) = mpsc::unbounded_channel();
    let client = client_for(&server.url);
    let picker = tokio::spawn(async move {
        let show = |names| show.send(names).unwrap();
        client.follow_branches("anvil-ui", refreshes, show).await;
    });
    while requests(&server, "branches") == 0 {
        tokio::task::yield_now().await;
    }
    for _ in 0..TICKS {
        refresh.send_modify(|n| *n += 1);
        tokio::task::yield_now().await;
    }
    assert_eq!(requests(&server, "branches"), 1);
    answer.send(()).unwrap();
    for _ in 0..2 {
        assert_eq!(shown.recv().await.unwrap().len(), 1);
    }

    drop(refresh);
    picker.await.unwrap();
    assert!(shown.recv().await.is_none());
    assert_eq!(requests(&server, "branches"), 2);
}

#[tokio::test]
async fn stats_also_change_when_the_checks_of_their_commit_do() {
    let server = FakeServer::start().await;
    let client = client_for(&server.url);
    let mut runs = client.list_checks("anvil-ui", "aaaaaaa").await.unwrap();
    let changed = async |commit: &str, runs: &[_]| {
        client
            .stats_changed("anvil-ui", "staging", commit, runs)
            .await
    };
    assert_eq!(changed("aaaaaaa", &runs).await, Moved::No);
    drop_replies(&server, "checks", true);
    assert_eq!(changed("aaaaaaa", &runs).await, Moved::Unknown);
    assert_eq!(changed("bbbbbbb", &runs).await, Moved::Yes);
    drop_replies(&server, "checks", false);
    runs.first_mut().unwrap().state = "pending".into();
    assert_eq!(changed("aaaaaaa", &runs).await, Moved::Yes);
    assert_eq!(changed("aaaaaaa", &[]).await, Moved::Yes);
}

#[tokio::test]
async fn saved_list_shows_until_the_same_server_answers() {
    let server = FakeServer::start().await;
    let first = AnvilStore::new(client_for(&server.url));
    assert_eq!(first.save(), None);
    first.refresh_repos().await.unwrap();
    first.refresh_events(None, 200).await.unwrap();
    first.detect_capabilities().await;
    let saved = first.save().unwrap();

    let next = AnvilStore::new(client_for(&format!("{}/", server.url)));
    assert!(next.restore(&saved));
    next.read_state(|s| {
        assert!(s.repos_saved && s.repos.stale);
        assert_eq!(s.repos.data, first.read_state(|f| f.repos.data.clone()));
        assert_eq!(
            s.repo_activity(),
            first.read_state(anvil_client::AppState::repo_activity)
        );
        assert!(s.capabilities.supports_browse());
    });
    next.refresh_repos().await.unwrap();
    assert!(next.read_state(|s| !s.repos_saved && !s.repos.stale));
}

#[tokio::test]
async fn saved_list_of_another_server_is_ignored() {
    let server = FakeServer::start().await;
    let first = AnvilStore::new(client_for(&server.url));
    first.refresh_repos().await.unwrap();
    let saved = first.save().unwrap();

    let other = AnvilStore::new(client_for("http://127.0.0.1:1"));
    assert!(!other.restore(&saved));
    assert!(!other.restore("not json"));
    assert!(other.read_state(|s| s.repos.data.is_none() && !s.repos_saved));
    assert!(other.refresh_repos().await.is_err());
}

#[tokio::test]
async fn support_is_saved_only_after_a_check_settled() {
    let server = FakeServer::start().await;
    let first = AnvilStore::new(client_for(&server.url));
    first.refresh_repos().await.unwrap();

    let next = AnvilStore::new(client_for(&server.url));
    assert!(next.restore(&first.save().unwrap()));
    next.read_state(|s| {
        assert_eq!(s.known_capabilities, None);
        assert_eq!(s.capabilities, Capabilities::default());
    });
}

#[tokio::test]
async fn a_refused_start_is_reported_so_the_first_init_refreshes() {
    let server = FakeServer::start().await;
    let stream_status = |status| server.state.rec.lock().unwrap().stream_status = status;
    stream_status(Some(StatusCode::SERVICE_UNAVAILABLE));
    let mut config = ClientConfig::new(&server.url);
    config.retry_base_ms = 20;
    let client = AnvilClient::new(config).unwrap();

    let tracker = Mutex::new(StreamRefreshTracker::default());
    let (_cancel, cancelled) = watch::channel(false);
    let (states, mut state) = mpsc::unbounded_channel();
    let (inits, mut init) = mpsc::unbounded_channel();
    let on_state = |next| {
        tracker.lock().unwrap().on_state(next);
        states.send(next).unwrap();
    };
    let on_update = |update| {
        let refresh = tracker.lock().unwrap().should_refresh(&update);
        inits.send(refresh).unwrap();
    };
    let watched = async {
        for _ in 0..2 {
            assert_eq!(state.recv().await, Some(ConnectionState::Reconnecting));
        }
        stream_status(None);
        init.recv().await
    };
    let refreshed = tokio::select! {
        _ = client.run_stream(cancelled, on_state, on_update) => None,
        refreshed = tokio::time::timeout(Duration::from_secs(5), watched) => refreshed.unwrap(),
    };
    assert_eq!(refreshed, Some(true));
}
