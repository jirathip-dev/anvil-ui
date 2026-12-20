//! Native macOS GPUI desktop client for Anvil consuming [`anvil_client`] directly.
//!
//! Pure-Rust domain/controller/highlighter/markdown/backend logic lives in `model` and compiles
//! cross-platform (including Linux CI), while the native GPUI Metal/AppKit views live in `ui`
//! under `#[cfg(target_os = "macos")]`.

#[cfg_attr(
    not(target_os = "macos"),
    allow(
        dead_code,
        reason = "model items are consumed by the macOS GPUI ui module"
    )
)]
mod model;
#[cfg(target_os = "macos")]
mod ui;

use std::io::Write;
use std::process::ExitCode;

use crate::model::config::{CliOutcome, default_prefs_path, load_prefs, parse_launch};

/// Entrypoint invoked by the `anvil-desktop` binary.
pub fn run() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let prefs_path = default_prefs_path();
    let saved = prefs_path.as_deref().map_or_default(load_prefs);
    let env_url = std::env::var("ANVIL_URL").ok();
    let env_token = std::env::var("ANVIL_TOKEN").ok();
    let env_actor = std::env::var("ANVIL_ACTOR").ok();
    match parse_launch(
        &args,
        env_url.as_deref(),
        env_token.as_deref(),
        env_actor.as_deref(),
        saved,
        prefs_path,
    ) {
        Ok(CliOutcome::Help(text) | CliOutcome::Version(text)) => {
            drop(writeln!(std::io::stdout(), "{text}"));
            ExitCode::SUCCESS
        }
        Ok(CliOutcome::Run(config)) => run_gui(config),
        Err(msg) => {
            drop(writeln!(std::io::stderr(), "anvil-desktop: {msg}"));
            ExitCode::FAILURE
        }
    }
}

#[cfg(target_os = "macos")]
fn run_gui(config: crate::model::config::LaunchConfig) -> ExitCode {
    match ui::launch(config) {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            drop(writeln!(std::io::stderr(), "anvil-desktop: {msg}"));
            ExitCode::FAILURE
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn run_gui(_config: crate::model::config::LaunchConfig) -> ExitCode {
    drop(writeln!(
        std::io::stderr(),
        "anvil-desktop: the native GPUI desktop shell targets macOS"
    ));
    ExitCode::FAILURE
}
