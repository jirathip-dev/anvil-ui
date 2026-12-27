# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project uses
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Web, Mac and iPhone: Repos starts with "Needs a look" while checks are failing: the number of failed checks and a row
  for each open pull request, in any repository, whose newest commit has one. A row opens the pull request. Five rows
  show first, then "Show all". Nothing shows when no checks failed, and a failed load says so. The list takes one
  request and needs a server with `GET /api/v1/prs/failing` (#99).
- iPhone and iPad: swipe a pull request to open its files, or to merge it. Merge shows only for an open pull request
  whose checks all passed and that cannot conflict with its base, and it opens the usual confirmation. If the pull
  request changed in the meantime, nothing is merged and the row refreshes. VoiceOver lists the same actions (#100).
- iPhone and iPad: **App Icon** in Settings, with Match iPhone (the default), Light and Dark. The browser tab and, on
  macOS 26 or newer, the Mac app follow the system instead (#101).
- iPhone haptics: a success when a merge, comment, new item or close is accepted, an error when an action fails, and a
  light tick when the selected tab changes. Live updates stay silent (#91).
- Markdown images on web, desktop and iOS, from `![alt](path)` and a safe `<img>` subset (`src`, `alt`, `width`,
  `height`). A relative path loads from the same server at the commit being viewed. SVG is drawn as an image, never as
  markup; missing, oversized and outside images fall back to their alt text (#79).
- Milestone releases: a `v0.x.y` tag on `main` publishes the same assets with that version's changelog section as its
  notes, and the newest one is GitHub's Latest. `build-<sha7>` releases continue; `anvil self-update` and the macOS
  app's updater follow only those (#76).
- A thin native SwiftUI (`@Observable`) iPhone and iPad app under `apple/` backed by `crates/anvil-ffi`, with full
  Web UI feature parity (repos, live activity, code browser, issues, PRs with unified/split diffs and inline
  comments, commits, compare, 1-click staging-to-main promote, code stats, search, repo settings, Keychain auth,
  and TestFlight archive scripting) (#27).
- A README in the style of the sibling tools, `CONTRIBUTING.md`, `SECURITY.md`, this changelog and a docs index
  (#14).
- The anvil logo and installable PWA support: a manifest, app icons for iOS, Android and desktop, and Home Screen
  shortcuts for Repos and Activity (#13).
- Inline line comments on pull request diffs and a side-by-side split diff on wide screens (#10).
- Code stats at `/{repo}/stats` (languages, prod vs test vs docs lines, Gatekeeper baselines, largest files,
  hotspots) and a language bar on every repo page (#8).
- Code and file search: a `/` or `⌘K` modal, `/{repo}/search?q=` and search across all repos (#9).
- CI on every push and PR, and a release workflow that publishes `anvil-ui-dist.tar.gz` with `SHA256SUMS` as
  `build-<sha7>` releases for `anvil self-update --ui-dir` (#4).

### Fixed

- Build the TestFlight app with Xcode 27 on GitHub, so the iPhone swipes compile there (#110).
- iPhone and iPad load each list once at start instead of twice. The Mac app fills Repos by itself when the server
  answers only after the app started, and it asks once for a list that the server refuses (#99).
- Repos and activity show as soon as each arrives on iOS, macOS and Web, even if the server's support check is slow or
  fails. The last known repo list shows at once on start, marked as possibly out of date, and only for the same
  server. Code opens without waiting for the support check once its answer is known (#89).
- A write in another repo no longer reloads the code, commits, compare or stats screen you have open. It loads again
  only when its branch moved. Writes that come close together share one refresh, and a running refresh always
  finishes, on iOS, macOS and Web (#89).
- Merging on Web, macOS and iOS merges only the commit that was on screen when the merge sheet opened. If someone
  pushed since, nothing is merged and the sheet offers to load the new commits. Merges into branches other than `main`
  and `master` now use `merge-reviewed`, which needs a passing `drover/checks` on that commit (#90).
- The macOS app's updater picks the most recently published desktop build instead of the first one GitHub lists, and
  never offers a build older than the one running (#85).
- Code, Commits, Stats and Search no longer disappear after a fresh start or a dropped request on iOS, macOS
  and Web. A failed support check keeps the tabs you had and runs again until the server answers (#78).
- Screens that were open before support was known now load as soon as the server answers on iOS. Branch protection
  can be edited and saved only after its current settings have loaded, on iOS, macOS and Web (#78).
- Wrapped lines in README and other Markdown files flow as one paragraph, list item or quote on iOS, macOS and Web.
  Two trailing spaces or a backslash still start a new line. Issues, pull requests and comments keep every line
  break, now on Web too (#80).

### Changed

- A new look on web, macOS and iPhone. It uses Drover's Graphite greys and state colors in Light and Dark, soft raised
  cards and buttons, sunken search fields, and one soft pill for the top buttons. The tab bar floats, shrinks while you
  scroll down and grows back when you scroll up. PR and Activity rows show normal states as one colored icon with a
  spoken label and a tooltip. Words stay for failed checks and rare events. The commit code moved to the detail page, and
  so did the actor where that page names them. Amber now only means that something needs you (#98).
- Prioritize repository work on Web, GPUI and iOS. PR and issue rows show the title, state and the most
  important check or labels. Open a row for the full details. Code and Stats show language information.
  Sheets protect unsaved changes and pending submissions. Markdown preserves nested formatting (#72).

- Enforce the strict Rust and TypeScript comment policy in source and tests.
  Document reconnect behavior and the shared client contracts. See [API contracts](docs/public-contracts.md).

- New logo everywhere: a slate anvil with the branch mark above it, light and dark. It replaces every earlier logo file
  (#101).
- Refresh Light and Dark appearance, navigation and Whisper app icons (#66).
- Single-repo routes now skip eager `/api/v1/repos` fetches and render immediately in parallel with capability
  detection, and `dist/index.html` loads a single zero-dependency bundle (`dist/@/app.bundle.js`, built by
  `scripts/bundle-ui.mjs`) instead of a 43-file ES module waterfall (#52).
- The app icon is now G1, the approved full-bleed suite icon: new master logo, favicon and PWA PNGs, and the
  `#152336` brand navy in the manifest and `theme-color` (#20).
- anvil-ui is now dual-licensed `MIT OR Apache-2.0` (#14).

## [0.1.0]

The first version: a zero-build web UI for anvil, served by `anvil serve --ui-dir`.

### Added

- Repos dashboard and activity feed, live over anvil's event stream.
- Pull requests: conversation, unified diff, checks and a merge sheet that asks for the branch name before merging
  into a protected base.
- Issues: filters, markdown, comment thread, new, edit and close.
- Code browser with rendered `README.md`, commits, commit detail, compares and branches, shown when the server has
  anvil's read-only browse API.
- Colour schemes `clean` (dark, light or following the OS), `github-dark` and `paper`, and keyboard shortcuts
  (`?` lists them).
- Layers enforced on the import graph (`.drover/arch.toml`), an HTML-escaping lint and unit tests that render
  every view from hostile data.
