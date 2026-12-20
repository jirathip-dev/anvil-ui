//! Binary entrypoint for the native macOS GPUI Anvil desktop app.

use std::process::ExitCode;

fn main() -> ExitCode {
    anvil_desktop::run()
}
