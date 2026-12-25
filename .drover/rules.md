# Rules

## Multi-Surface Parity
- Every user-facing feature, UI change, or API field — unless the issue is explicitly scoped to one surface (`web:`, `desktop:`, `ios:`) — MUST be implemented across all 3 surfaces in the same PR: Web WASM (`crates/anvil-web` + rebuilt `dist/`), shared Rust core + FFI (`crates/anvil-client` + `crates/anvil-ffi`), macOS GPUI desktop (`crates/anvil-desktop`), and the thin SwiftUI iOS/iPad shell (`apple/`). (enforced by: PR review)

## Rust Core Single Source of Truth
- Keep HTTP/SSE (native + `wasm32`), models, caching, routing, diff/markdown/syntax parsing, themes, keyboard shortcuts, and formatters in `crates/anvil-client` — never duplicate business logic in `crates/anvil-web`, `crates/anvil-desktop`, or `apple/` views. Zero hand-written JS SPA modules in `dist/`. (enforced by: `core/arch` via `.drover/arch.toml`, `scripts/check-ui.mjs`, and PR review)

## File Size
- A new feature gets its own file or folder with its tests beside it. A Rust or Swift file stays within 600 lines; the larger ones in `.drover/arch-baseline.txt` only shrink, so never raise or add an entry, and run `./.gatekeeper/run baseline core/arch` after shrinking one. (enforced by: `core/arch` for size, PR review for placement and baseline edits)

## GPUI 0.3.0 Launch Rule
- Never wrap `cx.open_window(...)` in `drop(...)` (it returns a `Task` and dropping cancels window creation); always call `.detach_and_log_err(cx)`, `cx.activate(true)`, set a window title via `TitlebarOptions`, and register `cx.on_window_closed` quit handling in `crates/anvil-desktop/src/ui/mod.rs`. (enforced by: `rust/test` via `crates/anvil-desktop/src/model/tests.rs`)

- Keep Rust, TypeScript and TSX source and tests free of comments except a single line of public API documentation, `// SAFETY:` directly above unsafe code and issue-linked `// TODO(#N)` notes (enforced by: core/arch). See [public API contracts](../docs/public-contracts.md) for field and error semantics.
