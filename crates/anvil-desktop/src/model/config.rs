//! Launch arguments and persistent desktop preferences.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Default local Anvil server URL.
pub(crate) const DEFAULT_SERVER_URL: &str = "http://127.0.0.1:4100";
/// Default actor/author name sent on writes.
pub(crate) const DEFAULT_ACTOR: &str = "ui";
/// Default diff auto-collapse threshold in lines (matches Web UI `prefs.collapse`).
pub(crate) const DEFAULT_COLLAPSE_LINES: u64 = 400;
/// Minimum configurable diff auto-collapse threshold (matches Web UI `prefs.collapse`).
pub(crate) const MIN_COLLAPSE_LINES: u64 = 20;
/// Maximum configurable diff auto-collapse threshold (matches Web UI `prefs.collapse`).
pub(crate) const MAX_COLLAPSE_LINES: u64 = 100_000;

/// Clamps a diff auto-collapse threshold to the supported range.
#[must_use]
pub(crate) fn clamp_collapse_lines(lines: u64) -> u64 {
    lines.clamp(MIN_COLLAPSE_LINES, MAX_COLLAPSE_LINES)
}

/// User-selectable color scheme matching `dist/@/lib/scheme.js`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SchemeChoice {
    #[default]
    Auto,
    CleanDark,
    CleanLight,
    GithubDark,
    Paper,
}

impl SchemeChoice {
    /// All choices in cycle order.
    pub(crate) const ALL: [Self; 5] = [
        Self::Auto,
        Self::CleanDark,
        Self::CleanLight,
        Self::GithubDark,
        Self::Paper,
    ];

    /// Short display label matching the Web UI settings sheet.
    #[must_use]
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::CleanDark => "clean-dark",
            Self::CleanLight => "clean-light",
            Self::GithubDark => "github-dark",
            Self::Paper => "paper",
        }
    }

    /// Next scheme in cycle order (`t` shortcut).
    #[must_use]
    pub(crate) const fn next(self) -> Self {
        match self {
            Self::Auto => Self::CleanDark,
            Self::CleanDark => Self::CleanLight,
            Self::CleanLight => Self::GithubDark,
            Self::GithubDark => Self::Paper,
            Self::Paper => Self::Auto,
        }
    }
}

/// Diff presentation mode (unified vs. side-by-side split).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DiffMode {
    #[default]
    Unified,
    Split,
}

impl DiffMode {
    /// Short display label.
    #[must_use]
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Unified => "unified",
            Self::Split => "split",
        }
    }

    /// Toggles between unified and split (`u` shortcut).
    #[must_use]
    pub(crate) const fn toggled(self) -> Self {
        match self {
            Self::Unified => Self::Split,
            Self::Split => Self::Unified,
        }
    }
}

/// Persistent desktop preferences (stored in `~/.config/anvil-desktop/prefs.json`).
///
/// Intentionally has no `allow_main` field: protected-branch merges always require explicit
/// typed confirmation per merge.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub server_url: String,
    pub actor: String,
    pub scheme: SchemeChoice,
    pub diff: DiffMode,
    pub collapse_lines: u64,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            server_url: DEFAULT_SERVER_URL.to_owned(),
            actor: DEFAULT_ACTOR.to_owned(),
            scheme: SchemeChoice::Auto,
            diff: DiffMode::Unified,
            collapse_lines: DEFAULT_COLLAPSE_LINES,
        }
    }
}

impl std::fmt::Debug for Prefs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Prefs")
            .field("server_url", &self.server_url)
            .field("actor", &self.actor)
            .field("scheme", &self.scheme)
            .field("diff", &self.diff)
            .field("collapse_lines", &self.collapse_lines)
            .finish()
    }
}

impl Prefs {
    /// Normalizes out-of-range or blank fields back to safe defaults.
    pub(crate) fn sanitize(&mut self) {
        if self.server_url.trim().is_empty() {
            DEFAULT_SERVER_URL.clone_into(&mut self.server_url);
        }
        if self.actor.trim().is_empty() {
            DEFAULT_ACTOR.clone_into(&mut self.actor);
        }
        self.collapse_lines = clamp_collapse_lines(self.collapse_lines);
    }
}

/// Session-only CLI/environment overrides kept separate from persisted [`Prefs`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LaunchOverrides {
    pub server_url: Option<String>,
    pub actor: Option<String>,
}

/// Resolved launch configuration combining CLI flags, environment variables, and saved prefs.
#[derive(Clone, PartialEq, Eq)]
pub struct LaunchConfig {
    /// Persisted preferences loaded from disk (never mutated by CLI/env launch overrides).
    pub saved_prefs: Prefs,
    /// Temporary CLI/environment overrides active for this session only.
    pub overrides: LaunchOverrides,
    pub token: Option<String>,
    pub prefs_path: Option<PathBuf>,
}

impl LaunchConfig {
    /// Effective server URL for this session (override if set, otherwise saved preference).
    #[must_use]
    pub(crate) fn effective_server_url(&self) -> &str {
        self.overrides
            .server_url
            .as_deref()
            .unwrap_or(&self.saved_prefs.server_url)
    }

    /// Effective actor name for this session (override if set, otherwise saved preference).
    #[must_use]
    pub(crate) fn effective_actor(&self) -> &str {
        self.overrides
            .actor
            .as_deref()
            .unwrap_or(&self.saved_prefs.actor)
    }
}

impl std::fmt::Debug for LaunchConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LaunchConfig")
            .field("saved_prefs", &self.saved_prefs)
            .field("overrides", &self.overrides)
            .field("token", &self.token.as_ref().map(|_| "[REDACTED]"))
            .field("prefs_path", &self.prefs_path)
            .finish()
    }
}

/// Result of parsing CLI arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliOutcome {
    Run(LaunchConfig),
    Help(String),
    Version(String),
}

/// CLI usage text.
pub(crate) const CLI_HELP: &str = "Usage: anvil-desktop [--url <URL>] [--token <TOKEN>] [--actor <NAME>] [--version]\n\nEnvironment:\n  ANVIL_URL    Base URL of the Anvil server (default: http://127.0.0.1:4100)\n  ANVIL_TOKEN  Optional Bearer token for authenticated proxies\n  ANVIL_ACTOR  Author/actor name for writes (default: ui)\n";

/// Default path for persisted preferences (`$HOME/.config/anvil-desktop/prefs.json`).
#[must_use]
pub(crate) fn default_prefs_path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    if home.is_empty() {
        return None;
    }
    Some(
        PathBuf::from(home)
            .join(".config")
            .join("anvil-desktop")
            .join("prefs.json"),
    )
}

/// Loads preferences from `path`, falling back to defaults if missing or invalid.
#[must_use]
pub(crate) fn load_prefs(path: &std::path::Path) -> Prefs {
    let Ok(bytes) = std::fs::read(path) else {
        return Prefs::default();
    };
    let mut prefs = serde_json::from_slice::<Prefs>(&bytes).unwrap_or_default();
    prefs.sanitize();
    prefs
}

/// Persists preferences to `path`, creating parent directories when needed.
pub(crate) fn save_prefs(path: &std::path::Path, prefs: &Prefs) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_vec_pretty(prefs).map_err(|e| e.to_string())?;
    std::fs::write(path, json).map_err(|e| e.to_string())
}

/// Parses CLI arguments and environment overrides on top of `saved` without mutating `saved`.
pub(crate) fn parse_launch(
    args: &[String],
    env_url: Option<&str>,
    env_token: Option<&str>,
    env_actor: Option<&str>,
    mut saved: Prefs,
    prefs_path: Option<PathBuf>,
) -> Result<CliOutcome, String> {
    saved.sanitize();
    let mut overrides = env_overrides(env_url, env_actor);
    let mut token = env_token.filter(|s| !s.is_empty()).map(str::to_owned);
    let mut idx = 0;
    while let Some(arg) = args.get(idx) {
        match arg.as_str() {
            "-h" | "--help" => return Ok(CliOutcome::Help(CLI_HELP.to_owned())),
            "-V" | "--version" => {
                let info = super::updater::BuildInfo::current();
                return Ok(CliOutcome::Version(format!(
                    "anvil-desktop {}",
                    info.display_version()
                )));
            }
            "--url" => {
                idx += 1;
                let val = next_flag_value(args, idx, "--url")?;
                overrides.server_url = non_blank(&val);
            }
            "--token" => {
                idx += 1;
                let val = next_flag_value(args, idx, "--token")?;
                token = if val.is_empty() { None } else { Some(val) };
            }
            "--actor" => {
                idx += 1;
                let val = next_flag_value(args, idx, "--actor")?;
                overrides.actor = non_blank(&val);
            }
            other => return Err(format!("unknown argument: {other}")),
        }
        idx += 1;
    }
    Ok(CliOutcome::Run(LaunchConfig {
        saved_prefs: saved,
        overrides,
        token,
        prefs_path,
    }))
}

fn non_blank(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn env_overrides(env_url: Option<&str>, env_actor: Option<&str>) -> LaunchOverrides {
    LaunchOverrides {
        server_url: env_url.and_then(non_blank),
        actor: env_actor.and_then(non_blank),
    }
}

fn next_flag_value(args: &[String], idx: usize, flag: &str) -> Result<String, String> {
    args.get(idx)
        .cloned()
        .ok_or_else(|| format!("missing value for {flag}"))
}
