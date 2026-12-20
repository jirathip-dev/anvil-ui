# <img src="assets/logo/anvil.svg" width="48" height="48" alt=""> anvil-ui

**The web UI for anvil: browse code, review pull requests, work issues and merge from your phone or desk, served as plain files by `anvil serve --ui-dir`.**

anvil-ui is a fast, minimal web front end for [anvil](https://github.com/jirathip-dev/anvil), the local git forge.
It shows repos, pull requests with unified or split diffs, checks and a protected merge, issues, a code browser,
commits and compares, branches, code stats and search. It is a zero-dependency app with no npm packages,
third-party bundler or transpiler: plain ES modules in `dist/@/` are bundled by `scripts/bundle-ui.mjs` (Node
built-ins only) into a single committed `dist/@/app.bundle.js` that the browser loads, and it talks only to
anvil's same-origin REST API. It installs as an app on iPhone, Android and desktop.

> **0.x:** views and settings may change between minors; anvil-ui follows anvil's API and hides views the server
> does not offer yet. anvil-ui is developed on a local anvil (with [drover](https://github.com/jirathip-dev/drover)
> running the agents) and mirrored to [GitHub](https://github.com/jirathip-dev/anvil-ui), which carries the
> releases. Related tools: [shed](https://github.com/jirathip-dev/shed),
> [anvil](https://github.com/jirathip-dev/anvil) (the forge it is a UI for),
> [drover](https://github.com/jirathip-dev/drover), [drover-ui](https://github.com/jirathip-dev/drover-ui) and
> [gatekeeper](https://github.com/jirathip-dev/gatekeeper).

## Why anvil-ui

- **Zero dependencies.** `dist/` is the app: plain ES modules concatenated into one committed `app.bundle.js` by
  a small Node built-ins-only script (`scripts/bundle-ui.mjs`), one stylesheet and a few icons. No npm packages,
  no third-party bundler, no transpiler, so what you review is what runs.
- **Built for the phone first.** Every view works at 390px; the desktop gets side-by-side diffs and wider tables.
  Add it to the Home Screen or the Dock and it opens full screen with the anvil icon ([docs/pwa.md](docs/pwa.md)).
- **Review where the code lives.** Pull requests with conversation, unified or split diffs, inline line comments,
  checks and a merge sheet; protected branches need their name typed before a merge.
- **Live.** The UI follows anvil's event stream, so new issues, pushes, checks and merges show up without a reload.
- **Keyboard first on the desktop.** `/` or `⌘K` searches code, `g p` / `g i` jump to pull requests or issues,
  `j` / `k` move, `o` opens, `?` lists them all.
- **Your colours.** Pick `clean` (dark or light, or following the OS), `github-dark` or `paper` in settings, or press
  `t` to cycle. Schemes are drover-ui's JSON format, in `dist/@/schemes/`.
- **Adapts to the server.** It probes anvil at load and hides Code, Search or Stats when the server
  does not have their API yet, instead of showing broken pages.

## Goals

- One small, fast UI for one owner's forge: read code, review, merge, file and close issues.
- Exactly what anvil's API says: no state of its own beyond the browser's preferences and drafts.
- Small enough to audit: plain ES modules in enforced layers (`lib` → `api` → `store` → `views` → `app`).

## Non-goals

- No npm packages, framework, third-party bundler or transpiler.
- No agent orchestration: lanes, queues and asks belong in drover-ui.
- No authentication of its own: it is served by anvil, on loopback or a private network
  ([SECURITY.md](SECURITY.md)).
- No offline mode.

## Install

anvil-ui ships as `anvil-ui-dist.tar.gz` on each [GitHub Release](https://github.com/jirathip-dev/anvil-ui/releases):
`build-<sha7>` from `main` and `build-staging-<sha7>` prereleases from `staging`, each with a `SHA256SUMS`. The
easy way is to let anvil fetch, check and keep it current alongside itself:

```sh
anvil self-update --ui-dir ~/.local/share/anvil-ui     # installs the newest anvil-ui release (and anvil's)
anvil serve --ui-dir ~/.local/share/anvil-ui           # or set ANVIL_UI_DIR=~/.local/share/anvil-ui
```

Or by hand:

```sh
gh release download --repo jirathip-dev/anvil-ui --pattern anvil-ui-dist.tar.gz --pattern SHA256SUMS
shasum -a 256 -c SHA256SUMS
tar -xzf anvil-ui-dist.tar.gz                          # unpacks as dist/
anvil serve --ui-dir ./dist
```

Or run it from a clone: `anvil serve --ui-dir ./dist`.

## A short tour

```sh
anvil serve --ui-dir ./dist                    # the UI and the API on http://127.0.0.1:7781
node scripts/bundle-ui.mjs                     # regenerate dist/@/app.bundle.js after editing dist/@/
node scripts/serve.mjs --upstream http://127.0.0.1:7781   # dev: serve dist/ on :7790, proxy an existing anvil
node scripts/serve.mjs --bind 0.0.0.0:7790     # open it from a phone on the same private network
./.gatekeeper/run check                        # syntax, layers, bundle sync, hygiene and unit tests
```

The URLs follow anvil's repo names, so a link is easy to type or share:

| URL | View |
|---|---|
| `/` | repos dashboard; `/?view=events` is the activity feed |
| `/{repo}/pulls`, `/{repo}/pulls/{n}` | pull requests: conversation, files (unified or split), checks, merge |
| `/{repo}/issues`, `/{repo}/issues/{n}` | issues: filters, markdown, comments, new, edit, close |
| `/{repo}/tree/{ref}/{path}`, `/{repo}/blob/{ref}/{path}` | code browser, with the folder's `README.md` rendered |
| `/{repo}/commits/{ref}`, `/{repo}/commit/{sha}`, `/{repo}/compare/{base}...{head}` | history and compares |
| `/{repo}/branches`, `/{repo}/stats`, `/{repo}/search?q=` | branches, code stats, search in a repo |

Static files live under `/@/` (`/@/app.bundle.js`, `/@/app.css`, `/@/icon.svg`). `@` cannot appear in an anvil repo
name, so no asset path can collide with a repo URL. How it is built: [docs/architecture.md](docs/architecture.md).
Everything else: [docs/README.md](docs/README.md).

## Contributing

Issues are welcome; pull requests are by invitation ([CONTRIBUTING.md](CONTRIBUTING.md)). Security reports:
[SECURITY.md](SECURITY.md). Changes: [CHANGELOG.md](CHANGELOG.md).

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your
option (`MIT OR Apache-2.0`).
