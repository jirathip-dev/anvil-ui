use anvil_client::{AnvilClient, CheckRun, ClientConfig, MergeOffers, ShownPull};
use serde_json::{Value, json};

use crate::fake_server::{FakeServer, Recorded};

const HEAD: &str = "1111111111111111111111111111111111111111";
const PUSHED: &str = "2222222222222222222222222222222222222222";
const FROM_BASE: &str = "aaaaaaa...1111111111111111111111111111111111111111";
const FROM_HEAD: &str = "1111111111111111111111111111111111111111...aaaaaaa";

fn pull(state: &str, draft: bool) -> ShownPull {
    ShownPull {
        number: 4,
        base_branch: "staging".into(),
        head_sha: HEAD.into(),
        state: state.into(),
        draft,
        runs: passed(),
    }
}

fn with(runs: &[(&str, &str)]) -> ShownPull {
    ShownPull {
        runs: checks(runs),
        ..pull("open", false)
    }
}

fn checks(all: &[(&str, &str)]) -> Vec<CheckRun> {
    all.iter()
        .map(|(name, state)| {
            serde_json::from_value(json!({
                "repo": "demo", "sha": HEAD, "name": name, "state": state, "summary": "", "updated_at": 1
            }))
            .unwrap()
        })
        .collect()
}

fn passed() -> Vec<CheckRun> {
    checks(&[("gatekeeper", "pass"), ("drover/checks", "pass")])
}

fn file(path: &str, old_path: Option<&str>) -> Value {
    let status = old_path.map_or("modified", |_| "renamed");
    json!({ "path": path, "old_path": old_path, "status": status, "binary": false })
}

async fn diverged(head: Value, base: Value) -> FakeServer {
    let compares = [
        (
            FROM_BASE.to_owned(),
            json!({ "behind_by": 1, "files": head }),
        ),
        (FROM_HEAD.to_owned(), json!({ "files": base })),
    ];
    FakeServer::start_with(Recorded {
        compares: compares.into(),
        ..Recorded::default()
    })
    .await
}

fn offers_of(server: &FakeServer) -> MergeOffers {
    MergeOffers::new(AnvilClient::new(ClientConfig::new(&server.url)).unwrap())
}

async fn offers(server: &FakeServer, pr: &ShownPull) -> bool {
    let shown = std::slice::from_ref(pr);
    offers_of(server).among("demo", shown).await == [pr.number]
}

fn take_asked(server: &FakeServer) -> Vec<String> {
    let requests = std::mem::take(&mut server.state.rec.lock().unwrap().requests);
    requests.into_iter().map(|(kind, _)| kind).collect()
}

fn asked(server: &FakeServer) -> usize {
    server.state.rec.lock().unwrap().requests.len()
}

#[tokio::test]
async fn an_open_pull_request_with_passed_checks_is_offered() {
    let server = FakeServer::start().await;
    assert!(offers(&server, &pull("open", false)).await);
}

#[tokio::test]
async fn unfinished_failed_unknown_or_absent_checks_are_not_offered() {
    let server = FakeServer::start().await;
    for state in [
        "pending",
        "queued",
        "running",
        "fail",
        "error",
        "cancelled",
        "odd",
    ] {
        let shown = with(&[
            ("gatekeeper", "pass"),
            ("drover/checks", "pass"),
            ("web", state),
        ]);
        assert!(!offers(&server, &shown).await, "{state}");
    }
    assert!(!offers(&server, &with(&[])).await);
    assert_eq!(asked(&server), 0);
}

#[tokio::test]
async fn draft_closed_and_merged_pull_requests_are_not_offered() {
    let server = FakeServer::start().await;
    for (state, draft) in [("open", true), ("closed", false), ("merged", false)] {
        assert!(!offers(&server, &pull(state, draft)).await, "{state}");
    }
    assert_eq!(asked(&server), 0);
}

#[tokio::test]
async fn a_missing_required_check_is_not_offered() {
    let server = FakeServer::start().await;
    let shown = with(&[("web", "pass"), ("drover/checks", "pass")]);
    assert!(!offers(&server, &shown).await);
    server.state.rec.lock().unwrap().protection_404 = true;
    assert!(offers(&server, &shown).await);
}

#[tokio::test]
async fn the_check_of_the_reviewed_route_is_needed_only_where_that_route_merges() {
    let server = FakeServer::start().await;
    for (state, reviewed) in [(None, false), (Some("ok"), false), (Some("pass"), true)] {
        let mut runs = vec![("gatekeeper", "pass")];
        runs.extend(state.map(|state| ("drover/checks", state)));
        for (base, offered) in [("staging", reviewed), ("main", true), ("master", true)] {
            let shown = ShownPull {
                base_branch: base.into(),
                ..with(&runs)
            };
            assert_eq!(offers(&server, &shown).await, offered, "{base} {state:?}");
        }
    }
}

#[tokio::test]
async fn a_refresh_compares_again_only_when_a_commit_moved() {
    let server = diverged(json!([file("a", None)]), json!([file("b", None)])).await;
    let offers = offers_of(&server);
    let mut shown = [pull("open", false)];
    let small = ["protection", "commits"];
    assert_eq!(offers.among("demo", &shown).await, [4]);
    assert_eq!(
        take_asked(&server),
        ["protection", "commits", "compare", "compare"]
    );
    assert_eq!(offers.among("demo", &shown).await, [4]);
    assert_eq!(take_asked(&server), small);
    shown[0].head_sha = PUSHED.into();
    assert_eq!(offers.among("demo", &shown).await, [4]);
    assert_eq!(take_asked(&server), ["protection", "commits", "compare"]);
    server.state.rec.lock().unwrap().branch_head = Some("bbbbbbb");
    assert_eq!(offers.among("demo", &shown).await, [4]);
    assert_eq!(take_asked(&server), ["protection", "commits", "compare"]);
    assert_eq!(offers.among("demo", &shown).await, [4]);
    assert_eq!(take_asked(&server), small);
}

#[tokio::test]
async fn a_known_conflict_is_not_compared_again() {
    let server = diverged(json!([file("a", None)]), json!([file("a", None)])).await;
    let offers = offers_of(&server);
    let shown = [pull("open", false)];
    assert_eq!(offers.among("demo", &shown).await, Vec::<u64>::new());
    take_asked(&server);
    assert_eq!(offers.among("demo", &shown).await, Vec::<u64>::new());
    assert_eq!(take_asked(&server), ["protection", "commits"]);
}

#[tokio::test]
async fn one_load_reads_the_rules_and_each_base_once() {
    let server = FakeServer::start().await;
    let shown = [(4, "staging"), (5, "main"), (6, "staging")].map(|(number, base)| ShownPull {
        number,
        base_branch: base.into(),
        ..pull("open", false)
    });
    assert_eq!(offers_of(&server).among("demo", &shown).await, [4, 5, 6]);
    let asked = take_asked(&server);
    let count = |kind: &str| asked.iter().filter(|name| *name == kind).count();
    assert_eq!([count("protection"), count("commits")], [1, 2]);
}

#[tokio::test]
async fn an_answer_that_did_not_arrive_is_asked_again() {
    let server = FakeServer::start().await;
    let offers = offers_of(&server);
    let shown = [pull("open", false)];
    for cut in ["protection", "commits", "compare"] {
        server.state.rec.lock().unwrap().dropped.insert(cut);
        assert!(offers.among("demo", &shown).await.is_empty(), "{cut}");
        server.state.rec.lock().unwrap().dropped.remove(cut);
    }
    assert_eq!(offers.among("demo", &shown).await, [4]);
}

#[tokio::test]
async fn changes_that_may_conflict_with_the_base_are_not_offered() {
    let open = pull("open", false);
    for (head, base, offered) in [
        (file("src/a.rs", None), file("src/b.rs", None), true),
        (file("src/a", None), file("src/ab", None), true),
        (file("src/a.rs", None), file("src/a.rs", None), false),
        (file("src/a", None), file("src/a/b.rs", None), false),
        (file("src/a/b.rs", None), file("src/a", None), false),
        (
            file("src/new.rs", None),
            file("lib/a.rs", Some("src/a.rs")),
            false,
        ),
        (
            file("lib/a.rs", Some("src/a.rs")),
            file("src/new.rs", None),
            false,
        ),
    ] {
        let server = diverged(json!([head]), json!([base])).await;
        assert_eq!(offers(&server, &open).await, offered, "{head} {base}");
    }
}

#[tokio::test]
async fn an_incomplete_or_refused_comparison_is_not_offered() {
    let server = diverged(json!([file("a", None)]), json!([file("b", None)])).await;
    let set = |spec: &str, key: &str, value: Value| {
        server
            .state
            .rec
            .lock()
            .unwrap()
            .compares
            .get_mut(spec)
            .unwrap()[key] = value;
    };
    for spec in [FROM_BASE, FROM_HEAD] {
        set(spec, "diff_truncated", json!(true));
        assert!(!offers(&server, &pull("open", false)).await);
        set(spec, "diff_truncated", json!(false));
        assert!(offers(&server, &pull("open", false)).await);
    }
    server.state.rec.lock().unwrap().dropped.insert("compare");
    assert!(!offers(&server, &pull("open", false)).await);
}
