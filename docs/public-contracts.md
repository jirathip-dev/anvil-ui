# Public API contracts

## Work summaries and formatted text

- The check caption reports the first nonzero count in failure, pending, unknown, passed order.
  No checks produces an empty caption. Check availability and freshness are separate signals.
- Markdown display runs combine bold, italic, strikethrough, code and one optional destination.
  Rebuild the Swift bindings with the Rust library when the run representation changes.
  Code spans stay literal. Relative links require a repository and revision.
- `MdContext::source` says where Markdown came from. `MdSource::File` joins wrapped lines with a space and
  keeps only deliberate breaks. `MdSource::Discussion`, the default, keeps every line break. A newline left
  in a display run is always a visible break, so views show it as one.
- A run may also carry one image, and its text is then the alt text. Clients show that text when the
  image cannot load, and nothing when it is empty.
- Image paths resolve against the file's folder at the viewed commit, so an image matches its document
  while links still follow the branch. Images on other hosts are never loaded; their alt text is a link.
  Pull request text and its inline comments use the head commit; issue text uses the default branch.
- An image may span lines in any block. The parser puts it on one line first, so a closing `>` alone on a
  line ends the tag instead of starting a quote. A blank line still ends an unfinished image.
- An image pinned to a full commit SHA may be kept. A client asks again for any other image after a refresh.
- Only SVG is drawn, up to 512 KiB and 760 px a side. The shared client rejects entity declarations and
  blanks references outside the file before any client draws it. Other formats show their alt text until
  the server has a raw file route.

## Client state and reconnects

- `MergeOffers::among` decides which pull requests of a list may offer Merge: each is open and not a draft, it has
  checks and all passed, no required check is missing, and it cannot conflict with its base. Unless the base is `main`
  or `master`, `drover/checks` is required too, even where the protection rules do not list it, because
  `merge-reviewed` always asks for it. That is stricter than an older server without that route, which the client only
  recognises when it merges: there a pull request without `drover/checks` is merged from its detail page.
- Anvil reports a conflict only when it merges, so `MergeOffers` compares both sides since their merge base. A base with
  no new commits is safe. Otherwise the two sides must change different files, without renames or a cut-off comparison.
  Anything unproven is a no; the detail page can still request the merge, and the server decides.
- `needs_look` decides what Repos starts with: nothing for an empty list, otherwise the number of failed checks in all
  pull requests and the first `NEEDS_LOOK_ROWS` rows until "Show all". The server leaves out drafts and older commits.
- The failing pull requests of all repositories are one request, `GET /prs/failing`. Clients never ask per repository.
  A failed load keeps the last rows and sets `error` beside them, with the text of `look_problem`. A `404` means an
  older server, and the text says so. This error does not change `last_error`, so it shows once.
  Creating, editing or merging a pull request marks the list stale, and so does a merge refused because the head moved.
- A comparison carries the full diff, so its answer is kept for that pair of base and head commits, and a refresh
  compares again only when one of them moved. One call reads the protection rules once and the tip of each base once. A
  request that failed is not kept.
- Keep merge eligibility, check classification and settings parsing in the
  shared client. Swift receives these decisions through UniFFI so a change to
  protection applies to every native view.
- The first stream initialization follows the initial page load and needs no refresh. On reconnect
  invalidate cached state even if the server sends no tick. Changes can occur
  during the gap. A start that failed at first counts as a gap, so `run_stream` reports every attempt
  that fails before the stream is up, also those the browser repeats by itself. `StreamRefreshTracker` holds this rule for the reducer, Web and Mac, and
  Swift asks it through `FfiLiveRefresh::request`.
- Stream ticks go through `LiveRefresh`: ticks within `TICK_GROUP_MS` share one refresh, refreshes run one
  at a time, and a tick that arrives meanwhile leads to one more. A tick never cancels a running load.
- After a tick an open code screen asks `AnvilClient::has_moved` (one commit of the log) and loads again only
  if its branch moved. A push to a branch without a PR sends a tick but no event, so events cannot answer this.
  Stats use `stats_changed`, which also compares the check runs.
- Both answer with `Moved`. A timeout, a dropped connection, `408`, `429` or `5xx` is `Unknown`: the code stays
  on screen but is never marked fresh, and the client asks again with growing pauses (`recheck_pause`) until
  the server answers, without waiting for another tick. A refusal such as `404` counts as moved, so the reload shows it.
- Only code screens may open the default branch from the saved list. They change to the branch the server
  names as soon as it answers, and follow it when it changes later. Search, forms and issue text wait for the server.
- The branch picker follows its list with `follow_branches` and keeps the last one if a request fails. A refresh
  never cancels a running request; refreshes that arrive meanwhile share one more after it. Only closing the
  screen cancels it, and neither the code nor a refresh waits for it.
- Repos, events and the support check load side by side. None waits for another.
- `AnvilStore::save` text holds the last repo list, its activity and the settled support, with the server URL.
  A client keeps one copy and restores it at start. `restore` refuses the text of another server, and the
  list is marked with `SAVED_LIST_NOTE` until the server answers. No tokens, issues or code are kept.
- Use the server URL chosen for this session without rewriting the saved
  preference. Changes to the saved server require an explicit settings action.

## [`crates/anvil-client/src/error.rs`](../crates/anvil-client/src/error.rs)

- `ClientError::BadUrl` — The configured server base URL is invalid or includes forbidden components (userinfo, query, fragment).

- `ClientError::Http` — Anvil (or a proxy in front of it) answered with a non-2xx HTTP status.

- `ClientError::Network` — Transport failure before a response was received (DNS, connect refused, reset, timeout).

- `ClientError::Decode` — Response body exceeded the safety cap or was not valid JSON for the expected schema.

- `ClientError::InvalidInput` — Client-side precondition failed before sending a request (e.g. protected merge confirmation mismatch).

- `ClientError::Local` — Internal/runtime error on the local client side.

- `ClientError::HeadChanged` — The PR head moved after the merge sheet opened. Nothing was merged. The message is written for the person merging.

## [`crates/anvil-client/src/fmt.rs`](../crates/anvil-client/src/fmt.rs)

**`pr_timeline`**

Filters and chronologically sorts repository events relevant to `pr`'s conversation timeline.

Includes `pr.opened`, `pr.synchronize`, and `pr.merged` matching `pr.number`, plus
`check.updated` matching `pr.head_sha` (when non-empty), ordered by `(ts, seq)`.

**`PR_TIMELINE_EVENT_LIMIT`**

Part of the events cache key, so every surface must fetch and read the PR timeline with
this same value.

## [`crates/anvil-client/src/highlight.rs`](../crates/anvil-client/src/highlight.rs)

**`CodeRun`**

Slicing happens once, on Rust UTF-8 boundaries. Native UTF-16 and grapheme indexing can
otherwise shift inline diff emphasis.

## [`crates/anvil-client/src/presentation.rs`](../crates/anvil-client/src/presentation.rs)

**`UpdatePrRequest::from_edits`**

Only changed fields are sent, so an untouched field never overwrites a newer server value.
The server receives a trimmed, non-empty title or no title at all.

## [`crates/anvil-client/src/helpers.rs`](../crates/anvil-client/src/helpers.rs)

- `SearchFocusTarget::Input` — Focus the search query input box.

- `SearchFocusTarget::Hit` — Focus the result hit at zero-based index.

- `SearchEnterAction::OpenFirstHit` — Rendered hits match the live input and at least one hit is available: activate first hit.

- `SearchEnterAction::OpenFullSearch` — Open or refresh full search results for the live input query.

- `SearchEnterAction::None` — Empty or whitespace-only query: do nothing.

## [`crates/anvil-client/src/http.rs`](../crates/anvil-client/src/http.rs)

**`detect_capabilities`**

When `/health` lists no `features`, each optional feature is probed and gets one of three answers.
A working route means supported. A 404 from a server that otherwise answers means unsupported.
An empty repository list or a transport or decode failure means unknown. `Capabilities::is_settled`
is false while any feature is unknown. `Capabilities::or_known` keeps the last known support for
those features, so a failed check never hides a tab.

**`recheck_capabilities`**

Probes only the features `known` left unknown. Answers that were already decided stay as they are, so
a recheck never hides a tab that another repository confirmed. A `/health` response that lists
`features` still replaces everything.

**`merge_pr`**

Merges the PR only while its head is `expected_head`, the full commit that was on screen when the merge sheet
opened. Fetches the PR first. The base branch must match `confirmation.base_branch()`, and a different head returns
`ClientError::HeadChanged` before anything is posted.

- Other bases post `expected_head` to `/prs/{number}/merge-reviewed`, which compares it under the PR lock. That route
  also requires a passing `drover/checks` on the commit. Only a `404`, which means an older server, falls back to
  `/prs/{number}/merge`. Every other refusal is final.
- `main` and `master` post to `/prs/{number}/merge` with `allow_main`, because the reviewed route refuses them. A push
  between the fetch and the merge is not detected there, nor on an older server.
- After a `409` the PR is fetched again. `HeadChanged` is returned if its head moved, otherwise the server's reason.

**`encode_path`**

Percent-encodes each slash-delimited segment of a git ref/path tail while preserving `/`.

Drops empty segments (matching `dist/@/lib/route.js`'s `encPath`), rejects `.` / `..` segments
so URL normalization can never traverse out of the target API route, and rejects paths with no
non-empty segments.

## [`crates/anvil-client/src/keys.rs`](../crates/anvil-client/src/keys.rs)

- `SearchTarget::Unavailable` — Code search is unavailable on this server. Do nothing.

**`SearchTarget::FocusPage`**

Already on the full Search page: focus its existing query field instead of opening a
redundant search sheet on top of it.

- `SearchTarget::OpenSheet` — Open the quick-search sheet.

## [`crates/anvil-client/src/route.rs`](../crates/anvil-client/src/route.rs)

- `WebRoute::Known` — A concrete application route.

- `WebRoute::RepoRoot` — Bare `/:repo` URL that resolves to `Tree` when `browse` is supported, else `Prs`.

- `WebRoute::NotFound` — Unrecognized URL path.

## [`crates/anvil-client/src/sse.rs`](../crates/anvil-client/src/sse.rs)

- `StreamUpdate::Init` — Initial frame sent right after connecting (`event: update`, `data: init`).

- `StreamUpdate::Tick` — Server-side mutation occurred (`event: update`, `data: tick`).

- `StreamUpdate::Unknown` — Unrecognized SSE event kept for forward-compatibility.

- `VisibilityStreamAction::KeepAlive` — Cancel any pending idle pause timer and leave the live stream as-is.

- `VisibilityStreamAction::SchedulePause` — Schedule pausing the live stream after `delay_ms` milliseconds.

- `VisibilityStreamAction::Resume` — Cancel any pending idle pause timer and reconnect the paused stream.

## [`crates/anvil-client/src/state.rs`](../crates/anvil-client/src/state.rs)

**`Effect`**

Advisory follow-up refresh hints returned by `reduce` and `AnvilStore::dispatch`.

`AnvilStore`'s high-level async mutation and stream methods (and `anvil-ffi`) intentionally do
**not** auto-execute these effects in the background — they mark affected cached entries stale,
bump `AppState::revision`, and notify subscribers so the host shell (GPUI / `SwiftUI`) decides
which active views to refetch. Shells driving `reduce` or `AnvilStore::dispatch` directly
can inspect the returned `Vec<Effect>` to schedule targeted reloads.

**`reduce`**

Pure deterministic state transition function.

Only bumps `AppState::revision` when the action actually mutates state (no-op actions such as
rejected late replies, unknown SSE events, or redundant cancels leave `revision` unchanged).

## [`crates/anvil-client/src/state/cache.rs`](../crates/anvil-client/src/state/cache.rs)

**`Loadable`**

Stale-while-revalidate container for one fetched slice of forge state.

Mirrors `dist/@/store/cache.js`: each fetch start and each invalidation bumps `version`. `active_version` tracks the latest in-flight request so superseded or cancelled replies never
overwrite newer data or clear `loading` prematurely, while a response that started before a
concurrent invalidation (`mark_stale`) still populates `data` with `stale = true`.

**`apply_result`**

Applies a completed fetch result started at `started_version`.

Returns `true` if the result belonged to the active fetch (or initialized an untouched slot
directly at version 0 without `begin_load`), and `false` if it was superseded or cancelled.
After success or failure, `stale` says whether the slot was invalidated while the fetch ran, so the next refresh asks again.

**`BoundedCache`**

Bounded LRU cache backed by a `BTreeMap` for deterministic iteration order.

Entries currently pinned (e.g. in-flight loads) are skipped during eviction and trimmed as
soon as they finish. Reading via `Self::get` marks the entry most-recently used, and
`Self::next_version` allocates strictly increasing fetch versions that never reset after
eviction.

## [`crates/anvil-client/src/state/store.rs`](../crates/anvil-client/src/state/store.rs)

**`AnvilStore`**

Async stateful controller wiring `AnvilClient`, `AppState`, and live state notifications.

Refresh contract: `Self::dispatch` returns the advisory `Effect`s produced by `reduce`,
while high-level async mutation methods and `Self::run_stream` intentionally do **not**
auto-spawn follow-up HTTP refetches. Instead, they mark affected cached entries stale, bump
`AppState.revision`, and notify `Self::subscribe` / stream callbacks so the host UI shell
refetches only what is currently visible.

**`run_stream`**

Runs the live `/api/v1/stream` SSE loop, feeding every state transition and update through
the reducer while forwarding them to optional callbacks.

Updates mark mutable cached entries stale and invoke `on_update`. Follow-up HTTP refetches
are left to the caller/host UI shell rather than spawned automatically. The one exception is
capability detection: while the last check left a feature unknown, the loop repeats it with the
stream's reconnect backoff and publishes the answer through `AppState.capabilities`.

## [`crates/anvil-desktop/src/model/updater.rs`](../crates/anvil-desktop/src/model/updater.rs)

**`select_latest_desktop_release`**

Picks the stable `build-<sha7>` release with macOS assets that has the newest `published_at`
(`created_at` when that is missing), with ties going to the higher tag. GitHub does not promise any
order for `/releases`, so array order is never used.

**`check_for_update`**

Reads every releases page (up to `MAX_RELEASE_PAGES`) before choosing. The chosen release is not
offered when it was published before the running commit's first release, or when GitHub's compare API
says its commit is the running commit or an ancestor of it. A running commit GitHub does not know
(HTTP 404) has no ancestry to check, so the update is still offered. Any other compare failure is
reported as a failed check.

**`parse_team_identifier`**

Extracts a non-empty Apple `TeamIdentifier` from `codesign -dvv` output (which `codesign`
writes to stderr). Returns `None` for unsigned, ad-hoc, or `not set` bundles.

**`check_team_id_match`**

Verifies that the staged bundle's `TeamIdentifier` matches the `expected_team` of the
running signed `.app`. A missing or different staged Team ID is an error.

**`verify_staged_code_signature`**

Enforcement depends on reading the running `.app`'s Team ID with `codesign -dvv`. When that
succeeds, a downloaded update is only installed if `codesign --verify --deep --strict` accepts
the staged bundle and its Team ID matches the running app's.

Verification is skipped entirely, and the staged bundle is installed unchecked, whenever the
running app's Team ID cannot be obtained: the running `.app` is unsigned or ad-hoc signed
(local or fork builds), `/usr/bin/codesign` cannot be launched or exits non-zero, or its output
has no parsable `TeamIdentifier`. The guarantee against swapping in another team's bundle
therefore holds only when the running app's Team ID was retrieved successfully.

## [`crates/anvil-ffi/src/client.rs`](../crates/anvil-ffi/src/client.rs)

**`AnvilFfiClient`**

Stateful `UniFFI` client exposing typed Anvil `/api/v1` actions, unified diffs, one-click
promotion, live SSE streaming, and reducer state snapshots to Swift 6.

Refresh contract: mutations and live SSE updates mark affected cached entries stale, bump
`FfiAppSnapshot.revision`, and notify registered observers (`StateObserver::on_snapshot` and
`AnvilEventListener::on_update`), but do **not** automatically spawn follow-up HTTP refetches.
`SwiftUI` views decide which active screens to refetch in response to `on_update` / `on_snapshot`.

Cancellation contract: every `async` method is run on the bridge's tokio runtime. Dropping the
Rust future aborts the request at its next `.await`, but `UniFFI` 0.33's generated Swift
bindings do not wire Swift `Task` cancellation to Rust future cancellation. Cancelling a Swift
`Task` that awaits any `async` FFI call therefore does not stop the underlying request: it runs
to completion (bounded by the client's HTTP timeout), and mutations such as creating or updating
issues, PRs and comments, branch protection updates, mirror pushes, merges and promotions may
still take effect after the Swift `Task` was cancelled. Use
`StreamSubscription::cancel` for explicit Swift-initiated cancellation of long-lived streams and
state observers.

**`subscribe_state`**

Subscribes `observer` to state snapshots (immediately delivers the current snapshot, then
every subsequent revision change until cancelled).

Ownership note: the returned `StreamSubscription` holds a strong reference to `observer`
until `StreamSubscription::cancel` is called. Call `cancel()` on teardown or forward
through a weak Swift proxy if the same object stores the subscription.

**`start_stream`**

Starts a reconnecting live SSE subscription against `/api/v1/stream`, feeding every
connection state transition and `init`/`tick` through both the reducer and `listener`.

Live updates mark cached reducer entries stale and invoke `listener.on_update`, leaving
follow-up HTTP refetches to the Swift UI shell so only currently visible views reload.

Ownership note: the returned `StreamSubscription` holds a strong reference to `listener`
until `StreamSubscription::cancel` is called or the stream terminates. Call `cancel()` on
teardown or forward through a weak Swift proxy if the same object stores the subscription.

**`merge_pr`**

Merges only while the PR head is `expected_head`, the full commit that was on screen when the sheet opened.
`FfiError::HeadChanged` means new commits were pushed and nothing was merged; its message can be shown as is.

Protected base branches (`main` / `master`) require `typed_confirmation == base_branch`.
Cancelling the awaiting Swift `Task` does not abort an in-flight merge request across
`UniFFI` 0.33.

**`promote`**

One-click promotion (`head_branch` -> `base_branch`, typically `staging` -> `main`):
compares branches, reuses or creates the promotion PR, and merges it after verifying
`typed_confirmation == base_branch`.

Propagates compare failures rather than opening a PR with an empty summary. Cancelling the
awaiting Swift `Task` does not abort an in-flight promotion across `UniFFI` 0.33.

## [`crates/anvil-ffi/src/error.rs`](../crates/anvil-ffi/src/error.rs)

- `FfiError::BadUrl` — Server base URL is invalid or contains forbidden components (userinfo, query, fragment).

- `FfiError::Http` — Non-2xx HTTP response from Anvil.

- `FfiError::Network` — Transport failure before a response arrived.

- `FfiError::Decode` — Body exceeded safety limit or failed JSON decoding.

- `FfiError::InvalidInput` — Client-side precondition failed (e.g. protected branch merge confirmation mismatch).

- `FfiError::Local` — Internal bridge or runtime error.

## [`crates/anvil-ffi/src/stream.rs`](../crates/anvil-ffi/src/stream.rs)

**`AnvilEventListener`**

Callback implemented by Swift to receive live `/api/v1/stream` connection states and ticks.

Ownership note: the returned `StreamSubscription` retains a strong reference to this
listener until `StreamSubscription::cancel` is called or the stream terminates. If the same
Swift object both implements this protocol and stores the `StreamSubscription`, either call
`cancel()` explicitly on teardown or forward callbacks through a weak Swift proxy to avoid a
retain cycle.

- `AnvilEventListener::on_state_change` — Called whenever the SSE connection state changes.

- `AnvilEventListener::on_update` — Called whenever an SSE update (`init` or `tick`) arrives.

- `AnvilEventListener::on_end` — Called once if the stream terminates permanently (terminal HTTP error or unexpected panic).

**`StateObserver`**

Callback implemented by Swift (`@Observable` store) to receive updated top-level state snapshots.

Ownership note: the returned `StreamSubscription` retains a strong reference to this
observer until `StreamSubscription::cancel` is called. If the same Swift object both
implements this protocol and stores the `StreamSubscription`, either call `cancel()`
explicitly on teardown or forward callbacks through a weak Swift proxy to avoid a retain cycle.

- `StateObserver::on_snapshot` — Called with the initial snapshot and after every reducer revision bump.

- `PromoteListener::on_step` — Called as promotion transitions through each step.

**`StreamSubscription`**

Handle to a running background SSE stream or state observer subscription.

Cancelling is non-blocking, safe to call from inside a listener callback, and immediately
releases Rust's strong reference to the foreign listener/observer. Dropping the handle also
cancels the subscription.

Ownership note: if a Swift object both implements `StateObserver` or `AnvilEventListener`
and holds this `StreamSubscription`, neither will be deallocated until `cancel()` is called
unless the callback is forwarded through a weak Swift proxy.

## [`crates/anvil-web/src/components.rs`](../crates/anvil-web/src/components.rs)

**`finish_save`**

Applies the outcome of saving an edit form: on success runs `clear_drafts` and exits edit
mode, unless it returns `false` because newer typing survived the save. Then the editor
stays open and rehydrates from the saved record plus those drafts. On failure it surfaces
the error and clears `busy`.

Uses fallible signal writes so a detached save completing after navigation never panics.

## [`crates/anvil-web/src/state.rs`](../crates/anvil-web/src/state.rs)

**`AppCtx::init`**

Initializes reactive state from browser `window.location`, `localStorage`, and media queries.
Returns `Self` and never fails for callers.

Panics: never in practice. If `window.location` yields an origin the client rejects, it
falls back to the loopback origin `browser::FALLBACK_ORIGIN` (`http://127.0.0.1:7781`), which
unit tests validate. It panics only if that constant loopback client cannot be built.

**`PendingAnchor`**

Pure state machine for pending deep-link fragment scrolls (`#c42`, `#L12`, `#f-...`).

Retries until the target element exists in the DOM, consumes the pending anchor once scrolled
so subsequent background updates never hijack user scroll position, and cancels cleanly on
user scroll or route navigation.

**`try_consume`**

Attempts to scroll to the pending target via `scroll_fn`.

Returns `true` and clears the pending target once `scroll_fn` succeeds. Keeps the target
queued when `scroll_fn` returns `false` because asynchronous content has not rendered yet.

**`DraftStore`**

Session draft store backed by an in-memory map plus a persistence backend (`sessionStorage`).

Distinguishes an absent or cleared draft (`None`) from a deliberately emptied draft (`Some("")`)
so edit forms preserve cleared descriptions or labels across reloads and fall back to server
values only when no draft exists.

**`clear_composer_if_unchanged`**

Clears the persistent draft and (if still mounted) `text` signal only when the persistent
draft still equals `submitted`.

Uses the persistent `DraftStore` for snapshot comparison and fallible signal writes so
detached async completions never panic when a composer unmounts or the user navigates away.

## [`crates/anvil-web/src/views/issue.rs`](../crates/anvil-web/src/views/issue.rs)

**`execute_comment_and_toggle`**

Executes optional comment creation followed by optional issue state toggle.

Clears the submitted draft via `clear_draft` immediately after comment creation succeeds —
before attempting the state toggle — so retrying after a toggle failure never posts a
duplicate comment.

## [`crates/anvil-web/src/views/sheets.rs`](../crates/anvil-web/src/views/sheets.rs)

- `HeadChecksSummary::Runs::non_ok` — `(is_failing, check_name)` pairs for non-passing checks, sorted worst-first.
