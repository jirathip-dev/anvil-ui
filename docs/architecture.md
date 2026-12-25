# anvil-ui Architecture

Status: **migrated to Leptos CSR WASM (`crates/anvil-web`) in issue #59.** Target branch: `staging`. Sections 0–9 below preserve the original design/contract notes from issue #1; see "Implementation notes" for the current build.
Companion: `docs/design.md` (what the user sees). This doc covers how it is built: layers, module layout, router, API contract, state and caching, the Anvil changes needed, and the implementation plan with tests.

`anvil-ui` is a zero-hand-written-JS web UI compiled from Rust (`crates/anvil-web`, Leptos CSR over `crates/anvil-client`) to WebAssembly. It is served by Anvil (`anvil serve --ui-dir ./dist`) and talks only to Anvil's same-origin REST API. No npm runtime packages: `scripts/build-web.sh` builds `crates/anvil-web` for `wasm32-unknown-unknown`, runs `wasm-bindgen` + `wasm-opt -Oz`, and emits `dist/@/anvil_web.js` + `dist/@/anvil_web_bg.wasm`.

**Boundary.** Forge state (code, commits, diffs, PRs, issues, checks, mirrors) is shown here. Agent orchestration (lanes, queues, asks, scenes) stays in `drover-ui`.

### Implementation notes (impl stage)

- **Scope:** every view in the issue is built. Code, Commits, Compare and full Branches use the git-browse API from anvil PR #6 (anvil issue #3, open, not merged at the time of writing). The UI probes `GET /repos/{first}/branches` at boot: 200 turns those views on; 404 (today's `staging`) hides them. Nothing is mocked. Mirror status (A5) and native PR comments (A6) still don't exist, so they are not shown; the PR conversation shows the linked issue's thread and posts comments there.
- **Browse shapes follow PR #6, not the §4.2 proposal:** ref and path are one path tail (`tree/{ref}/{path}`, server resolves slash refs); tree entries use `kind`; blobs carry `content`, `binary`, `too_large`, `lines`; commits use `limit`/`skip` and return `{commits, has_more}`; compare returns `ahead_by`/`behind_by`, `commits`, `diff`, `diff_truncated`.
- **Serving:** PR #6's `--ui-dir` serves real files and falls back to `index.html`, including for missing assets. The dev server mirrors that, except it returns 404 for a missing file under `/@/`.
- **Tests:** unit and integration tests run natively via `cargo nextest run --workspace` across `crates/anvil-client`, `crates/anvil-web`, `crates/anvil-ffi`, and `crates/anvil-desktop`, supplemented by `scripts/check-ui.mjs` for CSP, theme tokens, and `dist/` WASM output invariants.
- **Merge sheet:** `[cancel] [merge into main]` on one row, as in the mockup. The base used for `mergeBody` comes from the server's PR object, never from the page.
- Anvil numbers issues and PRs from one sequence, so PR numbers skip issue numbers.
- **Search (#9):** `api.search(repo, q)` calls `GET /repos/{r}/search?q=` or, with no repo, `GET /search?q=` (anvil #13). `lib/search.js` normalises `{files, matches:[{path, line, text}]}`; a file may be a path or `{path, repo?, ref?}`, cross-repo items carry `repo` (or come as `{results:[{repo, files, matches}]}`), and anything that can't be linked is dropped. Missing `ref` falls back to the repo's default branch. A 404 shows "search not available on this server". Search is offered only with `browse`, because results open blobs. Blob lines get `class="hl"` from `ctx.target` (the URL fragment), since `pushState` doesn't update `:target`.
- **Live refresh and saved list (#89):** The tick, cache and storage rules in §5 are replaced by "Client state and reconnects" in `docs/public-contracts.md`. The web client keeps the last repo list under `anvil.saved` in `localStorage`.
- **Leptos CSR WASM build (#59):** Replaced the retired vanilla JS SPA with `crates/anvil-web` (Leptos CSR over `crates/anvil-client`). Run `./scripts/build-web.sh` after editing `crates/anvil-web` or `crates/anvil-client` to regenerate `dist/@/anvil_web.js` and `dist/@/anvil_web_bg.wasm`. `node scripts/check-ui.mjs` (run by `./.gatekeeper/run check`) verifies `dist/index.html`, `dist/@/anvil_web.js`, `dist/@/anvil_web_bg.wasm`, scheme JSON tokens, CSP compliance, and the absence of retired hand-written JS modules.

---

## 0. Ground truth this plan is built on

Checked against `anvil` `staging` @ `cfbd156`:

- REST routes: `anvil:crates/server/src/api.rs` `router()`. Types: `anvil:crates/core/src/model.rs`.
- The REST API has **no auth** (only `/mcp` checks a Bearer key). The UI sends no credentials.
- Every handler error is `400 {"error": "..."}` (500 for internal). There are no 404s.
- Timestamps are **Unix seconds** (`db.rs` `now_ts`).
- `/api/v1/stream` is SSE: event `update`, data `init` once on connect and then `tick` on every write. No payload.
- Merge protection is in `service.rs` `merge_pr`: base `main` or `master` is refused unless `allow_main: true`.
- Repo names are `[A-Za-z0-9._-]{1,100}`, not starting with `.`, no `..` (`git.rs` `validate_repo_name`).
- `/git/{*rest}` is Anvil's smart-HTTP route, so a repo **named `git`** can't have a UI URL `/git/...`. The same goes for `api` (only `/api/v1/*` is taken, but it's confusing). See §6, item A8.
- `anvil serve` has `--bind` only. There's no static serving.

The issue's endpoint list (`/tree`, `/blob`, `/commits`, `/commit`, `/compare`, `/branches` with SHAs, mirror status, PR comments) **does not exist in Anvil yet**. Design §0 has the full table. This plan therefore has two parts: **build now** against the real API, and **contract proposals** for the missing endpoints, which become Anvil issues.

---

## 1. Layers

`anvil-ui` has no `.drover/arch.toml` yet. This plan adds one, modelled on Anvil's (`core` → `server` → `cli`), and `scripts/check-ui.mjs` enforces it on the `import` graph (Gatekeeper's `[scope] graphs` is empty and has no JS graph pack).

```toml
# .drover/arch.toml (new)
[[layer]]
name = "lib"      # pure: no DOM, no fetch, no storage, no timers
paths = ["dist/@/lib/**"]
may_use = []

[[layer]]
name = "api"      # HTTP only; fetch is injected
paths = ["dist/@/api/**"]
may_use = ["lib"]

[[layer]]
name = "store"    # cache, live stream, prefs
paths = ["dist/@/store/**"]
may_use = ["lib", "api"]

[[layer]]
name = "views"    # render (pure string) + bind (DOM)
paths = ["dist/@/views/**"]
may_use = ["lib", "store"]

[[layer]]
name = "app"      # entry: wires everything
paths = ["dist/@/app.js"]
may_use = ["lib", "api", "store", "views"]
```

Rules on top of the table, also enforced by `check-ui.mjs`:

- Only relative specifiers ending in `.js`. No bare specifiers (`"react"`), no `http(s)://` imports, no `import()` of computed strings.
- `lib/**` must not reference `document`, `window`, `fetch`, `localStorage`, `EventSource`, `setTimeout`. That keeps it importable by `node --test` unchanged.
- View modules may touch the DOM **only inside `bind()`**, never at module top level. `render()` stays pure, so views are testable in Node without a fake DOM.

Views do not import `api` directly; they go through `store`. That way every read is cached and every write invalidates the cache.

---

## 2. Module layout (`dist/`)

```
dist/
  index.html          shell: <meta theme-color>, #app, <script type=module src="/@/app.bundle.js">
  @/                  all static assets live under /@/ (see "Asset prefix" below)
    app.js            entry: boot prefs + scheme, start router + live stream, global key handler
    app.bundle.js     (retired in #59; replaced by compiled `anvil_web.js` + `anvil_web_bg.wasm` via `scripts/build-web.sh`)
    app.css           tokens, layout, rows, tags, sheets, diff, markdown (one file)
    schemes/          clean.json  github-dark.json  paper.json   (verbatim from drover-ui)
    lib/
      html.js         esc(), html`` tagged template, Safe, raw-only-from-trusted
      md.js           safe markdown subset -> Safe
      diff.js         unified diff parser, split-view pairing, intra-line emphasis
      route.js        route table, match(path, branches) -> {view, params}, href builders
      checks.js       free-text check state -> ok|warn|bad|other, summary roll-up
      merge.js        isProtected(base), mergeBody({base, typed, actor})
      keys.js         key sequence reducer (g r, j/k, 1-3...) -> action, pure
      fmt.js          relative time from unix secs, counts, short sha, sizes
      scheme.js       scheme JSON -> CSS text, auto (prefers-color-scheme) resolution
    api/
      client.js       request(method, path, body) over injected fetch; ApiError normalisation
      anvil.js        one function per endpoint (§4), returns parsed model objects
      caps.js         feature set: which views the server supports (§4.3)
    store/
      cache.js        keyed SWR cache, in-flight dedupe, LRU, invalidation (§5)
      live.js         EventSource wrapper: state (live|retry|down), debounced tick -> invalidate
      prefs.js        localStorage prefs (scheme, diff mode, collapse threshold, actor)
      drafts.js       composer drafts per issue/PR, sessionStorage
    views/
      dom.js          mount(root, Safe), event delegation via data-act, focus/scroll keep
      shell.js        header, breadcrumb, live dot, tab bar (phone bottom / desktop top)
      repos.js  events.js
      prs.js  pr.js (detail, checks tab, merge sheet)  diffview.js
      issues.js  issue.js  composer.js
      branches.js  help.js  settings.js
      (later, when Anvil has the endpoints: code.js  blob.js  commits.js  commit.js  compare.js)
```

The bootstrap placeholder app.js at the top of dist moved to `dist/@/app.js`.

**Asset prefix `/@/`.** With history routing and an SPA fallback, `/lib/pulls` must mean "repo `lib`, PR list" and never a static folder. `@` can't appear in a repo name, so nothing under `/@/` can collide with a repo URL. In the shell it is an ordinary folder name with no quoting needed, unlike `~`. `index.html` uses absolute `/@/...` URLs so deep links work. Modules import each other relatively (`./lib/html.js`).

**One CSS file.** Tokens and component rules share a single `app.css`. The scheme JSON is applied as custom properties on `<html>`'s style via CSSOM (`style.setProperty`), not an inline `<style>`, so it still works under Anvil's CSP `default-src 'self'` (design §1).

---

## 3. Router

History API with clean paths (the README's URL scheme). This needs Anvil to serve `index.html` for unknown non-API paths (§6, item A1). Until then, `serve.mjs` (new, in scripts) provides the fallback (§7, step 12).

| Path | View | Needs Anvil change |
|---|---|---|
| `/` | repos (`?view=events` switches to the events feed) | — |
| `/{repo}` | redirect → `/{repo}/pulls` (→ `/{repo}/tree/{default}` once code exists) | — |
| `/{repo}/pulls` `?state=all` | PR list | — |
| `/{repo}/pulls/{n}` · `/files` · `/checks` | PR detail, tab in the path so it can be deep-linked | — |
| `/{repo}/issues` `?state=all&q=` | issue list | — |
| `/{repo}/issues/new` | issue create | — |
| `/{repo}/issues/{n}` | issue detail + composer | — |
| `/{repo}/branches` | branches (names now; SHAs and mirrors later) | A4, A5 for the full view |
| `/{repo}/tree/{ref}/{path*}` · `/blob/{ref}/{path*}` | code | A2 |
| `/{repo}/commits/{ref}` · `/commit/{sha}` | commits | A3 |
| `/{repo}/compare/{base}...{head}` | compare | A3 |
| `/{repo}/stats` · `/stats/{ref}` | code stats (default branch when no ref) | anvil #12 (§4.5) |
| anything else | one-line `not found` | — |

`lib/route.js` details, all unit-tested:

- `match(pathname, search)` is pure and returns `{view, params}` or `{view:'notfound'}`.
- **Refs with slashes** (`drover/issue-1`) in `tree/{ref}/{path}` and `blob/{ref}/{path}`: `match()` doesn't split them. It passes everything after `tree/` or `blob/` through as `params.rest`, and Anvil's git-browse endpoints resolve the ref (`views/code.js` → `api.tree(repo, rest)`).
- Each path segment is decoded with `decodeURIComponent`, and builders encode with `encodeURIComponent`. `{n}` must be digits, or the result is not found.
- `href.*()` builders are the only way views build links. No hand-concatenated URLs.
- Navigation: one delegated `click` handler on `a[href^="/"]` (skipped when a modifier key is held, for `target=_blank`, or for `/api/` and `/git/` links), then `pushState` and render. `popstate` triggers a render. Each navigation gets a route token, so a late response for an old route is dropped.
- Keyboard `g r` / `g p` / `g i` ... resolve to `href` targets through `keys.js` → `route.js`.

---

## 4. API client contract

`api/client.js`:

- `request(method, path, body?, {signal})` → JSON. Base is same-origin `/api/v1`. Headers are `Accept: application/json`, plus `Content-Type: application/json` when there's a body.
- Errors are normalised to `ApiError {status, message}`. `status` is 0 for network failure; `message` is the server's `{error}` text, shown verbatim (design §2).
- `fetch` is injected (`createClient(fetchImpl)`), so tests stub it without globals.
- Writes send `actor` (comments send `author`) from `prefs.actor`, default `"ui"`, editable in `[⚙]`. Anvil accepts but doesn't verify it (see A7).

### 4.1 Built now: endpoints that exist today

| Function | HTTP | Body / query | Returns (model.rs) |
|---|---|---|---|
| `repos()` | `GET /repos` | — | `RepoInfo[]` `{name, path, default_branch, branches[], open_issues, open_prs}` |
| `issues(repo, {open})` | `GET /repos/{r}/issues?open=true\|false` | — | `Issue[]` |
| `issue(repo, n)` | `GET /repos/{r}/issues/{n}` | — | `Issue` `{repo, number, title, body, state, labels[], created_at, updated_at, closed_at?}` |
| `createIssue(repo, b)` | `POST /repos/{r}/issues` | `{title, body, labels[], actor}` | `Issue` |
| `updateIssue(repo, n, patch)` | `PATCH /repos/{r}/issues/{n}` | any of `{title, body, state, labels[]}` + `actor` | `Issue` |
| `comments(repo, n)` | `GET /repos/{r}/issues/{n}/comments` | — | `IssueComment[]` `{id, author, body, created_at, ...}` |
| `comment(repo, n, body)` | `POST /repos/{r}/issues/{n}/comments` | `{body, author}` | `IssueComment` |
| `prs(repo, {open})` | `GET /repos/{r}/prs?open=` | — | `PullRequest[]` |
| `pr(repo, n)` | `GET /repos/{r}/prs/{n}` | — | `PullRequest` `{number, issue?, head_branch, base_branch, title, body, head_sha, state, labels[], merge_sha?, created_at, updated_at, merged_at?}` |
| `prDiff(repo, n)` | `GET /repos/{r}/prs/{n}/diff` | — | `{diff: string}` (raw unified, 3-dot) |
| `merge(repo, n, body)` | `POST /repos/{r}/prs/{n}/merge` | from `lib/merge.js` only (§4.4) | `PullRequest` |
| `checks(repo, sha)` | `GET /repos/{r}/checks/{sha}` | — | `CheckRun[]` `{name, state, summary, updated_at}` |
| `events({repo, limit})` | `GET /events?repo=&limit=` | — | `ForgeEvent[]` `{seq, ts, repo, kind, actor, data}` |
| `stream()` | `GET /stream` (EventSource) | — | `update` events, data `init` \| `tick` |

The UI does not use create-repo, set-check or webhooks. Those are agent and CLI operations. Since #11 it uses create-PR and merge only for the one-click `staging → main` promotion on Compare (after the base name is typed), `GET`/`PATCH /protection` and `POST /mirror` (leak check always on) on `/{repo}/settings`.

### 4.2 Proposed: contracts for missing endpoints (input to Anvil issues)

These are the shapes the UI would consume. They live here so the Anvil issues and the UI agree. Nothing in `dist/` calls them until Anvil ships them, so there are no mocks in production code.

| Need | Proposed endpoint | Response |
|---|---|---|
| A2 tree | `GET /repos/{r}/tree/{ref}?path=` | `{ref, sha, path, entries:[{name, type:"tree"\|"blob"\|"commit", size?, mode}]}` |
| A2 blob | `GET /repos/{r}/blob/{ref}?path=` | `{ref, sha, path, size, binary, truncated, text?}` (text omitted if binary) |
| A3 log | `GET /repos/{r}/commits/{ref}?limit=&before=` | `[{sha, parents[], author, email, ts, subject}]` |
| A3 commit | `GET /repos/{r}/commit/{sha}` | `{sha, parents[], author, ts, subject, body, diff}` |
| A3 compare | `GET /repos/{r}/compare/{base}...{head}` | `{base, head, ahead, behind, commits:[...log rows], diff}` |
| A4 branches | `GET /repos/{r}/branches` | `[{name, sha, ahead, behind, protected, last:{subject, ts}}]` (relative to default branch) |
| A5 mirrors | `GET /repos/{r}/mirrors` | `[{remote_url, branch, last_sha?, last_push_at?, leak_check, last_error?}]` |
| A6 PR comments / edit | `GET`·`POST /repos/{r}/prs/{n}/comments`, `PATCH /repos/{r}/prs/{n}` `{title?, body?, state?}` | same shapes as issue comments / `PullRequest` |
| capabilities | `GET /health` gains `{version, features:["tree","commits",...]}` | — |

Paths take `path` as a query parameter, not a path tail, so refs containing `/` stay unambiguous on the server.

### 4.3 Capabilities

`api/caps.js` exposes `has(feature)`. Today `/health` has no feature list and missing routes return `400`, the same as bad input, so the UI can't probe them. Until A9 lands, `caps` is a static set of what `cfbd156` supports. Once A9 lands, `caps` reads `features` from `/health` at boot and falls back to the static set. Tabs and routes for unsupported features are hidden; a direct link to one shows `not available on this server`.

### 4.4 Merge body (the only path to `allow_main`)

```js
// lib/merge.js (pure)
isProtected(base)            // base === 'main' || base === 'master'  (mirrors service.rs exactly)
mergeBody({base, typed, actor})
  // not protected            -> {actor}
  // protected, typed !== base -> null   (caller must not send; button disabled)
  // protected, typed === base -> {allow_main: true, actor}
```

`api.merge()` accepts only an object produced by `mergeBody`; it's a frozen object tagged with a module-private symbol, so a view can't hand-build `{allow_main:true}`. The only caller is the `merge-confirm` action in `app.js`, which builds the body from the sheet that `mergeSheet()` in `views/pr.js` renders. No pref, URL parameter or key sends it. The `m` key opens the sheet and nothing else. All of this is unit-tested (§7).

### 4.5 Code stats (anvil issue #12)

`stats(repo, ref)` → `GET /repos/{r}/stats/{ref}` (ref is a path tail, like `commits`). Not in Anvil yet. After the first render, `detectStats` asks up to three repos for their default branch's stats: any answer other than 404 turns on `caps.has("stats")`; a 404 tries the next repo, since an empty repo 404s too. A server that lists `features` in `/health` isn't probed. With `stats` on, every repo page shows a language strip (bar, top three languages, `prod % / test %` chip) linking to the Stats tab.

Shape the UI reads (`lib/stats.js`; every field optional, missing numbers show `—`, never 0):

```
{ ref, commit,
  languages: [{name, loc, bytes, files}],          // or {Rust: {loc, files}} / {Rust: 123}
  prod_loc, test_loc, docs_loc, config_loc, total_loc,
  test_pct,                                         // 0..100; only used when prod_loc + test_loc is 0
  largest_files: [{path, language, loc, prod_loc, test_loc}],   // top 10
  hotspots_14d: [{path, commits}],                  // top 10
  gatekeeper: {duplication_ceiling, test_ratio_ceiling, complexity_baseline, dead_code_baseline} }
```

Test % is `test_loc / (prod_loc + test_loc)`, so the chip agrees with the bar. Latest check status comes from the existing `GET /repos/{r}/checks/{commit}`, not from the stats response. Bars are SVG `<rect>`s coloured by scheme token classes (`.k-a`, `.k-link`, …), so they need no `style=` under the CSP.

---

## 5. State and caching

There's no framework store. Plain objects and a keyed cache, re-rendering the current view on change.

**Cache (`store/cache.js`)**, stale-while-revalidate:

- The key is the API path plus query (`/repos/anvil/prs/3`). An entry is `{data, at, stale, inflight}`.
- `get(key)` returns cached data right away, and starts a refetch if the entry is stale or missing. Two views asking at once share one `inflight` promise.
- Views declare their keys (`keys(params)`), so the shell knows what the current screen depends on.
- **Immutable by SHA.** A PR diff is cached under `diff@{head_sha}` and never refetched by a tick. A new `head_sha` from the PR refetch gives a new key. Future blob, tree, commit and compare-by-SHA entries work the same way.
- **Invalidation:**
  - A stream `tick` marks all entries stale and refetches only the current view's keys, debounced (default 300 ms, a pref).
  - A stream `init` after a reconnect does the same, because ticks may have been missed.
  - A successful write invalidates named keys: a comment invalidates that issue's comments and the issue; PATCH invalidates the issue and the list; merge invalidates the PR, PR list, repos, checks and events.
- **No optimistic writes.** The sheet or composer shows `…` until the server answers. On error, the input stays and the server message is shown.
- LRU capacity is a pref (default 200 entries), with memory only. Forge data is never written to storage.
- Each navigation aborts the previous view's in-flight GETs with an `AbortController`. Shared inflight requests are only aborted when no remaining view wants them.

**Live (`store/live.js`).** Wraps `EventSource('/api/v1/stream')`. Its state drives the header dot: `live` on `open`; `retry` while `readyState` is CONNECTING (the browser reconnects on its own); `down` once CLOSED, and then it retries with capped backoff (1 s → 30 s). When the tab has been hidden for longer than a set time (a pref, default 5 min), the stream closes; it reopens with an invalidate when the tab is visible again. This saves phone battery.

**Re-render without losing input.** `views/dom.js` `mount()` replaces `#app` content, then restores:

- window scroll, and the open diff file's offset;
- focus, by `data-key`;
- composer text, from `store/drafts.js`, which saves on `input` to sessionStorage keyed `repo#n`.

A tick never loses a half-typed comment.

**Prefs (`store/prefs.js`).** `localStorage` keys are namespaced `anvil.` (`anvil.scheme`, `anvil.diff`, `anvil.collapse`, `anvil.actor`, `anvil.debounce`, `anvil.cache`). They're read through a schema with defaults, so an unknown or corrupt value falls back to the default instead of breaking. The `allow_main` setting deliberately doesn't exist.

**Data migrations.** None in `anvil-ui`: it stores only prefs and drafts, and both tolerate missing or old values. Anvil-side migrations are in §6.

---

## 6. Changes needed in Anvil (separate repo, one issue each, not done here)

Mapped to Anvil's `.drover/arch.toml` layers (`core` may use nothing; `server` uses `core`; `cli` uses `core` and `server`). Each item is proposed as an Anvil issue; filing them waits on the owner's answer (design §6, question 2).

| # | Change | core | server | cli | Migration |
|---|---|---|---|---|---|
| A1 | `anvil serve --ui-dir DIR`: static files + SPA fallback (non-`/api`, `/git`, `/mcp` GETs with `Accept: text/html` → `index.html`), `Cache-Control: no-cache` on `index.html`, CSP `default-src 'self'` | — | `serve(service, bind, ui_dir: Option<PathBuf>)`, `tower-http` `ServeDir` + fallback (**new dependency** — owner gate in Anvil) | flag → `serve` | none |
| A2 | tree / blob | `git.rs` `ls_tree`, `cat_blob` (size cap, binary detect); `model.rs` `TreeEntry`, `Blob` | 2 routes | — | none |
| A3 | log / commit / compare | `git.rs` `log`, `show`, `compare` (merge-base, ahead/behind, 3-dot diff, reuse PR diff code) | 3 routes | — | none |
| A4 | branch SHAs + ahead/behind | `git.rs` `branches_detailed`; `protected` reuses the same `main\|master` rule as `merge_pr` (one function) | `GET /branches` | — | none |
| A5 | mirror status | persist mirror config + last push result in `service.rs` `mirror_push` | `GET /mirrors` | — | **new table** `mirrors(repo, remote_url, branch, leak_check, last_sha, last_push_at, last_error)` |
| A6 | PR comments + PR edit/close | `service.rs` PR comment CRUD, `update_pr` | 3 routes | — | **new table** `pr_comments(id, repo, number, author, body, created_at)` (mirrors issue comments) |
| A7 | `allow_main` has no server-side check of who sent it | an owner or allow-list check in `merge_pr` | pass the caller identity | config | maybe a config key |
| A8 | not-found is 400; repo names `git`/`api`/`mcp` clash with routes | typed `NotFound` error in `service.rs` | `ApiError` maps it to 404 | — | none; reserving names needs a check for existing repos with those names |
| A9 | capabilities | — | `/health` gains `version`, `features[]` | — | none |

Priority for the UI: **A1** (unblocks phone acceptance for everything), then A8 and A9 (clean errors, feature detection), then A6 (PR conversation), then A2–A5.

---

## 7. Implementation plan (impl stage, scope option (a) "split by availability")

Each step lands with its tests and keeps `./.gatekeeper/run check` green. Everything is on `drover/issue-1`, and one PR goes to `staging` that references #1.

| # | Step | Tests added (originally JS unit tests; superseded in #59 by `cargo nextest run --workspace`) |
|---|---|---|
| 1 | **Skeleton.** `.drover/arch.toml`; move the placeholder app.js to `dist/@/app.js`; folders from §2; index.html absolute `/@/` URLs. Add `.drover/**` to the `ui-checks` gate paths. | `check-ui.mjs`: `node --check` every `dist/**/*.js`; index.html references resolve; import graph obeys arch.toml (minimal parser for this file's `[[layer]] name/paths/may_use` shape only); relative-`.js`-only imports; no `package.json` `dependencies`; `lib/**` has no DOM or network globals |
| 2 | **`lib/html.js`.** `esc` (`& < > " '`), `html\`\`` auto-escapes every interpolation unless it's a `Safe`; `Safe` only comes from `html` and `md`; attribute values are always quoted by the template. `views/dom.js` `mount()` throws on non-`Safe`. | XSS corpus (`<script>`, `<img src=x onerror>`, `"><svg onload>`, `javascript:`, `&#106;avascript:`, backticks, ` `) through `esc` and `html` comes out inert. `check-ui.mjs` lint: `innerHTML`/`outerHTML`/`insertAdjacentHTML`/`document.write`/`eval`/`new Function`/string `setTimeout` are banned outside `views/dom.js`; no inline `on…=` attributes in templates |
| 3 | **`lib/md.js`.** Paragraphs, headings, lists, task lists (read-only), code spans and fences, blockquotes, links, `#123` and short-SHA autolinks. Escape first, then structure. Raw HTML stays text. Links allow only `http:`, `https:`, `mailto:` and same-origin relative; anything else is plain text. | golden in→out table; XSS corpus inside every construct (link text, URL, fence info string, heading); `[x](javascript:…)`, protocol-relative links (`//host`), `<a href>` stays escaped; nested emphasis edge cases |
| 4 | **`lib/route.js` + `lib/keys.js`.** | every route in §3 matches and round-trips with `href.*`; slash refs pass through as `rest`; non-numeric `{n}` → notfound; encoded segments; key reducer: `g` then `p` → go prs, a timeout resets, keys ignored while typing except `Esc`, modifiers ignored except Ctrl/⌘+Enter, `m` → `open-merge-sheet`, never `merge` |
| 5 | **`api/client.js`, `api/anvil.js`, `api/caps.js`.** | stubbed fetch: each function's method, URL, encoding and body matches §4.1; `{error}` → `ApiError` with status and verbatim message; network failure → status 0; `merge()` rejects any body not made by `mergeBody` |
| 6 | **`lib/merge.js`.** | `{}`-style (no `allow_main` key) for `staging`, `drover/x`, `Main`, `main2`; `null` for `main`/`master` without the typed name or with the wrong case or trailing space; `{allow_main:true}` only for an exact match |
| 7 | **`store/cache.js`, `store/live.js`, `store/prefs.js`, `store/drafts.js`.** Clock, storage and EventSource are injected. | SWR: cached value served then refreshed; inflight dedupe; LRU eviction at the configured cap; tick → only current keys refetched, debounced; a `diff@sha` key survives ticks; a write invalidates the right keys; abort on navigation; live state machine live→retry→down→backoff; corrupt prefs → defaults; drafts survive a re-render |
| 8 | **Shell, schemes, settings, help.** `app.css`, scheme apply with `auto`, header, tab bar (shows only `caps` features), `?` sheet, focus ring. | every scheme file has the full token set (list in `check-ui.mjs`); `scheme.js` auto resolves dark and light; `shell.render` shows a tab only when its feature is in `caps` |
| 9 | **Repos + events views.** | `render()` from inline model fixtures in the test file; empty state is one line; hostile repo or actor names arrive escaped |
| 10 | **Issues: list, detail, composer, create/edit/close.** | `render()` with hostile title, body, labels and comment author; write/preview toggle uses `md`; close/reopen builds the right PATCH |
| 11 | **PRs: list, conversation (body + linked issue thread + timeline from events), checks tab, merge sheet; `lib/diff.js` + `views/diffview.js`.** | diff parser: add/del/context, multiple hunks, `\ No newline`, renames, binary, mode-only, `+++ /dev/null` deletes, CRLF, empty diff; split pairing; intra-line emphasis stays escaped; files over the collapse threshold start collapsed; `lib/checks.js` maps every listed state plus unknown → other with raw text; merge sheet renders the typed-name input only for protected bases |
| 12 | **`serve.mjs` (new, in scripts) dev server** (Node built-ins only, not shipped in `dist/`): serves `dist/` with SPA fallback and proxies `/api/v1/*` (including SSE) to an Anvil URL. This is the stopgap for A1, so the UI is usable and phone-testable before Anvil has `--ui-dir`, and the e2e smoke test uses it too. **Needs owner OK (§8).** | dev server smoke check: deep path → index.html; `/@/anvil_web.js` + `/@/anvil_web_bg.wasm` served with right MIME; `/api/v1/repos` proxied; SSE passes through |
| 13 | **Branches view (names, default, protected mark).** | protected mark uses `isProtected` (one rule, three places: server, merge sheet, branches) |
| 14 | **Visual check.** Render each design-mockup view headless at 390 px and 1280 px, dark and light, using the cached Playwright headless shell, with no new dependency. Post the images in the PR next to `docs/design/` mockups. | manual comparison, images in the PR |

**Deferred until Anvil ships them** (each becomes its own anvil-ui issue, built the final way when the endpoint exists): code tree and blob (A2), commits, commit and compare (A3), branch SHAs and ahead/behind (A4), mirror rows (A5), native PR comments and PR close (A6).

**Gate impact.** `ui-checks` runs `check-ui.mjs` plus `node --test`; the step 1 tests are its first real content. The test-ratio and duplication ratchets in `ci/` stay as they are. The `lib` split keeps logic in one place, which helps the duplication ratchet.

---

## 8. Decisions for the owner

These are in addition to the three open questions in design §6:

1. **Dev server `serve.mjs` (new, in scripts)** (step 12). It uses Node built-ins only, so there's no new dependency. It lets you use the UI on your phone before Anvil has `--ui-dir`. My pick: yes. Without it, phone acceptance waits for A1.
2. **Asset prefix `/@/`** to avoid repo-name collisions (§2). I decided this myself because it's an in-scope detail; it's listed so it doesn't surprise anyone.
3. The README's Scope section still lists Code browser, Commits & Compare and Branches/Mirrors as v0.1. If option (a) is chosen, the README should say they ship when Anvil supports them. That's a one-line change in the impl PR.

## 9. Risks

- **Anvil dependency.** Most of the issue's surface is blocked on A1–A6, which are outside this repo.
- **`allow_main` is enforced only by the UI**, until A7.
- **Markdown subset drift.** Unsupported syntax renders as escaped text: safe, but not GitHub-identical.
- **Large diffs on phone.** One `{diff}` string, parsed in full. Mitigated by per-file collapse and rendering a file only when expanded. If profiling shows a problem, parse in chunks with `requestIdleCallback`.
- **Payload-less ticks.** Every write anywhere refetches the current view's keys. Cheap locally, and the debounce is a pref.
