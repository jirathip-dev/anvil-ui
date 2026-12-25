# Client parity

Keep user-visible rules in `crates/anvil-client`. The web and GPUI apps call that crate
directly. Apple uses the same behavior through `anvil-ffi`. The design contract in
`design/ui.json` matches Drover. It covers semantic colors, syntax, spacing, freshness and
motion. System appearance is the default. Light and Dark are the two overrides.

## Checks for a change

1. Run `node scripts/design.mjs --write` after editing the design contract. Compare that
   file with Drover using `cmp design/ui.json ../drover-ui/design/ui.json` in sibling
   checkouts. The adapters check their own contract
   without cloning a second repository.
2. Build the checked-in release with `scripts/build-web.sh` after changing Rust shared
   with the browser. Run `node scripts/check-ui.mjs` and
   `node --test scripts/ui.test.mjs scripts/logo.test.mjs`.
   The UI gate checks contrast on three backgrounds, generated values and expected adapter calls. Mutation tests deliberately
   disconnect a renderer to check that the gate rejects drift.
3. Run `cargo nextest run --locked --workspace` and `./.gatekeeper/run check`. Rust tests
   exercise the rules that drive the renderers, including check freshness, PR timelines,
   optional issue links, draft protection, Unicode syntax runs and Markdown routes.
4. For Apple, rebuild the bindings with `scripts/build-apple-ffi.sh` and run
   `swift test --package-path apple/AnvilUI`. Build the Anvil scheme for iOS Simulator. Check the native
   sheet and sidebar layouts on an iPhone and an iPad.
5. Run `node scripts/browser.mjs chromium 320 light`, `node scripts/browser.mjs chromium 390 dark`,
   `node scripts/browser.mjs chromium 1280 light`, `node scripts/browser.mjs webkit 390 light`
   and `node scripts/browser.mjs webkit 1280 dark`. Use a local Playwright installation,
   setting `PLAYWRIGHT_CORE` to its package path when needed. The driver intercepts API calls
   using `design/forge.json`. All write tests must stay on this synthetic forge. Set `CAPTURES`
   to a private directory outside the checkout for screenshots.

## Layout review

Review the same states in both appearances on each platform. Record the build, dimensions and
any missing evidence with the PR. The automated checks cannot detect every visual regression.

- Check global tabs, repo navigation, filters, quick search, settings and reconnect. Show the
  current view and a single connection indicator. Retain native glass on Apple.
- On compact screens keep Code, PRs and Issues available and put secondary destinations under More.
  Compare two-line work rows with long titles and labels. Check that failures outrank pending work,
  extra labels have a count and opening the row reveals the omitted details.
- Open a sheet, then dismiss it from the backdrop, keyboard or native swipe. Repeat with changes and
  during a submission. A dismissal must affect only the top layer and preserve saved drafts.
- Compare PR titles, states, checks and draft affordances. Check new and edit forms, source and
  target, Markdown preview, inline replies, timeline, failed requests and retry. Verify that a
  draft cannot start a merge or promotion. Preserve typed confirmation for protected targets.
- Open the merge sheet, push to the PR, then confirm. Nothing may merge, and the sheet must offer to load the new commits.
- Compare empty, failed, pending and running checks. Only fresh active checks on a live
  connection may animate. Confirm that Reduce Motion leaves the state readable.
- Inspect code, folders, Markdown, commits, branches, comparisons, diffs, statistics, issues
  and protection settings. Check long identifiers and multilingual content at narrow widths.
  Check native text selection, accessibility sizes and scrolling separately.
- Exclude real forge data, credentials and private screenshots from commits.
