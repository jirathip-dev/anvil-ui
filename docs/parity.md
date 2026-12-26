# Client parity

Keep user-visible rules in `crates/anvil-client`. The web and GPUI apps call that crate
directly. Apple uses the same behavior through `anvil-ffi`. The design contract in
`design/ui.json` uses Drover's Graphite greys and state colors. It covers semantic colors, syntax,
spacing, freshness and motion. System appearance is the default. Light and Dark are the two overrides.

## Look

`crates/anvil-client/src/look.rs` owns what a state looks like. Every surface asks it and only draws.

- **Colors**: quiet grey, open blue, checking teal, passed or merged green, failed red. Amber (`needs_you`)
  only marks the typed confirmation for a protected branch.
- **Marks**: `pull_mark`, `issue_mark`, `checks_mark` and `event_row` give an icon, a tone and a label. The label is
  always spoken and shown as a tooltip. `words` is set only for failed checks, closed PRs and states that the core does
  not know, and it stays on screen.
- **Needs a look**: `needs_look` picks the rows and the count, `FailingPr` names a row, and `look_problem` words a failed
  load. A long repo name is shortened, its PR number never. The block sits above the repo filter and does not react to it. iPad lists repos in its sidebar, without this block.
- **Rows**: an Activity row leaves out its actor only when the page that it opens names them. An edited, closed or reopened
  PR, an updated issue and a check keep the actor on the row. The page shows the commit.
- **Depth**: `raised` for cards, buttons and floating bars, `sunk` for fields. `CARD_RADIUS` and `CONTROL_RADIUS` round them.
- **Tab bar**: `TabBar` decides when the bar is small and when the page fades under the title. iPhone uses the system tab
  bar, which floats, shrinks and fades by itself from iOS 26. Earlier versions keep the standard bar.

## Checks for a change

1. Run `node scripts/design.mjs --write` after editing the design contract. Compare its greys and
   state colors with Drover's own design tokens in a sibling checkout. The adapters check their
   own contract without cloning a second repository.
2. Build the checked-in release with `scripts/build-web.sh` after changing Rust shared
   with the browser. Run `node scripts/check-ui.mjs` and
   `node --test scripts/ui.test.mjs scripts/logo.test.mjs`.
   The UI gate checks contrast on the page, cards and diff lines, generated values and expected adapter calls. Mutation tests deliberately
   disconnect a renderer to check that the gate rejects drift. Text may not fade with `opacity`, because the contrast
   check only sees palette colors.
3. Run `cargo nextest run --locked --workspace` and `./.gatekeeper/run check`. Rust tests
   exercise the rules that drive the renderers, including check freshness, PR timelines,
   optional issue links, draft protection, Unicode syntax runs and Markdown routes.
4. For Apple, rebuild the bindings with `scripts/build-apple-ffi.sh` and run
   `swift test --package-path apple/AnvilUI`. Build the Anvil scheme for iOS Simulator. Check the native
   sheet and sidebar layouts on an iPhone and an iPad.
5. Run `node scripts/browser.mjs chromium 320 light`, `node scripts/browser.mjs chromium 360 dark`, `node scripts/browser.mjs chromium 390 dark`,
   `node scripts/browser.mjs chromium 1280 light`, `node scripts/browser.mjs webkit 390 light`
   and `node scripts/browser.mjs webkit 1280 dark`. Use a local Playwright installation,
   setting `PLAYWRIGHT_CORE` to its package path when needed. The driver intercepts API calls
   using `design/forge.json`. All write tests must stay on this synthetic forge. Set `CAPTURES`
   to a private directory outside the checkout for screenshots. `browser-look.mjs` checks that every
   state icon has a label, that line numbers and pressed buttons have 4.5:1 contrast as drawn, that the tab bar shrinks and grows back and that the last row clears it.
   `browser-needs-look.mjs` checks 0, 1, 5 and 12 failing pull requests, a failed load, a stream that is refused at first, a slow capability check,
   and that a first and a later visit ask once and requests do not grow with the repos.
   `browser-late-support.mjs` checks that an open issue, its comments and a preview link commits once a slow capability check
   answers, without another load and without touching a comment being written.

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
- Open the merge and promote sheets while checks are still loading. Both must say so in grey, then show the result without being reopened.
  A live update keeps the last result on screen until the new one arrives. Only a failed request is red.
- Compare empty, failed, pending and running checks. Only fresh active checks on a live
  connection may animate. Confirm that Reduce Motion leaves the state readable.
- Inspect code, folders, Markdown, commits, branches, comparisons, diffs, statistics, issues
  and protection settings. Check long identifiers and multilingual content at narrow widths.
  Check native text selection, accessibility sizes and scrolling separately.
- Exclude real forge data, credentials and private screenshots from commits.
