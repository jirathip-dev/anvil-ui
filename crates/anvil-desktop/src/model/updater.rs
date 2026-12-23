use std::fs;
use std::io::{self, BufWriter, Write};
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use reqwest::StatusCode;
use reqwest::header::{ACCEPT, USER_AGENT};
use serde::Deserialize;

use super::sha256::sha256_file;
#[cfg(test)]
use super::sha256::sha256_hex;

pub(crate) const DEFAULT_GITHUB_API_BASE: &str = "https://api.github.com";
pub(crate) const DEFAULT_GITHUB_REPO: &str = "jirathip-dev/anvil-ui";
pub(crate) const SHA256SUMS_ASSET: &str = "SHA256SUMS";
pub(crate) const APP_BUNDLE_NAME: &str = "Anvil.app";
pub(crate) const APP_EXECUTABLE_NAME: &str = "anvil-desktop";

const CHECK_TIMEOUT: Duration = Duration::from_secs(15);
const DOWNLOAD_CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
const DOWNLOAD_READ_TIMEOUT: Duration = Duration::from_secs(60);
const RELEASES_PAGE_SIZE: usize = 100;
const MAX_RELEASE_PAGES: usize = 20;
const MIN_SHA_PREFIX: usize = 7;

static STAGE_SEQ: AtomicU64 = AtomicU64::new(0);

/// Compile-time identity of the running `anvil-desktop` build.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildInfo {
    /// Crate semver from `Cargo.toml` (e.g. `"0.1.0"`).
    pub version: String,
    /// Full or short git commit SHA injected via `ANVIL_BUILD_SHA` in release builds.
    pub commit_sha: Option<String>,
    /// Release tag injected via `ANVIL_BUILD_TAG` in release builds (e.g. `"build-abc1234"` or `"v0.1.0"`).
    pub build_tag: Option<String>,
}

impl BuildInfo {
    #[must_use]
    pub(crate) fn current() -> Self {
        let commit_sha = option_env!("ANVIL_BUILD_SHA")
            .map(str::trim)
            .filter(|s| is_hex_sha(s))
            .map(str::to_ascii_lowercase);
        let build_tag = option_env!("ANVIL_BUILD_TAG")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        Self {
            version: env!("CARGO_PKG_VERSION").to_owned(),
            commit_sha,
            build_tag,
        }
    }

    #[must_use]
    pub(crate) fn display_version(&self) -> String {
        let stamp = self
            .commit_sha
            .as_deref()
            .map_or("dev", |sha| sha.get(..MIN_SHA_PREFIX).unwrap_or(sha));
        format!("{} ({stamp})", self.version)
    }
}

#[must_use]
pub(crate) fn is_hex_sha(s: &str) -> bool {
    (MIN_SHA_PREFIX..=40).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_hexdigit())
}

#[must_use]
pub(crate) fn extract_build_sha(tag: &str) -> Option<&str> {
    tag.strip_prefix("build-").filter(|s| is_hex_sha(s))
}

#[must_use]
pub(crate) fn shas_match(a: &str, b: &str) -> bool {
    let a = a.trim();
    let b = b.trim();
    if !is_hex_sha(a) || !is_hex_sha(b) {
        return false;
    }
    let prefix_len = a.len().min(b.len());
    match (a.get(..prefix_len), b.get(..prefix_len)) {
        (Some(pa), Some(pb)) => pa.eq_ignore_ascii_case(pb),
        _ => false,
    }
}

/// Result of comparing the running build against a GitHub Release.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateComparison {
    UpToDate,
    UpdateAvailable,
}

#[must_use]
pub(crate) fn compare_release(
    current: &BuildInfo,
    release_tag: &str,
    release_commitish: Option<&str>,
) -> UpdateComparison {
    let tag = release_tag.trim();
    if current.build_tag.as_deref() == Some(tag) {
        return UpdateComparison::UpToDate;
    }

    let release_sha = extract_build_sha(tag)
        .or_else(|| release_commitish.map(str::trim).filter(|s| is_hex_sha(s)));

    if let (Some(cur_sha), Some(rel_sha)) = (current.commit_sha.as_deref(), release_sha)
        && shas_match(cur_sha, rel_sha)
    {
        return UpdateComparison::UpToDate;
    }

    UpdateComparison::UpdateAvailable
}

#[must_use]
pub(crate) fn macos_app_asset_name(tag: &str) -> String {
    format!("Anvil-{tag}-aarch64.app.tar.gz")
}

/// One asset entry from the GitHub Releases API.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ReleaseAsset {
    pub name: String,
    pub browser_download_url: String,
}

/// Minimal GitHub Release payload returned by `/repos/{owner}/{repo}/releases`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct GitHubRelease {
    pub tag_name: String,
    #[serde(default)]
    pub target_commitish: String,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub html_url: String,
    #[serde(default)]
    pub published_at: Option<String>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub assets: Vec<ReleaseAsset>,
}

impl GitHubRelease {
    #[must_use]
    pub(crate) fn release_time(&self) -> Option<&str> {
        [&self.published_at, &self.created_at]
            .into_iter()
            .filter_map(|t| t.as_deref())
            .find(|t| is_github_timestamp(t))
    }
}

fn is_github_timestamp(s: &str) -> bool {
    let shape = b"0000-00-00T00:00:00Z";
    s.len() == shape.len()
        && s.bytes().zip(shape).all(|(b, want)| match want {
            b'0' => b.is_ascii_digit(),
            _ => b == *want,
        })
}

/// Metadata for a downloadable macOS desktop update.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AvailableUpdate {
    pub tag: String,
    pub target_commitish: Option<String>,
    pub asset_name: String,
    pub asset_url: String,
    pub sums_url: String,
    pub html_url: String,
    pub released_at: Option<String>,
}

#[must_use]
pub(crate) fn select_latest_desktop_release(releases: &[GitHubRelease]) -> Option<AvailableUpdate> {
    releases
        .iter()
        .filter_map(desktop_update)
        .max_by(|a, b| (&a.released_at, &a.tag).cmp(&(&b.released_at, &b.tag)))
}

fn desktop_update(rel: &GitHubRelease) -> Option<AvailableUpdate> {
    if rel.draft || rel.prerelease {
        return None;
    }
    extract_build_sha(&rel.tag_name)?;
    let asset_name = macos_app_asset_name(&rel.tag_name);
    let asset = rel.assets.iter().find(|a| a.name == asset_name)?;
    let sums = rel.assets.iter().find(|a| a.name == SHA256SUMS_ASSET)?;
    let commitish = rel.target_commitish.trim();
    Some(AvailableUpdate {
        tag: rel.tag_name.clone(),
        target_commitish: (!commitish.is_empty()).then(|| commitish.to_owned()),
        asset_name,
        asset_url: asset.browser_download_url.clone(),
        sums_url: sums.browser_download_url.clone(),
        html_url: rel.html_url.clone(),
        released_at: rel.release_time().map(str::to_owned),
    })
}

#[must_use]
pub(crate) fn installed_release_time<'a>(
    releases: &'a [GitHubRelease],
    current: &BuildInfo,
) -> Option<&'a str> {
    releases
        .iter()
        .filter(|rel| {
            !rel.draft
                && compare_release(current, &rel.tag_name, Some(&rel.target_commitish))
                    == UpdateComparison::UpToDate
        })
        .filter_map(GitHubRelease::release_time)
        .min()
}

#[must_use]
pub(crate) fn parse_sha256sums(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|line| {
            let (hex, rest) = line.trim().split_once(char::is_whitespace)?;
            let name = rest.trim_start().trim_start_matches('*');
            let name = name.strip_prefix("./").unwrap_or(name);
            let valid_hex = hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit());
            (valid_hex && !name.is_empty()).then(|| (hex.to_ascii_lowercase(), name.to_owned()))
        })
        .collect()
}

fn expected_sha256(sums_text: &str, asset_name: &str) -> Result<String, String> {
    let normalized = asset_name.strip_prefix("./").unwrap_or(asset_name);
    parse_sha256sums(sums_text)
        .into_iter()
        .find_map(|(hex, name)| (name == normalized).then_some(hex))
        .ok_or_else(|| format!("{SHA256SUMS_ASSET} has no entry for {normalized}"))
}

#[cfg(test)]
pub(crate) fn verify_sha256sums_bytes(
    sums_text: &str,
    asset_name: &str,
    data: &[u8],
) -> Result<(), String> {
    let expected = expected_sha256(sums_text, asset_name)?;
    let actual = sha256_hex(data);
    if actual != expected {
        return Err(format!(
            "{asset_name}: SHA-256 mismatch (expected {expected}, got {actual})"
        ));
    }
    Ok(())
}

pub(crate) fn verify_sha256sums_file(
    sums_text: &str,
    asset_name: &str,
    path: &Path,
) -> Result<(), String> {
    let expected = expected_sha256(sums_text, asset_name)?;
    let actual = sha256_file(path)?;
    if actual != expected {
        return Err(format!(
            "{asset_name}: SHA-256 mismatch (expected {expected}, got {actual})"
        ));
    }
    Ok(())
}

pub(crate) fn validate_tar_entries(listing: &str) -> Result<(), String> {
    let mut count = 0usize;
    for raw in listing.lines() {
        let entry = raw.trim();
        if entry.is_empty() {
            continue;
        }
        let cleaned = entry.strip_prefix("./").unwrap_or(entry);
        if cleaned.is_empty() || cleaned == "." {
            continue;
        }
        let path = Path::new(cleaned);
        if path.is_absolute() {
            return Err(format!("refusing absolute tar entry: {entry}"));
        }
        let mut comps = path.components();
        let Some(first) = comps.next() else {
            return Err(format!("invalid tar entry: {entry}"));
        };
        if first != Component::Normal(std::ffi::OsStr::new(APP_BUNDLE_NAME)) {
            return Err(format!(
                "refusing tar entry outside {APP_BUNDLE_NAME}: {entry}"
            ));
        }
        for comp in comps {
            if !matches!(comp, Component::Normal(_) | Component::CurDir) {
                return Err(format!("refusing unsafe tar path component in: {entry}"));
            }
        }
        count += 1;
    }
    if count == 0 {
        return Err("update archive is empty".to_owned());
    }
    Ok(())
}

#[must_use]
pub(crate) fn current_app_bundle_path(exe_path: &Path) -> Option<PathBuf> {
    let macos_dir = exe_path.parent()?;
    if macos_dir.file_name()? != "MacOS" {
        return None;
    }
    let contents_dir = macos_dir.parent()?;
    if contents_dir.file_name()? != "Contents" {
        return None;
    }
    let app_dir = contents_dir.parent()?;
    let is_app = app_dir
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("app"));
    is_app.then(|| app_dir.to_path_buf())
}

#[must_use]
pub(crate) fn running_app_bundle_path() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.canonicalize().ok().or(Some(exe)))
        .and_then(|exe| current_app_bundle_path(&exe))
}

#[must_use]
pub(crate) fn should_run_startup_update_check(
    current: &BuildInfo,
    app_bundle: Option<&Path>,
    disabled_by_env: bool,
) -> bool {
    !disabled_by_env && current.commit_sha.is_some() && app_bundle.is_some()
}

pub(crate) fn swap_app_bundle_with<F>(
    staged_app: &Path,
    live_app: &Path,
    backup_app: &Path,
    rename_fn: F,
) -> Result<(), String>
where
    F: Fn(&Path, &Path) -> io::Result<()>,
{
    if backup_app.exists() {
        fs::remove_dir_all(backup_app)
            .map_err(|e| format!("clearing stale backup {}: {e}", backup_app.display()))?;
    }

    let had_live = live_app.exists();
    if had_live {
        rename_fn(live_app, backup_app)
            .map_err(|e| format!("moving current app {} to backup: {e}", live_app.display()))?;
    }

    if let Err(err) = rename_fn(staged_app, live_app) {
        if had_live && backup_app.exists() && !live_app.exists() {
            drop(rename_fn(backup_app, live_app));
        }
        return Err(format!(
            "swapping new app into {}: {err}",
            live_app.display()
        ));
    }

    if had_live && backup_app.exists() {
        drop(fs::remove_dir_all(backup_app));
    }
    Ok(())
}

/// Progress sub-step while downloading and installing an update.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallStage {
    Downloading,
    Verifying,
    Extracting,
    Swapping,
    Relaunching,
}

impl InstallStage {
    #[must_use]
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Downloading => "downloading…",
            Self::Verifying => "verifying sha256…",
            Self::Extracting => "extracting…",
            Self::Swapping => "installing…",
            Self::Relaunching => "relaunching…",
        }
    }
}

/// Reactive UI state for the in-app updater.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum UpdateState {
    #[default]
    Idle,
    Checking,
    UpToDate {
        latest_tag: Option<String>,
    },
    Available(AvailableUpdate),
    Installing {
        tag: String,
        stage: InstallStage,
    },
    Restarting {
        tag: String,
    },
    Error(String),
}

impl UpdateState {
    pub(crate) fn begin_check(&mut self) -> bool {
        if matches!(
            self,
            Self::Checking | Self::Installing { .. } | Self::Restarting { .. }
        ) {
            return false;
        }
        *self = Self::Checking;
        true
    }

    pub(crate) fn begin_install(&mut self, tag: &str) -> bool {
        if matches!(self, Self::Installing { .. } | Self::Restarting { .. }) {
            return false;
        }
        *self = Self::Installing {
            tag: tag.to_owned(),
            stage: InstallStage::Downloading,
        };
        true
    }

    pub(crate) fn apply_backend_state(&mut self, next: Self) -> bool {
        let active_install = matches!(self, Self::Installing { .. } | Self::Restarting { .. });
        let from_check = matches!(
            next,
            Self::Idle | Self::Checking | Self::UpToDate { .. } | Self::Available(_)
        );
        if active_install && from_check {
            return false;
        }
        if matches!(next, Self::Idle) && !matches!(self, Self::Idle) {
            return false;
        }
        *self = next;
        true
    }
}

#[derive(Debug, Clone)]
pub(crate) struct UpdaterConfig {
    pub api_base: String,
    pub repo: String,
    pub current: BuildInfo,
}

impl UpdaterConfig {
    #[must_use]
    pub(crate) fn production() -> Self {
        Self {
            api_base: DEFAULT_GITHUB_API_BASE.to_owned(),
            repo: DEFAULT_GITHUB_REPO.to_owned(),
            current: BuildInfo::current(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CheckOutcome {
    UpToDate { latest_tag: Option<String> },
    Available(AvailableUpdate),
}

#[must_use]
pub(crate) fn map_check_outcome(
    outcome: Result<CheckOutcome, String>,
    silent: bool,
) -> Option<UpdateState> {
    match outcome {
        Ok(CheckOutcome::UpToDate { latest_tag }) => {
            (!silent).then_some(UpdateState::UpToDate { latest_tag })
        }
        Ok(CheckOutcome::Available(update)) => Some(UpdateState::Available(update)),
        Err(msg) => (!silent).then_some(UpdateState::Error(msg)),
    }
}

fn http_client_builder() -> reqwest::ClientBuilder {
    let ua = format!("anvil-desktop/{}", env!("CARGO_PKG_VERSION"));
    reqwest::Client::builder().user_agent(ua)
}

fn build_check_client() -> Result<reqwest::Client, String> {
    http_client_builder()
        .timeout(CHECK_TIMEOUT)
        .build()
        .map_err(|e| format!("http client init failed: {e}"))
}

fn build_download_client() -> Result<reqwest::Client, String> {
    http_client_builder()
        .connect_timeout(DOWNLOAD_CONNECT_TIMEOUT)
        .read_timeout(DOWNLOAD_READ_TIMEOUT)
        .build()
        .map_err(|e| format!("http client init failed: {e}"))
}

fn has_next_page_link(headers: &reqwest::header::HeaderMap) -> bool {
    headers
        .get_all(reqwest::header::LINK)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|link| link.split(','))
        .any(|part| {
            part.split(';')
                .skip(1)
                .any(|param| param.trim() == r#"rel="next""#)
        })
}

async fn github_get(
    client: &reqwest::Client,
    cfg: &UpdaterConfig,
    path: &str,
) -> Result<reqwest::Response, String> {
    let base = cfg.api_base.trim_end_matches('/');
    client
        .get(format!("{base}/repos/{}/{path}", cfg.repo))
        .header(ACCEPT, "application/vnd.github+json")
        .header(USER_AGENT, format!("anvil-desktop/{}", cfg.current.version))
        .send()
        .await
        .map_err(|e| format!("release check failed: {e}"))
}

async fn fetch_releases(
    client: &reqwest::Client,
    cfg: &UpdaterConfig,
) -> Result<Vec<GitHubRelease>, String> {
    let mut all = Vec::new();
    for page in 1..=MAX_RELEASE_PAGES {
        let path = format!("releases?per_page={RELEASES_PAGE_SIZE}&page={page}");
        let resp = github_get(client, cfg, &path).await?;
        let status = resp.status();
        if !status.is_success() {
            return Err(format!("GitHub Releases returned HTTP {status}"));
        }
        let has_next = has_next_page_link(resp.headers());
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| format!("reading releases response: {e}"))?;
        let releases: Vec<GitHubRelease> =
            serde_json::from_slice(&bytes).map_err(|e| format!("parsing releases JSON: {e}"))?;
        let last = releases.is_empty() || (!has_next && releases.len() < RELEASES_PAGE_SIZE);
        all.extend(releases);
        if last {
            break;
        }
    }
    Ok(all)
}

#[derive(Deserialize)]
struct CommitComparison {
    status: String,
}

async fn is_ancestor_of_running(
    client: &reqwest::Client,
    cfg: &UpdaterConfig,
    release_tag: &str,
) -> Result<bool, String> {
    let Some(running) = cfg.current.commit_sha.as_deref() else {
        return Ok(false);
    };
    let path = format!("compare/{running}...{release_tag}?per_page=1&page=2");
    let resp = github_get(client, cfg, &path).await?;
    let status = resp.status();
    if status == StatusCode::NOT_FOUND {
        return Ok(false);
    }
    if !status.is_success() {
        return Err(format!("GitHub compare returned HTTP {status}"));
    }
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("reading compare response: {e}"))?;
    let comparison: CommitComparison =
        serde_json::from_slice(&bytes).map_err(|e| format!("parsing compare JSON: {e}"))?;
    Ok(matches!(comparison.status.as_str(), "behind" | "identical"))
}

pub(crate) async fn check_for_update(cfg: &UpdaterConfig) -> Result<CheckOutcome, String> {
    let client = build_check_client()?;
    let releases = fetch_releases(&client, cfg).await?;
    let Some(candidate) = select_latest_desktop_release(&releases) else {
        return Ok(CheckOutcome::UpToDate { latest_tag: None });
    };
    if compare_release(
        &cfg.current,
        &candidate.tag,
        candidate.target_commitish.as_deref(),
    ) == UpdateComparison::UpToDate
    {
        return Ok(CheckOutcome::UpToDate {
            latest_tag: Some(candidate.tag),
        });
    }

    let predates_installed = candidate
        .released_at
        .as_deref()
        .zip(installed_release_time(&releases, &cfg.current))
        .is_some_and(|(offered, installed)| offered < installed);
    if predates_installed || is_ancestor_of_running(&client, cfg, &candidate.tag).await? {
        return Ok(CheckOutcome::UpToDate {
            latest_tag: cfg.current.build_tag.clone(),
        });
    }
    Ok(CheckOutcome::Available(candidate))
}

async fn send_download(
    client: &reqwest::Client,
    url: &str,
    label: &str,
) -> Result<reqwest::Response, String> {
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("downloading {label}: {e}"))?;
    let status = resp.status();
    if !status.is_success() {
        return Err(format!("downloading {label} failed: HTTP {status}"));
    }
    Ok(resp)
}

async fn download_bytes(
    client: &reqwest::Client,
    url: &str,
    label: &str,
) -> Result<Vec<u8>, String> {
    let resp = send_download(client, url, label).await?;
    resp.bytes()
        .await
        .map(|b| b.to_vec())
        .map_err(|e| format!("reading {label}: {e}"))
}

async fn download_to_file(
    client: &reqwest::Client,
    url: &str,
    label: &str,
    dest: &Path,
) -> Result<(), String> {
    let mut resp = send_download(client, url, label).await?;
    let file = fs::File::create(dest).map_err(|e| format!("creating {}: {e}", dest.display()))?;
    let mut writer = BufWriter::new(file);
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("reading {label}: {e}"))?
    {
        writer
            .write_all(&chunk)
            .map_err(|e| format!("writing {}: {e}", dest.display()))?;
    }
    writer
        .flush()
        .map_err(|e| format!("flushing {}: {e}", dest.display()))?;
    Ok(())
}

#[must_use]
pub(crate) fn parse_team_identifier(codesign_output: &str) -> Option<String> {
    codesign_output.lines().find_map(|line| {
        let val = line.trim().strip_prefix("TeamIdentifier=")?.trim();
        (!val.is_empty() && !val.eq_ignore_ascii_case("not set")).then(|| val.to_owned())
    })
}

pub(crate) fn check_team_id_match(
    expected_team: &str,
    staged_team: Option<&str>,
) -> Result<(), String> {
    let staged_team = staged_team.ok_or_else(|| {
        format!("downloaded {APP_BUNDLE_NAME} is missing a Developer ID TeamIdentifier")
    })?;
    if staged_team != expected_team {
        return Err(format!(
            "downloaded {APP_BUNDLE_NAME} TeamIdentifier mismatch (expected {expected_team}, got {staged_team})"
        ));
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn codesign_team_id(app_path: &Path) -> Option<String> {
    let out = Command::new("/usr/bin/codesign")
        .arg("-dvv")
        .arg(app_path)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    parse_team_identifier(&String::from_utf8_lossy(&out.stderr))
}

#[cfg(target_os = "macos")]
fn verify_staged_code_signature(live_app: &Path, staged_app: &Path) -> Result<(), String> {
    let Some(expected_team) = codesign_team_id(live_app) else {
        return Ok(());
    };
    let verify = Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(staged_app)
        .output()
        .map_err(|e| format!("running codesign --verify: {e}"))?;
    if !verify.status.success() {
        let stderr = String::from_utf8_lossy(&verify.stderr);
        return Err(format!(
            "downloaded {APP_BUNDLE_NAME} failed code signature verification: {}",
            stderr.trim()
        ));
    }
    let staged_team = codesign_team_id(staged_app);
    check_team_id_match(&expected_team, staged_team.as_deref())
}

#[cfg(not(target_os = "macos"))]
fn verify_staged_code_signature(_live_app: &Path, _staged_app: &Path) -> Result<(), String> {
    Ok(())
}

fn extract_verified_app(archive_path: &Path, stage_dir: &Path) -> Result<PathBuf, String> {
    let list_out = Command::new("tar")
        .arg("-tzf")
        .arg(archive_path)
        .output()
        .map_err(|e| format!("listing update archive: {e}"))?;
    if !list_out.status.success() {
        let stderr = String::from_utf8_lossy(&list_out.stderr);
        return Err(format!("invalid tar archive: {}", stderr.trim()));
    }
    let listing = String::from_utf8_lossy(&list_out.stdout);
    validate_tar_entries(&listing)?;

    let extract_out = Command::new("tar")
        .arg("-xzf")
        .arg(archive_path)
        .arg("-C")
        .arg(stage_dir)
        .output()
        .map_err(|e| format!("extracting update archive: {e}"))?;
    if !extract_out.status.success() {
        let stderr = String::from_utf8_lossy(&extract_out.stderr);
        return Err(format!("extracting archive failed: {}", stderr.trim()));
    }

    let staged_app = stage_dir.join(APP_BUNDLE_NAME);
    let info_plist = staged_app.join("Contents").join("Info.plist");
    let binary = staged_app
        .join("Contents")
        .join("MacOS")
        .join(APP_EXECUTABLE_NAME);
    if !info_plist.is_file() || !binary.is_file() {
        return Err(format!(
            "extracted {APP_BUNDLE_NAME} is missing Contents/Info.plist or Contents/MacOS/{APP_EXECUTABLE_NAME}"
        ));
    }
    Ok(staged_app)
}

pub(crate) async fn download_verify_and_swap(
    update: &AvailableUpdate,
    live_app: &Path,
    on_stage: impl Fn(InstallStage),
) -> Result<(), String> {
    let parent = live_app.parent().ok_or_else(|| {
        format!(
            "cannot determine parent directory of {}",
            live_app.display()
        )
    })?;
    let seq = STAGE_SEQ.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let stage_dir = parent.join(format!(".anvil-update-{pid}-{seq}"));
    let backup_app = parent.join(format!(".Anvil.app.backup-{pid}-{seq}"));

    fs::create_dir_all(&stage_dir).map_err(|e| {
        format!(
            "cannot write to {} ({e}); update via Homebrew or download the DMG",
            parent.display()
        )
    })?;

    let result = run_staged_install(update, live_app, &stage_dir, &backup_app, &on_stage).await;
    drop(fs::remove_dir_all(&stage_dir));
    result
}

async fn run_staged_install(
    update: &AvailableUpdate,
    live_app: &Path,
    stage_dir: &Path,
    backup_app: &Path,
    on_stage: &impl Fn(InstallStage),
) -> Result<(), String> {
    on_stage(InstallStage::Downloading);
    let client = build_download_client()?;
    let sums_bytes = download_bytes(&client, &update.sums_url, SHA256SUMS_ASSET).await?;
    let sums_text = String::from_utf8(sums_bytes)
        .map_err(|e| format!("{SHA256SUMS_ASSET} is not valid UTF-8: {e}"))?;
    let archive_path = stage_dir.join(&update.asset_name);
    download_to_file(
        &client,
        &update.asset_url,
        &update.asset_name,
        &archive_path,
    )
    .await?;

    on_stage(InstallStage::Verifying);
    verify_sha256sums_file(&sums_text, &update.asset_name, &archive_path)?;

    on_stage(InstallStage::Extracting);
    let staged_app = extract_verified_app(&archive_path, stage_dir)?;
    verify_staged_code_signature(live_app, &staged_app)?;

    on_stage(InstallStage::Swapping);
    swap_app_bundle_with(&staged_app, live_app, backup_app, |from, to| {
        fs::rename(from, to)
    })?;
    Ok(())
}

#[cfg(target_os = "macos")]
pub(crate) fn relaunch_app_bundle(live_app: &Path) -> Result<(), String> {
    Command::new("/usr/bin/open")
        .arg("-n")
        .arg(live_app)
        .spawn()
        .map_err(|e| format!("relaunching {}: {e}", live_app.display()))?;
    Ok(())
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn relaunch_app_bundle(_live_app: &Path) -> Result<(), String> {
    Err("relaunching .app bundles is only supported on macOS".to_owned())
}
