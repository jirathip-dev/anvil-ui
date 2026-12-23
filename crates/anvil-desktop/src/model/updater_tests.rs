use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::extract::Query;
use axum::http::StatusCode;
use axum::routing::get;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use tokio::net::TcpListener;

use super::config::{CliOutcome, Prefs, parse_launch};
use super::sha256::{Sha256Hasher, sha256_file, sha256_hex};
use super::updater::{
    APP_BUNDLE_NAME, APP_EXECUTABLE_NAME, AvailableUpdate, BuildInfo, CheckOutcome, GitHubRelease,
    InstallStage, ReleaseAsset, SHA256SUMS_ASSET, UpdateComparison, UpdateState, UpdaterConfig,
    check_for_update, check_team_id_match, compare_release, current_app_bundle_path,
    download_verify_and_swap, extract_build_sha, installed_release_time, macos_app_asset_name,
    map_check_outcome, parse_sha256sums, parse_team_identifier, select_latest_desktop_release,
    shas_match, should_run_startup_update_check, swap_app_bundle_with, validate_tar_entries,
    verify_sha256sums_bytes, verify_sha256sums_file,
};

static UPDATER_TEST_SEQ: AtomicUsize = AtomicUsize::new(0);

fn temp_dir(tag: &str) -> PathBuf {
    let n = UPDATER_TEST_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("anvil-updater-{tag}-{}-{n}", std::process::id()));
    drop(fs::remove_dir_all(&dir));
    assert!(fs::create_dir_all(&dir).is_ok());
    dir
}

#[test]
fn sha256_matches_fips_180_4_vectors_and_streaming() {
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
    );

    let msg = b"the quick brown fox jumps over the lazy dog 0123456789 repeated!".repeat(17);
    let expected = sha256_hex(&msg);
    let mut streamed = Sha256Hasher::new();
    for chunk in msg.chunks(13) {
        streamed.update(chunk);
    }
    assert_eq!(streamed.finalize_hex(), expected);

    let dir = temp_dir("shafile");
    let file = dir.join("payload.bin");
    assert!(fs::write(&file, &msg).is_ok());
    assert_eq!(sha256_file(&file).ok().as_deref(), Some(expected.as_str()));
    drop(fs::remove_dir_all(&dir));
}

#[test]
fn build_comparison_goes_by_commit() {
    let v010_abc = BuildInfo {
        version: "0.1.0".to_owned(),
        commit_sha: Some("abc1234567890abcdef".to_owned()),
        build_tag: Some("build-abc1234".to_owned()),
    };
    let v010_dev = BuildInfo {
        version: "0.1.0".to_owned(),
        commit_sha: None,
        build_tag: None,
    };

    assert_eq!(
        compare_release(&v010_abc, "build-abc1234", None),
        UpdateComparison::UpToDate
    );
    assert_eq!(
        compare_release(&v010_abc, "build-ABC1234", None),
        UpdateComparison::UpToDate
    );
    assert_eq!(
        compare_release(&v010_abc, "build-def5678", None),
        UpdateComparison::UpdateAvailable
    );
    assert_eq!(
        compare_release(&v010_dev, "build-abc1234", None),
        UpdateComparison::UpdateAvailable
    );

    let milestone = BuildInfo {
        build_tag: Some("v0.1.0".to_owned()),
        ..v010_abc
    };
    assert_eq!(
        compare_release(&milestone, "build-abc1234", None),
        UpdateComparison::UpToDate
    );
    assert_eq!(
        compare_release(&milestone, "build-def5678", None),
        UpdateComparison::UpdateAvailable
    );
}

#[test]
fn build_tag_and_sha_helpers() {
    assert_eq!(extract_build_sha("build-abc1234"), Some("abc1234"));
    assert_eq!(extract_build_sha("build-staging-abc1234"), None);
    assert_eq!(extract_build_sha("v0.1.0"), None);
    assert!(shas_match("abc1234", "ABC1234567890"));
    assert!(!shas_match("abc123", "abc1234"));
    assert!(!shas_match("zzzzzzz", "zzzzzzz"));
}

#[test]
fn sha256sums_parsing_and_verification() {
    let payload = b"anvil-desktop-tarball-bytes";
    let digest = sha256_hex(payload);
    let upper = digest.to_ascii_uppercase();
    let asset = macos_app_asset_name("build-abc1234");
    let sums = format!(
        "# comment line\n\
         0000000000000000000000000000000000000000000000000000000000000000  anvil-ui-dist.tar.gz\n\
         {upper} *{asset}\n\
         short  bad.bin\n"
    );

    let parsed = parse_sha256sums(&sums);
    assert_eq!(parsed.len(), 2);
    assert!(verify_sha256sums_bytes(&sums, &asset, payload).is_ok());

    let wrong = verify_sha256sums_bytes(&sums, &asset, b"tampered");
    assert!(wrong.is_err());
    assert!(wrong.err().unwrap_or_default().contains("SHA-256 mismatch"));

    let missing = verify_sha256sums_bytes(&sums, "Anvil-missing-aarch64.app.tar.gz", payload);
    assert!(missing.is_err());
    assert!(missing.err().unwrap_or_default().contains("no entry"));

    let dir = temp_dir("verifyfile");
    let file = dir.join(&asset);
    assert!(fs::write(&file, payload).is_ok());
    assert!(verify_sha256sums_file(&sums, &asset, &file).is_ok());
    drop(fs::remove_dir_all(&dir));
}

fn fake_release(tag: &str, draft: bool, prerelease: bool, assets: &[&str]) -> GitHubRelease {
    GitHubRelease {
        tag_name: tag.to_owned(),
        target_commitish: tag.to_owned(),
        draft,
        prerelease,
        html_url: format!("https://example.test/rel/{tag}"),
        published_at: None,
        created_at: None,
        assets: assets
            .iter()
            .map(|name| ReleaseAsset {
                name: (*name).to_owned(),
                browser_download_url: format!("https://example.test/dl/{tag}/{name}"),
            })
            .collect(),
    }
}

#[test]
fn select_latest_desktop_release_skips_milestones_drafts_prereleases_and_web_only() {
    let draft_asset = macos_app_asset_name("build-0000000");
    let pre_asset = macos_app_asset_name("build-1111111");
    let milestone_asset = macos_app_asset_name("v0.2.0");
    let ok_asset = macos_app_asset_name("build-3333333");
    let releases = vec![
        fake_release(
            "v0.2.0",
            false,
            false,
            &[&milestone_asset, SHA256SUMS_ASSET],
        ),
        fake_release(
            "build-0000000",
            true,
            false,
            &[&draft_asset, SHA256SUMS_ASSET],
        ),
        fake_release(
            "build-1111111",
            false,
            true,
            &[&pre_asset, SHA256SUMS_ASSET],
        ),
        fake_release(
            "build-2222222",
            false,
            false,
            &["anvil-ui-dist.tar.gz", SHA256SUMS_ASSET],
        ),
        fake_release(
            "build-3333333",
            false,
            false,
            &[&ok_asset, SHA256SUMS_ASSET],
        ),
    ];

    let chosen = select_latest_desktop_release(&releases);
    assert_eq!(
        chosen.as_ref().map(|u| u.tag.as_str()),
        Some("build-3333333")
    );
    assert_eq!(
        chosen.as_ref().map(|u| u.asset_name.as_str()),
        Some("Anvil-build-3333333-aarch64.app.tar.gz")
    );
    let only_milestone = releases.get(..1).unwrap_or_default();
    assert_eq!(select_latest_desktop_release(only_milestone), None);
}

fn desktop_release(tag: &str, published_at: &str) -> GitHubRelease {
    GitHubRelease {
        published_at: Some(published_at.to_owned()),
        ..fake_release(
            tag,
            false,
            false,
            &[&macos_app_asset_name(tag), SHA256SUMS_ASSET],
        )
    }
}

fn selected_tag(releases: &[GitHubRelease]) -> Option<String> {
    select_latest_desktop_release(releases).map(|u| u.tag)
}

#[test]
fn select_latest_desktop_release_goes_by_publish_time_not_array_order() {
    let older = desktop_release("build-f791379", "2026-12-21T00:06:56Z");
    let middle = desktop_release("build-665f6ec", "2026-12-21T06:30:16Z");
    let newer = desktop_release("build-5f3a129", "2026-12-21T07:30:07Z");
    assert_eq!(
        selected_tag(&[older.clone(), newer.clone()]).as_deref(),
        Some("build-5f3a129")
    );

    let web_only = GitHubRelease {
        published_at: Some("2026-12-22T23:47:39Z".to_owned()),
        ..fake_release(
            "build-365235d",
            false,
            false,
            &["anvil-ui-dist.tar.gz", SHA256SUMS_ASSET],
        )
    };
    assert_eq!(
        selected_tag(&[web_only, older, middle, newer]).as_deref(),
        Some("build-5f3a129")
    );
}

#[test]
fn select_latest_desktop_release_falls_back_to_created_at_and_breaks_ties_by_tag() {
    let published = desktop_release("build-aaaaaaa", "2026-12-21T06:00:00Z");
    let created_only = GitHubRelease {
        published_at: None,
        created_at: Some("2026-12-21T07:00:00Z".to_owned()),
        ..desktop_release("build-bbbbbbb", "")
    };
    let malformed = desktop_release("build-fffffff", "tomorrow");
    assert_eq!(
        selected_tag(&[malformed, published.clone(), created_only]).as_deref(),
        Some("build-bbbbbbb")
    );

    let tied = desktop_release("build-ccccccc", "2026-12-21T06:00:00Z");
    for pair in [[published.clone(), tied.clone()], [tied, published]] {
        assert_eq!(selected_tag(&pair).as_deref(), Some("build-ccccccc"));
    }
}

#[test]
fn installed_release_time_is_the_first_publish_of_the_running_commit() {
    let milestone = GitHubRelease {
        tag_name: "v0.2.0".to_owned(),
        target_commitish: "abc1234567890".to_owned(),
        ..desktop_release("build-abc1234", "2026-12-22T00:00:00Z")
    };
    let releases = [
        milestone,
        desktop_release("build-abc1234", "2026-12-20T00:00:00Z"),
        desktop_release("build-def5678", "2026-12-19T00:00:00Z"),
    ];
    let installed = |sha: &str, tag: &str| {
        installed_release_time(&releases, &build_cfg("", sha, tag).current).map(str::to_owned)
    };
    assert_eq!(
        installed("abc1234567890", "v0.2.0").as_deref(),
        Some("2026-12-20T00:00:00Z")
    );
    assert_eq!(installed("9999999", "build-9999999"), None);
}

#[test]
fn tar_entry_validation_and_app_bundle_path_detection() {
    assert!(
        validate_tar_entries(
            "Anvil.app/\nAnvil.app/Contents/Info.plist\nAnvil.app/Contents/MacOS/anvil-desktop\n"
        )
        .is_ok()
    );
    assert!(validate_tar_entries("./Anvil.app/Contents/Info.plist\n").is_ok());
    assert!(validate_tar_entries("").is_err());
    assert!(validate_tar_entries("/etc/passwd\n").is_err());
    assert!(validate_tar_entries("Anvil.app/../../evil\n").is_err());
    assert!(validate_tar_entries("Other.app/Contents/Info.plist\n").is_err());

    assert_eq!(
        current_app_bundle_path(Path::new(
            "/Applications/Anvil.app/Contents/MacOS/anvil-desktop"
        )),
        Some(PathBuf::from("/Applications/Anvil.app"))
    );
    assert_eq!(
        current_app_bundle_path(Path::new("/Users/dev/target/debug/anvil-desktop")),
        None
    );
}

#[test]
fn atomic_swap_replaces_bundle_and_rolls_back_on_error() {
    let dir = temp_dir("swap");
    let live = dir.join("Anvil.app");
    let staged = dir.join("staged-Anvil.app");
    let backup = dir.join(".Anvil.app.backup");
    assert!(fs::create_dir_all(live.join("Contents")).is_ok());
    assert!(fs::create_dir_all(staged.join("Contents")).is_ok());
    assert!(fs::write(live.join("Contents/version.txt"), "old").is_ok());
    assert!(fs::write(staged.join("Contents/version.txt"), "new").is_ok());

    let err = swap_app_bundle_with(&staged, &live, &backup, |from, to| {
        if from == staged {
            return Err(io::Error::other("simulated rename failure"));
        }
        fs::rename(from, to)
    });
    assert!(err.is_err());
    assert_eq!(
        fs::read_to_string(live.join("Contents/version.txt"))
            .ok()
            .as_deref(),
        Some("old")
    );
    assert!(!backup.exists());

    assert!(swap_app_bundle_with(&staged, &live, &backup, |from, to| fs::rename(from, to)).is_ok());
    assert_eq!(
        fs::read_to_string(live.join("Contents/version.txt"))
            .ok()
            .as_deref(),
        Some("new")
    );
    assert!(!backup.exists());
    drop(fs::remove_dir_all(&dir));
}

fn make_fake_app_tarball(dir: &Path, marker: &str) -> Vec<u8> {
    let src = dir.join("src");
    let macos = src.join(APP_BUNDLE_NAME).join("Contents").join("MacOS");
    assert!(fs::create_dir_all(&macos).is_ok());
    assert!(
        fs::write(
            src.join(APP_BUNDLE_NAME).join("Contents/Info.plist"),
            marker
        )
        .is_ok()
    );
    assert!(fs::write(macos.join(APP_EXECUTABLE_NAME), marker).is_ok());
    let archive = dir.join("bundle.tar.gz");
    let status = Command::new("tar")
        .arg("-C")
        .arg(&src)
        .arg("-czf")
        .arg(&archive)
        .arg(APP_BUNDLE_NAME)
        .status();
    assert!(status.is_ok_and(|s| s.success()));
    fs::read(&archive).unwrap_or_default()
}

async fn start_fake_releases_server(
    tag: &'static str,
    asset: String,
    tarball: Arc<Vec<u8>>,
    good_sums: Arc<String>,
    bad_sums: Arc<String>,
) -> Option<(String, tokio::task::JoinHandle<()>)> {
    let listener = TcpListener::bind("127.0.0.1:0").await.ok()?;
    let addr = listener.local_addr().ok()?;
    let base = format!("http://{addr}");
    let base_rel = base.clone();
    let app = Router::new()
        .route(
            "/repos/jirathip-dev/anvil-ui/releases",
            get(move || {
                let b = base_rel.clone();
                let a = asset.clone();
                async move {
                    Json(json!([{
                        "tag_name": tag,
                        "target_commitish": "def5678901234",
                        "draft": false,
                        "prerelease": false,
                        "html_url": format!("{b}/releases/{tag}"),
                        "assets": [
                            { "name": a, "browser_download_url": format!("{b}/dl/app.tar.gz") },
                            { "name": SHA256SUMS_ASSET, "browser_download_url": format!("{b}/dl/SHA256SUMS") }
                        ]
                    }]))
                }
            }),
        )
        .route(
            "/dl/app.tar.gz",
            get(move || {
                let data = Arc::clone(&tarball);
                async move { (*data).clone() }
            }),
        )
        .route(
            "/dl/SHA256SUMS",
            get(move || {
                let data = Arc::clone(&good_sums);
                async move { (*data).clone() }
            }),
        )
        .route(
            "/dl/BADSUMS",
            get(move || {
                let data = Arc::clone(&bad_sums);
                async move { (*data).clone() }
            }),
        );
    let handle = tokio::spawn(async move {
        drop(axum::serve(listener, app).await);
    });
    Some((base, handle))
}

async fn assert_verified_swap(dir: &Path, base: &str, update: &AvailableUpdate) {
    let live_app = dir.join("install").join(APP_BUNDLE_NAME);
    assert!(fs::create_dir_all(live_app.join("Contents/MacOS")).is_ok());
    assert!(fs::write(live_app.join("Contents/Info.plist"), "old-plist").is_ok());
    assert!(
        fs::write(
            live_app.join("Contents/MacOS").join(APP_EXECUTABLE_NAME),
            "old"
        )
        .is_ok()
    );

    let bad_update = AvailableUpdate {
        sums_url: format!("{base}/dl/BADSUMS"),
        ..update.clone()
    };
    assert!(
        download_verify_and_swap(&bad_update, &live_app, |_| {})
            .await
            .is_err()
    );
    assert_eq!(
        fs::read_to_string(live_app.join("Contents/Info.plist"))
            .ok()
            .as_deref(),
        Some("old-plist")
    );

    let mut stages = Vec::new();
    let stages_ref = std::sync::Mutex::new(&mut stages);
    let ok_res = download_verify_and_swap(update, &live_app, |stage| {
        if let Ok(mut list) = stages_ref.lock() {
            list.push(stage);
        }
    })
    .await;
    assert!(ok_res.is_ok(), "verified swap failed: {ok_res:?}");
    assert_eq!(
        stages,
        vec![
            InstallStage::Downloading,
            InstallStage::Verifying,
            InstallStage::Extracting,
            InstallStage::Swapping,
        ]
    );
    assert_eq!(
        fs::read_to_string(live_app.join("Contents/Info.plist"))
            .ok()
            .as_deref(),
        Some("version-def5678")
    );
}

fn build_cfg(api_base: &str, sha: &str, tag: &str) -> UpdaterConfig {
    UpdaterConfig {
        api_base: api_base.to_owned(),
        repo: "jirathip-dev/anvil-ui".to_owned(),
        current: BuildInfo {
            version: "0.1.0".to_owned(),
            commit_sha: Some(sha.to_owned()),
            build_tag: Some(tag.to_owned()),
        },
    }
}

#[test]
fn http_check_and_verified_swap_end_to_end() {
    let Ok(rt) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        return;
    };

    let dir = temp_dir("e2e");
    let tarball = Arc::new(make_fake_app_tarball(&dir, "version-def5678"));
    let tag = "build-def5678";
    let asset = macos_app_asset_name(tag);
    let good_sums = Arc::new(format!("{}  {asset}\n", sha256_hex(&tarball)));
    let bad_sums = Arc::new(format!(
        "0000000000000000000000000000000000000000000000000000000000000000  {asset}\n"
    ));

    rt.block_on(async {
        let Some((base, server)) =
            start_fake_releases_server(tag, asset, tarball, good_sums, bad_sums).await
        else {
            return;
        };

        let check = check_for_update(&build_cfg(&base, "abc1234", "build-abc1234")).await;
        let Ok(CheckOutcome::Available(update)) = check else {
            assert!(matches!(check, Ok(CheckOutcome::Available(_))));
            server.abort();
            return;
        };
        assert_eq!(update.tag, tag);
        assert_eq!(
            check_for_update(&build_cfg(&base, "def5678", tag)).await,
            Ok(CheckOutcome::UpToDate {
                latest_tag: Some(tag.to_owned())
            })
        );
        assert_verified_swap(&dir, &base, &update).await;
        server.abort();
    });

    drop(fs::remove_dir_all(&dir));
}

#[test]
fn cli_version_flag_reports_anvil_desktop_version() {
    let out = parse_launch(
        &["--version".to_owned()],
        None,
        None,
        None,
        Prefs::default(),
        None,
    );
    let Ok(CliOutcome::Version(text)) = out else {
        assert!(matches!(out, Ok(CliOutcome::Version(_))));
        return;
    };
    assert!(text.starts_with("anvil-desktop "));
    assert!(text.contains(env!("CARGO_PKG_VERSION")));
}

#[test]
fn update_state_guards_block_double_clicks_synchronously() {
    let mut state = UpdateState::Idle;
    assert!(state.begin_check());
    assert_eq!(state, UpdateState::Checking);
    assert!(!state.begin_check());

    assert!(state.begin_install("build-def5678"));
    assert_eq!(
        state,
        UpdateState::Installing {
            tag: "build-def5678".to_owned(),
            stage: InstallStage::Downloading,
        }
    );
    assert!(!state.begin_install("build-def5678"));
    assert!(!state.begin_check());

    assert!(!state.apply_backend_state(UpdateState::Idle));
    assert!(!state.apply_backend_state(UpdateState::UpToDate { latest_tag: None }));
    assert!(state.apply_backend_state(UpdateState::Installing {
        tag: "build-def5678".to_owned(),
        stage: InstallStage::Swapping,
    }));
    assert!(state.apply_backend_state(UpdateState::Restarting {
        tag: "build-def5678".to_owned(),
    }));
    assert!(!state.begin_install("build-def5678"));
}

#[test]
fn codesign_team_identifier_parsing_and_matching() {
    let signed = "Executable=/Applications/Anvil.app/Contents/MacOS/anvil-desktop\n\
                  Authority=Developer ID Application: Example Corp (AB12CD34EF)\n\
                  TeamIdentifier=AB12CD34EF\n";
    let apple = "Identifier=com.apple.Safari\nTeamIdentifier=not set\n";
    let empty = "Identifier=com.jirathip.anvil.desktop\nTeamIdentifier=\n";

    assert_eq!(parse_team_identifier(signed).as_deref(), Some("AB12CD34EF"));
    assert_eq!(parse_team_identifier(apple), None);
    assert_eq!(parse_team_identifier(empty), None);
    assert_eq!(parse_team_identifier(""), None);

    assert!(check_team_id_match("AB12CD34EF", Some("AB12CD34EF")).is_ok());
    let missing = check_team_id_match("AB12CD34EF", None);
    assert!(missing.is_err());
    assert!(missing.err().unwrap_or_default().contains("missing"));
    let mismatch = check_team_id_match("AB12CD34EF", Some("ZZZZ9999ZZ"));
    assert!(mismatch.is_err());
    assert!(mismatch.err().unwrap_or_default().contains("mismatch"));
}

#[derive(Deserialize)]
struct ReleasesPageQuery {
    #[serde(default)]
    page: Option<usize>,
    #[serde(default)]
    per_page: Option<usize>,
}

fn build_paginated_releases_fixture(
    base: &str,
    prerelease_count: usize,
    stable_tag: &str,
) -> Vec<serde_json::Value> {
    let mut items = Vec::with_capacity(prerelease_count + 1);
    for i in 0..prerelease_count {
        let tag = format!("build-staging-{i:07x}");
        let asset = macos_app_asset_name(&tag);
        items.push(json!({
            "tag_name": tag,
            "target_commitish": format!("{i:07x}"),
            "draft": false,
            "prerelease": true,
            "html_url": format!("{base}/releases/{tag}"),
            "assets": [
                { "name": asset, "browser_download_url": format!("{base}/dl/{tag}.tar.gz") },
                { "name": SHA256SUMS_ASSET, "browser_download_url": format!("{base}/dl/{tag}-sums") }
            ]
        }));
    }
    let stable_asset = macos_app_asset_name(stable_tag);
    items.push(json!({
        "tag_name": stable_tag,
        "target_commitish": "def5678901234",
        "draft": false,
        "prerelease": false,
        "html_url": format!("{base}/releases/{stable_tag}"),
        "assets": [
            { "name": stable_asset, "browser_download_url": format!("{base}/dl/app.tar.gz") },
            { "name": SHA256SUMS_ASSET, "browser_download_url": format!("{base}/dl/SHA256SUMS") }
        ]
    }));
    items
}

#[test]
fn check_for_update_pages_past_many_prereleases_to_find_stable_release() {
    let Ok(rt) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        return;
    };

    rt.block_on(async {
        let Ok(listener) = TcpListener::bind("127.0.0.1:0").await else {
            return;
        };
        let Ok(addr) = listener.local_addr() else {
            return;
        };
        let base = format!("http://{addr}");
        let stable_tag = "build-def5678";
        let all_releases = Arc::new(build_paginated_releases_fixture(&base, 120, stable_tag));
        let requests = Arc::new(AtomicUsize::new(0));
        let req_count = Arc::clone(&requests);

        let app = Router::new().route(
            "/repos/jirathip-dev/anvil-ui/releases",
            get(move |Query(q): Query<ReleasesPageQuery>| {
                let items = Arc::clone(&all_releases);
                let counter = Arc::clone(&req_count);
                async move {
                    counter.fetch_add(1, Ordering::Relaxed);
                    let per_page = q.per_page.unwrap_or(30).max(1);
                    let page = q.page.unwrap_or(1).max(1);
                    let start = (page - 1).saturating_mul(per_page);
                    let slice: Vec<serde_json::Value> =
                        items.iter().skip(start).take(per_page).cloned().collect();
                    Json(slice)
                }
            }),
        );
        let server = tokio::spawn(async move {
            drop(axum::serve(listener, app).await);
        });

        let outcome = check_for_update(&build_cfg(&base, "abc1234", "build-abc1234")).await;
        server.abort();

        assert_eq!(requests.load(Ordering::Relaxed), 2);
        let Ok(CheckOutcome::Available(update)) = outcome else {
            assert!(matches!(outcome, Ok(CheckOutcome::Available(_))));
            return;
        };
        assert_eq!(update.tag, stable_tag);
    });
}

async fn check_against(
    releases: Vec<serde_json::Value>,
    compare: (StatusCode, &'static str),
    running_sha: &str,
) -> Option<Result<CheckOutcome, String>> {
    let listener = TcpListener::bind("127.0.0.1:0").await.ok()?;
    let base = format!("http://{}", listener.local_addr().ok()?);
    let releases = Arc::new(releases);
    let app = Router::new()
        .route(
            "/repos/jirathip-dev/anvil-ui/releases",
            get(move |Query(q): Query<ReleasesPageQuery>| {
                let items = Arc::clone(&releases);
                async move {
                    let per_page = q.per_page.unwrap_or(30);
                    let start = (q.page.unwrap_or(1) - 1) * per_page;
                    let page: Vec<_> = items.iter().skip(start).take(per_page).cloned().collect();
                    Json(page)
                }
            }),
        )
        .route(
            "/repos/jirathip-dev/anvil-ui/compare/{range}",
            get(move || async move { (compare.0, Json(json!({ "status": compare.1 }))) }),
        );
    let server = tokio::spawn(async move {
        drop(axum::serve(listener, app).await);
    });
    let tag = format!("build-{running_sha}");
    let outcome = check_for_update(&build_cfg(&base, running_sha, &tag)).await;
    server.abort();
    Some(outcome)
}

fn release_json(tag: &str, published_at: &str, prerelease: bool) -> serde_json::Value {
    json!({
        "tag_name": tag,
        "prerelease": prerelease,
        "published_at": published_at,
        "assets": [
            { "name": macos_app_asset_name(tag), "browser_download_url": "https://example.test/app" },
            { "name": SHA256SUMS_ASSET, "browser_download_url": "https://example.test/sums" }
        ]
    })
}

fn offered_tag(outcome: Option<Result<CheckOutcome, String>>) -> Result<Option<String>, String> {
    match outcome.ok_or("fake server did not start")?? {
        CheckOutcome::Available(update) => Ok(Some(update.tag)),
        CheckOutcome::UpToDate { .. } => Ok(None),
    }
}

#[test]
fn check_for_update_finds_a_newer_release_on_a_later_page() -> Result<(), String> {
    let rt = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    let mut releases = vec![release_json("build-f791379", "2026-12-21T00:06:56Z", false)];
    releases.extend((0..110).map(|i| {
        release_json(
            &format!("build-staging-{i:07x}"),
            "2026-12-21T05:00:00Z",
            true,
        )
    }));
    releases.push(release_json("build-5f3a129", "2026-12-21T07:30:07Z", false));
    let outcome = rt.block_on(check_against(
        releases,
        (StatusCode::OK, "ahead"),
        "abc1234",
    ));
    assert_eq!(offered_tag(outcome)?.as_deref(), Some("build-5f3a129"));
    Ok(())
}

#[test]
fn check_for_update_never_offers_an_older_or_ancestor_release() -> Result<(), String> {
    let rt = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    let candidate = release_json("build-f791379", "2026-12-21T00:06:56Z", false);
    let mut installed = release_json("build-365235d", "2026-12-22T23:47:39Z", false);
    if let Some(assets) = installed.get_mut("assets") {
        *assets = json!([]);
    }

    let older = rt.block_on(check_against(
        vec![candidate.clone(), installed],
        (StatusCode::OK, "diverged"),
        "365235d",
    ));
    assert_eq!(
        older,
        Some(Ok(CheckOutcome::UpToDate {
            latest_tag: Some("build-365235d".to_owned())
        }))
    );

    for (compare, offered) in [
        ((StatusCode::OK, "behind"), None),
        ((StatusCode::OK, "identical"), None),
        ((StatusCode::OK, "ahead"), Some("build-f791379")),
        ((StatusCode::OK, "diverged"), Some("build-f791379")),
        ((StatusCode::NOT_FOUND, ""), Some("build-f791379")),
    ] {
        let outcome = rt.block_on(check_against(vec![candidate.clone()], compare, "abc1234"));
        assert_eq!(offered_tag(outcome)?.as_deref(), offered, "{compare:?}");
    }

    let failed = rt.block_on(check_against(
        vec![candidate],
        (StatusCode::FORBIDDEN, ""),
        "abc1234",
    ));
    assert!(matches!(failed, Some(Err(_))));
    Ok(())
}

#[test]
fn startup_update_check_skips_dev_and_non_bundle_builds() {
    let release_build = BuildInfo {
        version: "0.1.0".to_owned(),
        commit_sha: Some("abc1234567890".to_owned()),
        build_tag: Some("build-abc1234".to_owned()),
    };
    let dev_build = BuildInfo {
        version: "0.1.0".to_owned(),
        commit_sha: None,
        build_tag: None,
    };
    let app_path = Path::new("/Applications/Anvil.app");

    assert!(should_run_startup_update_check(
        &release_build,
        Some(app_path),
        false
    ));
    assert!(!should_run_startup_update_check(
        &dev_build,
        Some(app_path),
        false
    ));
    assert!(!should_run_startup_update_check(
        &release_build,
        None,
        false
    ));
    assert!(!should_run_startup_update_check(
        &release_build,
        Some(app_path),
        true
    ));
}

#[test]
fn silent_check_does_not_clobber_manual_check_state() {
    let available = AvailableUpdate {
        tag: "build-def5678".to_owned(),
        target_commitish: Some("def5678".to_owned()),
        asset_name: macos_app_asset_name("build-def5678"),
        asset_url: "https://example.test/app.tar.gz".to_owned(),
        sums_url: "https://example.test/SHA256SUMS".to_owned(),
        html_url: "https://example.test/rel".to_owned(),
        released_at: None,
    };

    assert_eq!(
        map_check_outcome(
            Ok(CheckOutcome::UpToDate {
                latest_tag: Some("build-abc1234".to_owned())
            }),
            true
        ),
        None
    );
    assert_eq!(map_check_outcome(Err("offline".to_owned()), true), None);
    assert_eq!(
        map_check_outcome(Ok(CheckOutcome::Available(available.clone())), true),
        Some(UpdateState::Available(available.clone()))
    );
    assert_eq!(
        map_check_outcome(
            Ok(CheckOutcome::UpToDate {
                latest_tag: Some("build-abc1234".to_owned())
            }),
            false
        ),
        Some(UpdateState::UpToDate {
            latest_tag: Some("build-abc1234".to_owned())
        })
    );
    assert_eq!(
        map_check_outcome(Err("offline".to_owned()), false),
        Some(UpdateState::Error("offline".to_owned()))
    );

    for mut state in [
        UpdateState::Checking,
        UpdateState::Available(available),
        UpdateState::UpToDate {
            latest_tag: Some("build-abc1234".to_owned()),
        },
        UpdateState::Error("network error".to_owned()),
    ] {
        let before = state.clone();
        assert!(!state.apply_backend_state(UpdateState::Idle));
        assert_eq!(state, before);
    }
}
