use super::*;
use crate::models::{CommitSummary, DiffStats};

#[test]
fn stale_while_revalidate_keeps_entry_stale_when_tick_bumps_version_mid_flight() {
    let mut state = AppState::default();
    let started_version = begin_fetch(&mut state, &FetchTarget::Repos);
    assert!(state.repos.loading);

    let effects = reduce(&mut state, Action::StreamUpdateReceived(StreamUpdate::Tick));
    assert_eq!(effects, vec![Effect::RefreshActive]);
    assert_eq!(state.stream_ticks, 1);

    let _ = reduce(
        &mut state,
        Action::ReposLoaded {
            version: started_version,
            result: Ok(vec![RepoInfo {
                name: "anvil".into(),
                path: "/forge/anvil.git".into(),
                default_branch: "main".into(),
                branches: vec!["main".into()],
                open_issues: 1,
                open_prs: 0,
            }]),
        },
    );
    assert!(!state.repos.loading);
    assert_eq!(state.repos.data.as_ref().map(Vec::len), Some(1));
    assert!(state.repos.stale);
}

#[test]
fn a_failed_load_stays_stale_only_when_a_tick_arrived_meanwhile() {
    let mut state = AppState::default();
    for ticks in [0, 1] {
        let version = begin_fetch(&mut state, &FetchTarget::FailingPrs);
        for _ in 0..ticks {
            let _ = reduce(&mut state, Action::StreamUpdateReceived(StreamUpdate::Tick));
        }
        let result = Err("offline".to_owned());
        let _ = reduce(&mut state, Action::FailingPrsLoaded { version, result });
        assert!(state.failing_prs.error.is_some() && !state.failing_prs.loading);
        assert_eq!(state.failing_prs.stale, ticks > 0);
    }
}

#[test]
fn reconnect_init_marks_mutable_state_stale_but_keeps_immutable_commits_fresh() {
    let mut state = AppState::default();
    assert_eq!(
        reduce(&mut state, Action::StreamUpdateReceived(StreamUpdate::Init)),
        Vec::new()
    );

    let commit = CommitDetail {
        commit: CommitSummary {
            sha: "deadbeef".into(),
            short_sha: "deadbee".into(),
            parents: Vec::new(),
            author_name: "a".into(),
            author_email: "a@b".into(),
            author_time: 1,
            committer_name: "a".into(),
            committer_email: "a@b".into(),
            committer_time: 1,
            summary: "init".into(),
            body: String::new(),
        },
        files: Vec::new(),
        stats: DiffStats::default(),
        diff: String::new(),
        diff_truncated: false,
    };
    let v_commit = begin_fetch(
        &mut state,
        &FetchTarget::CommitDetail {
            repo: "demo".into(),
            sha: "deadbeef".into(),
        },
    );
    let _ = reduce(
        &mut state,
        Action::CommitDetailLoaded {
            repo: "demo".into(),
            sha: "deadbeef".into(),
            version: v_commit,
            result: Ok(commit),
        },
    );
    let v_repos = begin_fetch(&mut state, &FetchTarget::Repos);
    let _ = reduce(
        &mut state,
        Action::ReposLoaded {
            version: v_repos,
            result: Ok(Vec::new()),
        },
    );
    assert!(!state.repos.stale);

    let effects = reduce(&mut state, Action::StreamUpdateReceived(StreamUpdate::Init));
    assert_eq!(effects, vec![Effect::RefreshActive]);
    assert!(state.repos.stale);
    let stored = state
        .repo("demo")
        .and_then(|r| r.commit_details.get("deadbeef"));
    assert!(stored.is_some_and(|c| !c.stale && c.immutable));
}

#[test]
fn pr_diff_loaded_parses_unified_diff_automatically() {
    let mut state = AppState::default();
    let ver = begin_fetch(
        &mut state,
        &FetchTarget::PrDiff {
            repo: "demo".into(),
            number: 7,
        },
    );
    let raw = "diff --git a/a.txt b/a.txt\n--- a/a.txt\n+++ b/a.txt\n@@ -1 +1 @@\n-old\n+new\n";
    let _ = reduce(
        &mut state,
        Action::PrDiffLoaded {
            repo: "demo".into(),
            number: 7,
            version: ver,
            result: Ok(raw.into()),
        },
    );
    let detail = state.repo("demo").and_then(|r| r.pr_details.get(&7));
    assert_eq!(detail.map(|d| d.diff_files.len()), Some(1));
    assert_eq!(
        detail
            .and_then(|d| d.diff_files.first())
            .map(|f| (f.additions, f.deletions)),
        Some((1, 1))
    );
}

#[test]
fn fetch_cancelled_clears_loading_and_rejects_superseded_error() {
    let mut state = AppState::default();
    let v1 = begin_fetch(&mut state, &FetchTarget::Repos);
    assert!(state.repos.loading);

    let _ = reduce(
        &mut state,
        Action::FetchCancelled {
            target: FetchTarget::Repos,
            version: v1,
        },
    );
    assert!(!state.repos.loading);

    let v2 = begin_fetch(&mut state, &FetchTarget::Repos);
    let v3 = begin_fetch(&mut state, &FetchTarget::Repos);
    let _ = reduce(
        &mut state,
        Action::ReposLoaded {
            version: v3,
            result: Ok(Vec::new()),
        },
    );
    let _ = reduce(
        &mut state,
        Action::ReposLoaded {
            version: v2,
            result: Err("stale failure".into()),
        },
    );
    assert_eq!(state.last_error, None);
    assert!(!state.repos.stale);
}

fn test_blob(name: &str, content: &str) -> Blob {
    Blob {
        git_ref: "main".into(),
        commit: "abc".into(),
        path: name.into(),
        name: name.into(),
        sha: "def".into(),
        size: 1,
        binary: false,
        too_large: false,
        lines: Some(1),
        content: Some(content.into()),
    }
}

fn start_blob(state: &mut AppState, key: &str) -> u64 {
    begin_fetch(
        state,
        &FetchTarget::Blob {
            repo: "demo".into(),
            key: key.into(),
        },
    )
}

fn finish_blob(state: &mut AppState, key: &str, version: u64, content: &str) {
    let _ = reduce(
        state,
        Action::BlobLoaded {
            repo: "demo".into(),
            key: key.into(),
            version,
            result: Ok(test_blob(key, content)),
        },
    );
}

#[test]
fn repo_blob_cache_enforces_default_cap_of_200() {
    let mut state = AppState::default();
    for i in 0..225usize {
        let key = format!("main/file-{i}.rs");
        let v = start_blob(&mut state, &key);
        finish_blob(&mut state, &key, v, "x");
    }
    let repo = state.repo("demo");
    assert_eq!(repo.map(|r| r.blobs.len()), Some(DEFAULT_CACHE_CAP));
    assert!(repo.is_some_and(|r| !r.blobs.contains_key("main/file-0.rs")));
    assert!(repo.is_some_and(|r| r.blobs.contains_key("main/file-224.rs")));
}

fn state_with_evicted_key_k() -> (AppState, u64) {
    let mut state = AppState::default();
    let old_v1 = start_blob(&mut state, "K");
    let v2 = start_blob(&mut state, "K");
    finish_blob(&mut state, "K", v2, "v2");

    for i in 0..DEFAULT_CACHE_CAP {
        let key = format!("o{i}");
        let v = start_blob(&mut state, &key);
        finish_blob(&mut state, &key, v, "x");
    }
    assert!(
        state
            .repo("demo")
            .is_some_and(|r| !r.blobs.contains_key("K"))
    );
    (state, old_v1)
}

#[test]
fn evicted_key_reopened_rejects_ancient_in_flight_reply() {
    let (mut state, old_v1) = state_with_evicted_key_k();

    let new_v = start_blob(&mut state, "K");
    assert!(new_v > old_v1);
    finish_blob(&mut state, "K", new_v, "fresh");
    finish_blob(&mut state, "K", old_v1, "ANCIENT");

    let content = state
        .repo("demo")
        .and_then(|r| r.blobs.get("K"))
        .and_then(|e| e.data.as_ref())
        .and_then(|b| b.content.as_deref());
    assert_eq!(content, Some("fresh"));
}

#[test]
fn late_superseded_reply_for_evicted_key_drops_without_inserting_phantom() {
    let (mut state, v1) = state_with_evicted_key_k();
    assert!(
        state
            .repo("demo")
            .is_some_and(|r| r.blobs.contains_key("o0"))
    );

    finish_blob(&mut state, "K", v1, "late");

    let repo = state.repo("demo");
    assert!(repo.is_some_and(|r| !r.blobs.contains_key("K")));
    assert!(repo.is_some_and(|r| r.blobs.contains_key("o0")));
    assert_eq!(repo.map(|r| r.blobs.len()), Some(DEFAULT_CACHE_CAP));
}

#[test]
fn reading_cached_blob_marks_it_recent_and_avoids_eviction() {
    let mut state = AppState::default();
    let v0 = start_blob(&mut state, "on-screen");
    finish_blob(&mut state, "on-screen", v0, "visible");

    for i in 0..DEFAULT_CACHE_CAP {
        if i == DEFAULT_CACHE_CAP - 1 {
            assert!(
                state
                    .repo("demo")
                    .and_then(|r| r.blobs.get("on-screen"))
                    .is_some()
            );
        }
        let key = format!("other-{i}");
        let v = start_blob(&mut state, &key);
        finish_blob(&mut state, &key, v, "x");
    }
    let repo = state.repo("demo");
    assert!(repo.is_some_and(|r| r.blobs.contains_key("on-screen")));
    assert!(repo.is_some_and(|r| !r.blobs.contains_key("other-0")));
}

#[test]
fn events_for_normalizes_empty_repo_to_global_scope() {
    let mut state = AppState::default();
    let key = EventsKey {
        repo: None,
        limit: 50,
    };
    let v = begin_fetch(&mut state, &FetchTarget::Events { key: key.clone() });
    let _ = reduce(
        &mut state,
        Action::EventsLoaded {
            key,
            version: v,
            result: Ok(Vec::new()),
        },
    );
    assert!(state.events_for(None, 50).is_some());
    assert!(state.events_for(Some(""), 50).is_some());
}

fn test_comment(id: i64, number: u64, body: &str) -> IssueComment {
    IssueComment {
        id,
        repo: "demo".into(),
        number,
        author: "alice".into(),
        body: body.into(),
        created_at: 10,
        file_path: None,
        line: None,
        side: None,
    }
}

#[test]
fn optimistic_issue_comment_added_deduplicates_by_id() {
    let mut state = AppState::default();
    let v_issue = begin_fetch(
        &mut state,
        &FetchTarget::IssueComments {
            repo: "demo".into(),
            number: 4,
        },
    );
    let _ = reduce(
        &mut state,
        Action::IssueCommentsLoaded {
            repo: "demo".into(),
            number: 4,
            version: v_issue,
            result: Ok(vec![test_comment(10, 4, "first")]),
        },
    );
    let _ = reduce(
        &mut state,
        Action::IssueCommentAdded {
            repo: "demo".into(),
            number: 4,
            comment: test_comment(10, 4, "first-updated"),
        },
    );
    let _ = reduce(
        &mut state,
        Action::IssueCommentAdded {
            repo: "demo".into(),
            number: 4,
            comment: test_comment(11, 4, "second"),
        },
    );
    let issue_bodies: Option<Vec<&str>> = state
        .repo("demo")
        .and_then(|r| r.issue_details.peek(&4))
        .and_then(|d| d.comments.data.as_ref())
        .map(|list| list.iter().map(|c| c.body.as_str()).collect());
    assert_eq!(issue_bodies, Some(vec!["first-updated", "second"]));
}

#[test]
fn optimistic_pr_comment_added_deduplicates_by_id() {
    let mut state = AppState::default();
    let v_pr = begin_fetch(
        &mut state,
        &FetchTarget::PrComments {
            repo: "demo".into(),
            number: 9,
        },
    );
    let _ = reduce(
        &mut state,
        Action::PrCommentsLoaded {
            repo: "demo".into(),
            number: 9,
            version: v_pr,
            result: Ok(vec![test_comment(20, 9, "pr-first")]),
        },
    );
    let _ = reduce(
        &mut state,
        Action::PrCommentAdded {
            repo: "demo".into(),
            number: 9,
            comment: test_comment(20, 9, "pr-first-updated"),
        },
    );
    let _ = reduce(
        &mut state,
        Action::PrCommentAdded {
            repo: "demo".into(),
            number: 9,
            comment: test_comment(21, 9, "pr-second"),
        },
    );
    let pr_bodies: Option<Vec<&str>> = state
        .repo("demo")
        .and_then(|r| r.pr_details.peek(&9))
        .and_then(|d| d.comments.data.as_ref())
        .map(|list| list.iter().map(|c| c.body.as_str()).collect());
    assert_eq!(pr_bodies, Some(vec!["pr-first-updated", "pr-second"]));
}

#[test]
fn rejected_late_reply_and_cancel_do_not_promote_lru_recency() {
    let mut state = AppState::default();
    repo_mut(&mut state, "demo".into()).blobs = BoundedCache::with_cap(2);

    let v1_old = start_blob(&mut state, "old");
    let v2_old = start_blob(&mut state, "old");
    finish_blob(&mut state, "old", v2_old, "v2");
    let v_screen = start_blob(&mut state, "on-screen");
    finish_blob(&mut state, "on-screen", v_screen, "visible");

    let rev_before = state.revision;
    finish_blob(&mut state, "old", v1_old, "late");
    assert_eq!(state.revision, rev_before);

    let v_third = start_blob(&mut state, "third");
    finish_blob(&mut state, "third", v_third, "new");
    let repo = state.repo("demo");
    assert!(repo.is_some_and(|r| !r.blobs.contains_key("old")));
    assert!(repo.is_some_and(|r| r.blobs.contains_key("on-screen")));
    assert!(repo.is_some_and(|r| r.blobs.contains_key("third")));

    let mut cancel_state = AppState::default();
    repo_mut(&mut cancel_state, "demo".into()).blobs = BoundedCache::with_cap(2);
    let v_cancel = start_blob(&mut cancel_state, "cancelled");
    let v_active = start_blob(&mut cancel_state, "active");
    finish_blob(&mut cancel_state, "active", v_active, "visible");
    let _ = reduce(
        &mut cancel_state,
        Action::FetchCancelled {
            target: FetchTarget::Blob {
                repo: "demo".into(),
                key: "cancelled".into(),
            },
            version: v_cancel,
        },
    );
    let v_next = start_blob(&mut cancel_state, "next");
    finish_blob(&mut cancel_state, "next", v_next, "fresh");
    let cancel_repo = cancel_state.repo("demo");
    assert!(cancel_repo.is_some_and(|r| !r.blobs.contains_key("cancelled")));
    assert!(cancel_repo.is_some_and(|r| r.blobs.contains_key("active")));
    assert!(cancel_repo.is_some_and(|r| r.blobs.contains_key("next")));
}

#[test]
fn reduce_does_not_bump_revision_on_no_ops() {
    let mut state = AppState::default();
    assert_eq!(state.revision, 0);

    let _ = reduce(
        &mut state,
        Action::StreamUpdateReceived(StreamUpdate::Unknown {
            event: "heartbeat".into(),
            data: "{}".into(),
        }),
    );
    let _ = reduce(&mut state, Action::ConnectionChanged(ConnectionState::Off));
    let _ = reduce(&mut state, Action::SelectRepo(None));
    let _ = reduce(&mut state, Action::ClearError);
    let _ = reduce(
        &mut state,
        Action::ReposLoaded {
            version: 99,
            result: Ok(Vec::new()),
        },
    );
    let _ = reduce(
        &mut state,
        Action::FetchCancelled {
            target: FetchTarget::Repos,
            version: 99,
        },
    );
    assert_eq!(state.revision, 0);

    let _ = reduce(&mut state, Action::SelectRepo(Some("demo".into())));
    assert_eq!(state.revision, 1);
    let _ = reduce(&mut state, Action::SelectRepo(Some("demo".into())));
    assert_eq!(state.revision, 1);

    let _ = reduce(&mut state, Action::ErrorRaised("boom".into()));
    assert_eq!(state.revision, 2);
    let _ = reduce(&mut state, Action::ErrorRaised("boom".into()));
    assert_eq!(state.revision, 2);
    let _ = reduce(&mut state, Action::ClearError);
    assert_eq!(state.revision, 3);
    let _ = reduce(&mut state, Action::ClearError);
    assert_eq!(state.revision, 3);
}
