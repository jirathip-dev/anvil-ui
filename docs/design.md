# anvil-ui v0.1 — Design (issue #1, design stage)

Status: **implemented on `drover/issue-1`** (scope: split by availability; protected merge: typed branch name). Target branch: `staging`. Screenshots of the built UI, taken against an Anvil PR #6 build with demo data, are under `docs/design/impl/`.
Scope of this doc: user-facing behaviour and visual design. Router, API client and caching belong to the architect stage (`docs/architecture.md`); they are only referenced here where they shape what the user sees.

Mockups (real drover-ui `clean` tokens, rendered by headless Chrome from `docs/design/mockups.html`):

| Phone 390px, dark | Phone 390px, light | Desktop 1280px, dark |
|---|---|---|
| ![PR conversation](design/pr-phone-dark.png) | ![Issue detail](design/issue-phone-light.png) | ![Files changed, split](design/diff-desktop-dark.png) |
| ![Repos](design/repos-phone-dark.png) | ![Merge confirm](design/merge-phone-dark.png) | |

---

## 0. Blocking finding — most of the API the issue assumes does not exist yet

Checked against `anvil` `staging` @ `cfbd156` (`anvil:crates/server/src/api.rs:48-71`, `anvil:crates/cli/src/main.rs`):

| Needed by | Endpoint | In Anvil today? |
|---|---|---|
| Repos | `GET /api/v1/repos` | yes (`RepoInfo`: name, default_branch, branches[], open_issues, open_prs) |
| Issues | list (`?open=`), get, create, PATCH, comments list/create | yes |
| PRs | list, get, `/diff` (`{diff}` raw unified, 3-dot), `/merge` (`allow_main`) | yes |
| Checks | `GET /checks/{sha}` (`state` is free text) | yes |
| Live | `GET /stream` (SSE, event `update`, data `init`/`tick`, no payload) + `GET /events` | yes |
| Code browser | `/tree`, `/blob`, README | **no** |
| Commits & Compare | `/commits`, `/commit`, `/compare` | **no** |
| Branches | branch → sha, ahead/behind | **no** (names only) |
| Mirrors | mirror status / config | **no** (only `POST /mirror` that pushes) |
| PR conversation | PR comments, PR close/edit | **no** (comments are issue-only) |
| Serving | `anvil serve --ui-dir ./dist` + SPA fallback | **no** (`--bind` only, no static serving) |
| Errors | 404 for not-found | **no** — everything is `400 {error}` |

These belong to the **anvil** repo, not here. Without `--ui-dir` the owner cannot open the UI on the phone at all, so that one blocks acceptance of every view.

**Recommendation (my pick first):**
1. **Split by availability (recommended).** Design all views now (this doc). Impl stage builds Repos, PRs (conversation from PR body + linked-issue thread, diff, checks, merge) and Issues against today's API. File anvil issues for `--ui-dir`, tree/blob, commits/commit/compare, branch shas, mirror status, PR comments, 404s. Code / Commits / Compare / Branches views land when their endpoint lands, built the final way (no mocks shipped). Nav shows only views the server supports.
2. **Wait.** Hold anvil-ui#1 until anvil ships every endpoint. Cleanest, slowest.
3. **Build against an assumed contract with fixtures.** Fast, but the contract is a guess and rework is likely ("skip throwaway work").

---

## 1. Visual language

Aligned with `drover-ui` `main` (its board.css and scheme JSON files) so the two feel like one product.

**Tokens — same names and scheme JSON format as drover-ui.** `--bg --card --edge --line --scrim --fg --mute --l --link --g --a --r --p --c` (+ diff tokens below). `--l` = accent/active; `--g/--open/--check/--r` = passed or merged/open/checking/failed; `--a` = needs you, nothing else; `--c` = technical text. State rules: [parity.md](parity.md#look).
Spacing `--s1:4px --s2:8px --s3:12px --s4:16px`, `--ctl:28px` control height, `--hit:44px` row/touch height.

**Schemes.** Ship `clean` (pair, default), `github-dark`, `paper` copied verbatim from drover-ui's schemes folder, applied the drover way (`<style id="sch">` rewrite, `html[data-scheme]`, `meta[theme-color]`).
Two deliberate differences from drover-ui:
- Default is **`auto`** — `clean` dark/light following `prefers-color-scheme` (drover-ui has no auto). Choice persists in `localStorage["anvil.scheme"]`.
- **Visible focus ring**: `:focus-visible{outline:1px solid var(--l);outline-offset:1px}` (drover-ui has none; needed for keyboard use). Worth upstreaming to drover-ui.

**Diff tokens** (solid, so text keeps 4.5:1 on them): `--add-bg`, `--del-bg`, and `--add-em`, `--del-em` for word-level emphasis, hunk header `--card` bg + `--c` text.

**Typography.** Whole app monospace, as drover-ui: `font: var(--fs)/1.5 ui-monospace,SFMono-Regular,Menlo,Consolas,monospace`, `--fs:13px`, `--fs-meta:11px`, `--fs-input:16px` (no iOS zoom). Weights 400/700 only. Rendered markdown keeps monospace but uses line-height 1.55 and max-width `80ch`; headings are 700 with `#` prefix in `--mute` instead of size jumps (h1 15px, h2 14px, rest 13px).

**Chrome.** Minimal, borrowed from drover-ui:
- Sticky header, 1px `--line` bottom: `anvil / {repo}` breadcrumb (`--l` links) · live dot (8px: `--g` connected, `--a` reconnecting, `--r` down) · `[⚙]`.
- Buttons are borderless bracket buttons `[merge]`, lowercase, `--l`; `:active` inverts; destructive in `--r`.
- Rows: `min-height:--hit`, 1px `--line` divider, title `.rt`, meta subline `.rs` (`--fs-meta`, `--mute`).
- State pills `.tag` (1px currentColor, radius 4px): `open` `--g`, `closed` `--mute`, `merged` `--p`, check `pass` `--g` / `pending` `--a` / `fail` `--r`.
- Cards radius 8px, inputs radius 6px, sheets 12px top corners on `--scrim`.
- No sprites, scenes or packs (drover's herd theming has no forge meaning).
- No explanatory prose anywhere; empty states are one line in `--mute` (`no open prs`).

**Layout.**
- **Phone (< 900px)**: single column; repo sections in a fixed bottom tab bar, drover style: `[code] [prs 3] [issues 5] [commits] [branches]` — active tab inverted, counts in `--r` 700. Tabs only appear for features the server supports.
- **Desktop (≥ 900px)**: same tab row moves under the header; content max 1200px; PR/issue detail gets a 260px right meta rail (state, branches, checks summary, labels, linked issue).
- Diff: unified on phone (split disabled < 900px), user choice of unified/split on desktop, persisted.

## 2. Views

**Repos dashboard `/`.** One row per repo: name (700), default branch, `● 3 prs · 5 issues` (counts from `RepoInfo`), right-aligned last activity (from `/events`). `f` filters by name. Sorted by last activity. Global bottom bar outside a repo: `[repos] [events]`; events is a live feed from `GET /events` (`kind`, repo, actor, relative time), one row each.

**PR list `/{repo}/pulls`.** Toggle `[open] [all]` (maps to `?open=`). Row: `#12 title`, subline `head → base · 2h · checks ●●○`, state pill. Label filter is client-side.

**PR detail `/{repo}/pulls/{n}`** — three tabs, keys `1 2 3`:
1. *conversation* — PR body (markdown), linked issue (`Fixes #N`, shown as a link + its comment thread, since PRs have no comments of their own today), event timeline from `/events` (opened, synchronize, check updates, merged).
2. *files* — file list header (`+12 −3` per file, collapsible), then the diff, parsed client-side from the raw unified text. Line numbers both sides, hunk headers, binary/rename lines shown as one meta row. Files larger than a configurable line count (default 400, setting in `[⚙]`) start collapsed with `[show 1,240 lines]`.
3. *checks* — rows for `GET /checks/{head_sha}`: name, state pill, summary, updated. Free-text `state` maps: `success|pass|ok|passed` → ok; `pending|queued|running|in_progress` → warn; `fail|failure|error|cancelled` → bad; anything else → `--mute` with the raw text.

**Merge box** (bottom of conversation; also `m`). Shows checks summary + `head → base`, then `[merge]`.
- Base not `main`/`master`: merge after a one-tap sheet confirm. Body is `{}` — `allow_main` is never sent.
- Base is `main`/`master` (**protected**): the button reads `[merge into main…]` in `--a`; the sheet states `protected branch` and requires typing the branch name to enable `[merge into main]`. Only that path sends `{"allow_main": true}`. The flag is never remembered, never a setting, never sent by a keyboard shortcut alone.
- Failing checks: merge stays possible but the sheet lists failing checks first, in `--r`.
- Server refusal is shown verbatim from `{error}`.

**Issues `/{repo}/issues`, `/{repo}/issues/{n}`.** List like PRs, `[open] [all]`, client-side label/text filter, `[new]`. Detail: title, state pill, labels, body markdown, comment thread (author · relative time, markdown). Composer at the bottom: textarea (`--fs-input`), `[write] [preview]`, `[comment]` (Ctrl/⌘+Enter), `[close]`/`[reopen]` (PATCH `state`). Edit title/body/labels in place via `[edit]` → PATCH.

**Code `/{repo}/tree/{ref}/{path}`, `/blob/...`** (needs anvil tree/blob). Ref switcher dropdown (drover `.dd` style, `*` marks current), path breadcrumb, rows `▸ dir/` then files with size; `README.md` rendered beneath the tree. Blob: line-numbered monospace, no syntax highlighting in v0.1 (keeps zero-dep), `#L10-L20` line anchors, `[raw]`.

**Commits `/{repo}/commits/{ref}`, `/commit/{sha}`** (needs anvil). Rows: subject, `author · 3h · a1b2c3d` (sha in `--c`), grouped by day. Commit view reuses the diff component.

**Compare `/{repo}/compare/{base}...{head}`** (needs anvil). Default `staging...main` shortcut on the branches page: header `main ← staging · 4 commits ahead`, commit list, then the diff. `[open pr]` when no PR exists for the pair.

**Branches & mirrors `/{repo}/branches`.** Today: branch names, default marked, protected (`main`/`master`) marked with `⛨`. With anvil support: sha, ahead/behind default, last commit; mirror rows (remote, branch, last push, leak-check result).

**Code & file search** (needs anvil #13 and browse). `/`, ⌘/Ctrl+K or the header `[/]` opens a modal: one input, then `files` (matching paths) and `code` (grouped by file, `line  text`, query marked). Inside a repo it calls `GET /repos/{r}/search?q=`; outside one, `GET /search?q=` and each row shows its repo. Input is debounced (pref `searchDelay`, 200 ms). `↓`/`↑` move between input and results, `Enter` opens the first result, and a result opens `/{repo}/blob/{ref}/{path}#L{n}` with that line highlighted. The modal shows the first 8 files and 20 lines; the last row opens the full results page `/{repo}/search?q=` (or `/?view=search&q=`). On a phone the modal drops from the top so the keyboard doesn't cover it.

**Live updates.** `/stream` `tick` → refetch the current view (ticks within 500ms share one refresh), keep scroll and composer text. Code screens load again only when their branch moved. Header dot shows connection state.

**Markdown & escaping.** A small in-repo renderer for a safe subset: paragraphs, headings, lists, task lists, code spans/fences, blockquotes, links, `#123` and sha autolinks. Every input string is escaped first (`esc()` same as drover-ui: `& < > " '`); raw HTML is never passed through, and an `<img>` tag is read only for `src`, `alt`, `width` and `height`; link `href` allowed only for `http:`, `https:`, `mailto:` and same-origin relative paths. Diff and blob text are only ever escaped, never parsed.

## 3. Keyboard

Ignored while Alt/Ctrl/Meta held (except Ctrl/⌘+Enter); while typing only `Esc` works (blurs). Matches drover-ui where they overlap (`1-3`, `Esc`). `/` opens code search (anvil-ui #9), so filter moved to `f`. ⌘/Ctrl+K also opens search, but not while typing.

| Key | Action |
|---|---|
| `?` | help overlay (sheet listing these) |
| `g r` / `g p` / `g i` / `g c` / `g m` / `g b` | go: repos, prs, issues, code, commits, branches |
| `j` / `k` | next / previous row (or file in diff) |
| `o` / `Enter` | open focused row |
| `/` or `⌘/Ctrl+K` | code search |
| `f` | focus filter |
| `1` `2` `3` | PR tabs: conversation / files / checks |
| `n` / `p` | next / previous file (diff) |
| `u` | toggle unified/split (desktop) |
| `x` | collapse/expand file |
| `c` | focus comment composer |
| `Ctrl/⌘+Enter` | submit comment |
| `m` | open merge sheet (never merges by itself) |
| `t` | cycle scheme |
| `Esc` | close sheet / blur / clear filter |

## 4. Alternatives considered

- **Share CSS live from drover-ui** (load its `board.css`/schemes cross-origin): one source of truth, but couples deploys and drover-ui's CSS is full of herd/scene rules. Rejected; copy tokens + scheme files and keep names identical. No shared web component library exists (`plush-kit` is Swift/Metal, `synergy-theme` is a different brand) — that gap is worth an upstream issue (shared terminal-minimal token/CSS kit) rather than hand-rolling twice.
- **Proportional body font for markdown**: easier long reading, but breaks the terminal look drover-ui commits to. Rejected.
- **Syntax highlighting**: needs a grammar library or a lot of code. Deferred past v0.1.
- **Top tabs on phone**: thumb-unfriendly; drover-ui uses a bottom bar. Kept drover's pattern.
- **Two-click confirm for protected merge**: too easy to double-tap on a phone. Typed branch name chosen.

## 5. Risks

- **API gaps (§0)** — scope of v0.1 depends on anvil work outside this repo.
- **`allow_main` has no server-side auth**; the UI confirm is the only guard. Anvil should check the actor/owner (anvil issue).
- **Protection is hardcoded to `main`/`master`**, not `default_branch`; the UI mirrors the server rule exactly so it never disagrees, but repos with another default branch are unprotected.
- **Not-found is `400`**, so the UI cannot tell "missing endpoint" from "bad input"; feature detection needs a capabilities field or real 404s.
- **Large diffs** in one `{diff}` string: rendering cost on phone. Mitigated by collapsed large files and lazy rendering per file.
- **Stream ticks carry no payload**: a write refetches the current list, and code screens ask for one commit to see if their branch moved.
- **Markdown subset** will not match GitHub exactly; unsupported syntax shows as escaped text (safe, not pretty).

## 6. Open questions (one at a time, blocking first)

1. **v0.1 scope given §0** — split by availability (recommended) / wait for anvil / fixtures.
2. File the anvil issues listed in §0 in the anvil repo? (routing per owner policy)
3. Protected-merge confirm: typed branch name (recommended) / single confirm sheet.

## 7. How acceptance will be checked

| AC | Check |
|---|---|
| Zero runtime frameworks | `check-ui.mjs`: no `import` of bare specifiers / remote URLs in `dist/`; no `package.json` runtime deps |
| No raw XSS | `check-ui.mjs` lint: every `innerHTML`/template interpolation goes through `esc()`/`md()`; `ui.test.mjs` feeds `<script>`, `<img onerror>`, `javascript:` links, `"` in attributes through `esc`, `md`, diff and blob renderers and asserts inert output |
| Merge protection | `ui.test.mjs`: merge request builder returns `{}` for non-protected bases and for protected bases without typed confirmation; `{allow_main:true}` only with confirmation; `m` key opens the sheet only |
| Check state mapping, diff parser, router, key handling | pure functions unit-tested in `ui.test.mjs` (drover `pure:begin/end` pattern) |
| Schemes | test: every scheme file has the full token set; `auto` follows `prefers-color-scheme` |
| Visual match to this design | impl lane renders the same views headless at 390px and 1280px, dark and light, and posts the images next to these mockups |
| Gate | `./.gatekeeper/run check` green |
| Phone acceptance | owner opens `anvil serve --ui-dir ./dist` on the phone (blocked on anvil `--ui-dir`) |
