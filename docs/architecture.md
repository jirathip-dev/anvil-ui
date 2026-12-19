# anvil-ui Architecture

`anvil-ui` is a zero-build static ES-module web UI served by `anvil serve --ui-dir ./dist` with SPA fallback.

- **Data source:** Anvil REST API (`/api/v1/repos`, `/issues`, `/prs`, `/checks`, `/branches`, `/tree`, `/blob`, `/commits`, `/compare`, `/stream`).
- **Design language:** Terminal-minimal dark/light aesthetic aligned with `drover-ui`, fast keyboard navigation, zero heavy SPA framework dependencies.
- **Boundary:** Forge state (code, commits, diffs, PRs, issues, checks, mirrors) lives here; agent orchestration (lanes, queues, heavy slots, asks, scene) stays in `drover-ui`.
