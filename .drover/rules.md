# Rules

## Multi-Surface Parity
- Every user-facing feature, UI change, or API field — unless the issue is explicitly scoped to one surface (`web:`, `desktop:`, `ios:`) — MUST be implemented across all 3 surfaces in the same PR: Web (`dist/`), shared Rust core + FFI (`crates/anvil-client` + `crates/anvil-ffi`), macOS GPUI desktop (`crates/anvil-desktop`), and the thin SwiftUI iOS/iPad shell (`apple/`). (enforced by: PR review)

## Rust Core Single Source of Truth
- Keep HTTP/SSE, models, caching, diff/markdown parsing, and formatters in `crates/anvil-client` — never duplicate business logic in `crates/anvil-desktop` GPUI views or `apple/` SwiftUI views. (enforced by: `core/arch` via `.drover/arch.toml` and PR review)

## GPUI 0.3.0 Launch Rule
- Never wrap `cx.open_window(...)` in `drop(...)` (it returns a `Task` and dropping cancels window creation); always call `.detach_and_log_err(cx)`, `cx.activate(true)`, set a window title via `TitlebarOptions`, and register `cx.on_window_closed` quit handling in `crates/anvil-desktop/src/ui/mod.rs`. (enforced by: `rust/test` via `crates/anvil-desktop/src/model/tests.rs`)
