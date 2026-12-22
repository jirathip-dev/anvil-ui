//! Reactive application context, preferences persistence, session drafts, and lazy repo helpers.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex, PoisonError};

use anvil_client::{
    AnvilClient, Capabilities, ClientConfig, CommitSummary, ConnectionState, DEFAULT_ACTOR,
    DEFAULT_COLLAPSE_LINES, DEFAULT_IDLE_PAUSE_MINS, DEFAULT_SEARCH_DELAY_MS, DiffFile, DiffMode,
    GoTarget, KeyAction, MAX_COLLAPSE_LINES, MAX_IDLE_PAUSE_MINS, MAX_SEARCH_DELAY_MS,
    MIN_COLLAPSE_LINES, MdContext, Palette, PrDiffCache, RepoInfo, Route, SchemeChoice,
    SearchTarget, WebRoute, clamp_collapse_lines, clamp_idle_pause_mins, clamp_search_delay_ms,
    decode_pref_string, decode_pref_u64, encode_pref_string, hash_id, parse_url, search_target,
    validate_actor,
};
use leptos::prelude::*;

use crate::browser;

const KEY_ACTOR: &str = "anvil.actor";
const KEY_SCHEME: &str = "anvil.scheme";
const KEY_DIFF: &str = "anvil.diff";
const KEY_COLLAPSE: &str = "anvil.collapse";
const KEY_IDLE: &str = "anvil.idle";
const KEY_SEARCH_DELAY: &str = "anvil.searchDelay";
/// Query field rendered by the full Search page (`views/search.rs` `SearchView`).
pub const PAGE_SEARCH_INPUT: &str = "main input[data-search=\"page\"]";
const DRAFT_PREFIX: &str = "anvil.draft.";

/// Pure state machine for pending deep-link fragment scrolls (`#c42`, `#L12`, `#f-...`).
///
/// Retries until the target element exists in the DOM, consumes the pending anchor once scrolled
/// so subsequent background updates never hijack user scroll position, and cancels cleanly on
/// user scroll or route navigation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PendingAnchor {
    target: Option<String>,
}

impl PendingAnchor {
    /// Sets or clears the pending anchor target.
    pub fn set(&mut self, target: Option<String>) {
        self.target = target;
    }

    /// Current unconsumed anchor target, if any.
    #[must_use]
    pub fn target(&self) -> Option<&str> {
        self.target.as_deref()
    }

    /// Cancels any pending anchor scroll (for example, when the user scrolls manually).
    pub fn cancel(&mut self) {
        self.target = None;
    }

    /// Attempts to scroll to the pending target via `scroll_fn`.
    ///
    /// Returns `true` and clears the pending target once `scroll_fn` succeeds; keeps the target
    /// queued when `scroll_fn` returns `false` because asynchronous content has not rendered yet.
    pub fn try_consume(&mut self, scroll_fn: impl FnOnce(&str) -> bool) -> bool {
        let Some(id) = self.target.as_deref() else {
            return false;
        };
        if scroll_fn(id) {
            self.target = None;
            true
        } else {
            false
        }
    }
}

/// User preferences persisted in `localStorage`.
///
/// Intentionally has no `allow_main` field: protected-branch merges always require typed
/// confirmation per merge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebPrefs {
    pub actor: String,
    pub scheme: SchemeChoice,
    pub diff: DiffMode,
    pub collapse_lines: u64,
    /// Minutes a hidden tab stays connected before pausing SSE (`0` = never pause).
    pub idle_pause_mins: u64,
    /// Milliseconds to debounce code-search input before issuing requests.
    pub search_delay_ms: u64,
}

impl Default for WebPrefs {
    fn default() -> Self {
        Self {
            actor: DEFAULT_ACTOR.to_owned(),
            scheme: SchemeChoice::Auto,
            diff: DiffMode::Unified,
            collapse_lines: DEFAULT_COLLAPSE_LINES,
            idle_pause_mins: DEFAULT_IDLE_PAUSE_MINS,
            search_delay_ms: DEFAULT_SEARCH_DELAY_MS,
        }
    }
}

impl WebPrefs {
    /// Loads preferences from browser `localStorage`, supporting both legacy `JSON.stringify`
    /// values and plain raw strings, and falling back cleanly to defaults on corrupt values.
    #[must_use]
    pub fn load() -> Self {
        Self::load_from(|key| browser::storage_get(true, key))
    }

    /// Loads preferences from a storage reader callback (testable without browser globals).
    #[must_use]
    pub fn load_from(get: impl Fn(&str) -> Option<String>) -> Self {
        let actor = get(KEY_ACTOR)
            .and_then(|raw| decode_pref_string(&raw))
            .and_then(|s| validate_actor(&s))
            .unwrap_or_else(|| DEFAULT_ACTOR.to_owned());
        let scheme = get(KEY_SCHEME)
            .and_then(|raw| decode_pref_string(&raw))
            .map_or(SchemeChoice::Auto, |s| SchemeChoice::parse(&s));
        let diff = get(KEY_DIFF)
            .and_then(|raw| decode_pref_string(&raw))
            .map_or(DiffMode::Unified, |s| DiffMode::parse(&s));
        let collapse_lines = get(KEY_COLLAPSE)
            .and_then(|raw| decode_pref_u64(&raw))
            .filter(|n| (MIN_COLLAPSE_LINES..=MAX_COLLAPSE_LINES).contains(n))
            .unwrap_or(DEFAULT_COLLAPSE_LINES);
        let idle_pause_mins = get(KEY_IDLE)
            .and_then(|raw| decode_pref_u64(&raw))
            .filter(|&n| n <= MAX_IDLE_PAUSE_MINS)
            .unwrap_or(DEFAULT_IDLE_PAUSE_MINS);
        let search_delay_ms = get(KEY_SEARCH_DELAY)
            .and_then(|raw| decode_pref_u64(&raw))
            .filter(|&n| n <= MAX_SEARCH_DELAY_MS)
            .unwrap_or(DEFAULT_SEARCH_DELAY_MS);
        Self {
            actor,
            scheme: scheme.appearance(),
            diff,
            collapse_lines,
            idle_pause_mins,
            search_delay_ms,
        }
    }

    /// Persists all preference keys to browser `localStorage` in JSON format compatible with
    /// both legacy and current decoders.
    pub fn save(&self) {
        self.save_to(|k, v| browser::storage_set(true, k, v));
    }

    /// Persists all preference keys via a storage writer callback (testable without browser globals).
    pub fn save_to(&self, mut set: impl FnMut(&str, &str)) {
        set(KEY_ACTOR, &encode_pref_string(&self.actor));
        set(KEY_SCHEME, &encode_pref_string(self.scheme.label()));
        set(KEY_DIFF, &encode_pref_string(self.diff.label()));
        set(KEY_COLLAPSE, &self.collapse_lines.to_string());
        set(KEY_IDLE, &self.idle_pause_mins.to_string());
        set(KEY_SEARCH_DELAY, &self.search_delay_ms.to_string());
    }
}

/// Returns `true` when `current` still equals the `submitted` snapshot, meaning no newer edits
/// arrived while a submit request was in flight and the draft/input may safely be cleared.
#[must_use]
pub fn should_clear_after_submit(current: &str, submitted: &str) -> bool {
    current == submitted
}

/// Session draft store backed by an in-memory map plus a persistence backend (`sessionStorage`).
///
/// Distinguishes an absent or cleared draft (`None`) from a deliberately emptied draft (`Some("")`)
/// so edit forms preserve cleared descriptions or labels across reloads and fall back to server
/// values only when no draft exists.
#[derive(Debug, Default)]
pub struct DraftStore {
    entries: HashMap<String, Option<String>>,
}

impl DraftStore {
    /// Reads a draft if present (including `Some("")` for deliberately emptied fields), falling
    /// back to `read_storage` when not yet cached in memory.
    #[must_use]
    pub fn get_opt(
        &self,
        key: &str,
        read_storage: impl FnOnce(&str) -> Option<String>,
    ) -> Option<String> {
        if let Some(entry) = self.entries.get(key) {
            return entry.clone();
        }
        read_storage(&format!("{DRAFT_PREFIX}{key}"))
    }

    /// Reads a draft as a string, returning `""` when absent.
    #[must_use]
    pub fn get(&self, key: &str, read_storage: impl FnOnce(&str) -> Option<String>) -> String {
        self.get_opt(key, read_storage).unwrap_or_default()
    }

    /// Persists a draft value — including an empty string `""` — so deliberate clearing survives
    /// reloads until [`Self::clear`] is called.
    pub fn set(&mut self, key: &str, val: &str, write_storage: impl FnOnce(&str, &str)) {
        self.entries.insert(key.to_owned(), Some(val.to_owned()));
        write_storage(&format!("{DRAFT_PREFIX}{key}"), val);
    }

    /// Explicitly removes a draft so subsequent reads return `None` and fall back to server data.
    pub fn clear(&mut self, key: &str, remove_storage: impl FnOnce(&str)) {
        self.entries.insert(key.to_owned(), None);
        remove_storage(&format!("{DRAFT_PREFIX}{key}"));
    }

    /// Clears a draft only when its current value still equals `submitted`, preserving newer
    /// typing entered while a request was in flight.
    pub fn clear_if_unchanged(
        &mut self,
        key: &str,
        submitted: &str,
        read_storage: impl FnOnce(&str) -> Option<String>,
        remove_storage: impl FnOnce(&str),
    ) -> bool {
        let current = self.get(key, read_storage);
        if should_clear_after_submit(&current, submitted) {
            self.clear(key, remove_storage);
            true
        } else {
            false
        }
    }
}

/// Active modal sheet overlay, if any.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActiveSheet {
    Help,
    Settings,
    Search,
    NewPull {
        repo: String,
    },
    Merge {
        repo: String,
        pr_number: u64,
        base_branch: String,
        head_branch: String,
        pr_title: String,
        checks_note: String,
        checks_warn: bool,
    },
    Promote {
        repo: String,
        base_branch: String,
        head_branch: String,
        head_sha: String,
        ahead_by: u64,
        open_pr_number: Option<u64>,
        commits: Vec<CommitSummary>,
    },
}

struct AppShared {
    client: AnvilClient,
    pr_diff_cache: Arc<Mutex<PrDiffCache>>,
    drafts: Arc<Mutex<DraftStore>>,
    scroll_retry: RwSignal<u64>,
}

/// Top-level copyable reactive context shared across all views via Leptos context.
#[derive(Clone, Copy)]
pub struct AppCtx {
    shared: StoredValue<AppShared>,
    pub web_route: RwSignal<WebRoute>,
    pub target_hash: RwSignal<Option<String>>,
    pub caps: RwSignal<Capabilities>,
    pub caps_ready: RwSignal<bool>,
    pub conn: RwSignal<ConnectionState>,
    pub tick: RwSignal<u64>,
    pub now_secs: RwSignal<i64>,
    pub wide: RwSignal<bool>,
    pub prefers_dark: RwSignal<bool>,
    pub prefs: RwSignal<WebPrefs>,
    pub sheet: RwSignal<Option<ActiveSheet>>,
    pub repos_cache: RwSignal<Option<Vec<RepoInfo>>>,
    pub filter_text: RwSignal<String>,
    pub pr_merge_trigger: RwSignal<u64>,
}

impl AppCtx {
    /// Initializes reactive state from browser `window.location`, `localStorage`, and media queries.
    ///
    /// # Panics
    ///
    /// Never panics in practice; falls back to the validated loopback URL if `window.location` is malformed.
    #[must_use]
    pub fn init() -> Self {
        let prefs = WebPrefs::load();
        let mut cfg = ClientConfig::new(browser::origin());
        cfg.actor.clone_from(&prefs.actor);
        let client = AnvilClient::new(cfg).unwrap_or_else(|_| {
            // Fallback only reachable if origin is somehow malformed on native tests.
            #[allow(
                clippy::unwrap_used,
                reason = "constant loopback URL is validated by unit tests"
            )]
            AnvilClient::new(ClientConfig::new("http://127.0.0.1:7781")).unwrap()
        });
        let (path, search, hash) = browser::current_location();
        let web_route = parse_url(&path, &search, &hash);
        let target_hash = hash_id(&hash);
        let shared = AppShared {
            client,
            pr_diff_cache: Arc::new(Mutex::new(PrDiffCache::default())),
            drafts: Arc::new(Mutex::new(DraftStore::default())),
            scroll_retry: RwSignal::new(0),
        };
        Self {
            shared: StoredValue::new(shared),
            web_route: RwSignal::new(web_route),
            target_hash: RwSignal::new(target_hash),
            caps: RwSignal::new(Capabilities::default()),
            caps_ready: RwSignal::new(false),
            conn: RwSignal::new(ConnectionState::Reconnecting),
            tick: RwSignal::new(0),
            now_secs: RwSignal::new(browser::now_secs()),
            wide: RwSignal::new(browser::is_wide()),
            prefers_dark: RwSignal::new(browser::prefers_dark()),
            prefs: RwSignal::new(prefs),
            sheet: RwSignal::new(None),
            repos_cache: RwSignal::new(None),
            filter_text: RwSignal::new(String::new()),
            pr_merge_trigger: RwSignal::new(0),
        }
    }

    /// Cheap clone of the underlying `AnvilClient`.
    #[must_use]
    pub fn client(&self) -> AnvilClient {
        self.shared.with_value(|s| s.client.clone())
    }

    /// Shared handle to the bounded PR diff cache keyed by `(repo, number, head_sha)`.
    #[must_use]
    pub fn pr_diff_cache(&self) -> Arc<Mutex<PrDiffCache>> {
        self.shared.with_value(|s| Arc::clone(&s.pr_diff_cache))
    }

    /// Signal incremented whenever async view content resolves while a hash anchor is pending.
    #[must_use]
    pub fn scroll_retry(&self) -> RwSignal<u64> {
        self.shared.with_value(|s| s.scroll_retry)
    }

    /// Returns a cached parsed PR diff if the cache contains `(repo, number, head_sha)`.
    #[must_use]
    pub fn cached_pr_diff(
        &self,
        repo: &str,
        number: u64,
        head_sha: &str,
    ) -> Option<Arc<Vec<DiffFile>>> {
        self.pr_diff_cache()
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(repo, number, head_sha)
    }

    /// Attempts to scroll to the pending deep-link anchor, clearing it once found.
    pub fn try_consume_anchor(&self, scroll_fn: impl FnOnce(&str) -> bool) -> bool {
        let mut pending = PendingAnchor {
            target: self.target_hash.get_untracked(),
        };
        if pending.try_consume(scroll_fn) {
            self.target_hash.set(None);
            true
        } else {
            false
        }
    }

    /// Signals that asynchronous content has finished rendering so any pending deep-link scroll
    /// can retry once the target element exists in the DOM.
    pub fn notify_anchor_ready(&self) {
        if self.target_hash.get_untracked().is_some() {
            self.scroll_retry().update(|n| *n = n.wrapping_add(1));
        }
    }

    /// Cancels any pending deep-link scroll (e.g. when the user scrolls manually).
    pub fn cancel_pending_anchor(&self) {
        if self.target_hash.get_untracked().is_some() {
            self.target_hash.set(None);
        }
    }

    /// Current resolved concrete [`Route`], handling `/:repo` once capabilities are known.
    #[must_use]
    pub fn resolved_route(&self) -> Option<Route> {
        let wr = self.web_route.get();
        let has_browse = self.caps.get().supports_browse();
        wr.resolve(has_browse)
    }

    /// Current active palette derived from `prefs.scheme` and `prefers_dark`.
    #[must_use]
    pub fn palette(&self) -> Palette {
        let scheme = self.prefs.get().scheme;
        let dark = self.prefers_dark.get();
        Palette::resolve(scheme, dark)
    }

    /// Increments the reactive refresh tick so active resources reload fresh data.
    pub fn bump_tick(&self) {
        self.tick.update(|n| *n = n.wrapping_add(1));
    }

    /// Navigates to a relative URL path (`pushState`), closes any open sheet, resets list filter,
    /// and scrolls to top unless a hash anchor is present.
    pub fn navigate_href(&self, href: &str) {
        self.apply_href(href, false);
    }

    /// Navigates directly to a typed [`Route`].
    pub fn navigate_route(&self, route: &Route) {
        self.apply_href(&route.to_href(), false);
    }

    /// Replaces the current URL with a typed [`Route`] without adding a history entry.
    pub fn replace_route(&self, route: &Route) {
        self.apply_href(&route.to_href(), true);
    }

    fn apply_href(&self, href: &str, replace: bool) {
        browser::set_url(href, replace);
        let (before_hash, hash) = href.split_once('#').unwrap_or((href, ""));
        let (path, search) = before_hash.split_once('?').unwrap_or((before_hash, ""));
        let next = parse_url(path, search, hash);
        let next_hash = hash_id(hash);
        self.sheet.set(None);
        self.filter_text.set(String::new());
        self.target_hash.set(next_hash.clone());
        self.web_route.set(next);
        if next_hash.is_none() {
            browser::scroll_to_top();
        }
    }

    /// Syncs reactive route state from browser `popstate` / `hashchange`.
    pub fn sync_location(&self, path: &str, search: &str, hash: &str) {
        let next = parse_url(path, search, hash);
        let next_hash = hash_id(hash);
        self.sheet.set(None);
        self.filter_text.set(String::new());
        self.target_hash.set(next_hash);
        self.web_route.set(next);
    }

    /// Looks up cached [`RepoInfo`] without triggering `/api/v1/repos`.
    #[must_use]
    pub fn cached_repo(&self, name: &str) -> Option<RepoInfo> {
        self.repos_cache
            .get()
            .and_then(|list| list.into_iter().find(|r| r.name == name))
    }

    /// Resolves a repository's default branch lazily (preserving `anvil-ui#52`):
    /// checks `repos_cache` -> `list_branches(repo)` -> `list_repos()` -> `"main"`.
    pub async fn resolve_default_branch(&self, repo: &str) -> String {
        if let Some(info) = self
            .repos_cache
            .get_untracked()
            .and_then(|list| list.into_iter().find(|r| r.name == repo))
            && !info.default_branch.is_empty()
        {
            return info.default_branch;
        }
        let client = self.client();
        if let Ok(branches) = client.list_branches(repo).await {
            if let Some(def) = branches.iter().find(|b| b.default) {
                return def.name.clone();
            }
            if let Some(first) = branches.first() {
                return first.name.clone();
            }
        }
        if let Ok(repos) = client.list_repos().await {
            let found = repos
                .iter()
                .find(|r| r.name == repo)
                .map(|r| r.default_branch.clone())
                .filter(|b| !b.is_empty());
            self.repos_cache.set(Some(repos));
            if let Some(branch) = found {
                return branch;
            }
        }
        "main".to_owned()
    }

    /// Builds a [`MdContext`] for safe Markdown rendering in the given repo/ref/dir.
    #[must_use]
    pub fn md_ctx(
        &self,
        repo: Option<&str>,
        git_ref: Option<&str>,
        base_dir: &str,
        known_dirs: BTreeSet<String>,
    ) -> MdContext {
        MdContext {
            repo: repo.map(str::to_owned),
            git_ref: git_ref.map(str::to_owned),
            base_dir: base_dir.to_owned(),
            commits_enabled: self.caps.get_untracked().supports_browse(),
            known_dirs,
        }
    }

    /// Updates user preferences, persists to `localStorage`, and syncs `actor` onto `AnvilClient`.
    pub fn update_prefs(&self, mutate: impl FnOnce(&mut WebPrefs)) {
        let prev = self.prefs.get_untracked();
        let mut next = prev.clone();
        mutate(&mut next);
        next.actor = validate_actor(&next.actor)
            .or_else(|| validate_actor(&prev.actor))
            .unwrap_or_else(|| DEFAULT_ACTOR.to_owned());
        next.collapse_lines = clamp_collapse_lines(next.collapse_lines);
        next.idle_pause_mins = clamp_idle_pause_mins(next.idle_pause_mins);
        next.search_delay_ms = clamp_search_delay_ms(next.search_delay_ms);
        next.save();
        self.client().set_actor(next.actor.clone());
        self.prefs.set(next);
    }

    /// Cycles color scheme (`t` shortcut).
    pub fn cycle_scheme(&self) {
        self.update_prefs(|p| p.scheme = p.scheme.next());
    }

    /// Toggles unified vs. split diff (`u` shortcut).
    pub fn toggle_diff(&self) {
        self.update_prefs(|p| p.diff = p.diff.toggled());
    }

    /// Reads a draft from `DraftStore` / `sessionStorage`, distinguishing absent (`None`) from a
    /// deliberately emptied field (`Some("")`).
    #[must_use]
    pub fn read_draft_opt(&self, key: &str) -> Option<String> {
        let store = self.shared.with_value(|s| Arc::clone(&s.drafts));
        store
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_opt(key, |full| browser::storage_get(false, full))
    }

    /// Reads a composer draft from `DraftStore` / `sessionStorage`, returning `""` when absent.
    #[must_use]
    pub fn read_draft(&self, key: &str) -> String {
        self.read_draft_opt(key).unwrap_or_default()
    }

    /// Persists a draft in `DraftStore` and `sessionStorage`, preserving deliberately emptied
    /// strings until [`Self::clear_draft`] is called.
    pub fn write_draft(&self, key: &str, val: &str) {
        let store = self.shared.with_value(|s| Arc::clone(&s.drafts));
        store
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .set(key, val, |full, v| browser::storage_set(false, full, v));
    }

    /// Removes a draft from `DraftStore` and `sessionStorage`.
    pub fn clear_draft(&self, key: &str) {
        let store = self.shared.with_value(|s| Arc::clone(&s.drafts));
        store
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear(key, |full| browser::storage_remove(false, full));
    }

    /// Clears a draft only if its current stored value still matches `submitted`, returning `true`
    /// when cleared and `false` when newer typing was preserved.
    pub fn clear_draft_if_unchanged(&self, key: &str, submitted: &str) -> bool {
        let store = self.shared.with_value(|s| Arc::clone(&s.drafts));
        store
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear_if_unchanged(
                key,
                submitted,
                |full| browser::storage_get(false, full),
                |full| browser::storage_remove(false, full),
            )
    }

    /// Clears the persistent draft and (if still mounted) `text` signal only when the persistent
    /// draft still equals `submitted`.
    ///
    /// Uses the persistent [`DraftStore`] for snapshot comparison and fallible signal writes so
    /// detached async completions never panic when a composer unmounts or the user navigates away.
    pub fn clear_composer_if_unchanged(
        &self,
        key: &str,
        text: RwSignal<String>,
        submitted: &str,
    ) -> bool {
        let cleared = self.clear_draft_if_unchanged(key, submitted);
        if cleared {
            let _ = text.try_set(String::new());
        }
        cleared
    }

    /// Runs the Search action (header button, `/`, `⌘k`). On the full Search page this focuses
    /// the existing query field instead of stacking a redundant search sheet on top of it.
    pub fn trigger_search(&self) {
        let has_browse = self.caps.get_untracked().supports_browse();
        let route = self.web_route.get_untracked().resolve(has_browse);
        match search_target(route.as_ref(), has_browse) {
            SearchTarget::Unavailable => {}
            SearchTarget::FocusPage => {
                self.sheet.set(None);
                browser::focus_selector(PAGE_SEARCH_INPUT);
            }
            SearchTarget::OpenSheet => self.sheet.set(Some(ActiveSheet::Search)),
        }
    }

    /// Dispatches a global keyboard shortcut produced by `anvil_client::keys::step`.
    pub fn handle_key_action(&self, action: KeyAction) {
        match action {
            KeyAction::Escape => {
                if self.sheet.get_untracked().is_some() {
                    self.sheet.set(None);
                } else {
                    browser::blur_active();
                }
            }
            KeyAction::Submit => browser::submit_focused_form(),
            KeyAction::Help => {
                let next = if matches!(self.sheet.get_untracked(), Some(ActiveSheet::Help)) {
                    None
                } else {
                    Some(ActiveSheet::Help)
                };
                self.sheet.set(next);
            }
            KeyAction::Search => self.trigger_search(),
            KeyAction::Filter => {
                browser::focus_selector("main input.filter");
            }
            KeyAction::Next => browser::step_row_focus(1),
            KeyAction::Prev => browser::step_row_focus(-1),
            KeyAction::Open => browser::open_focused_row(),
            KeyAction::FileStep(delta) => browser::step_diff_file(delta),
            KeyAction::ToggleSplit => self.toggle_diff(),
            KeyAction::ToggleFile => browser::toggle_active_diff_file(),
            KeyAction::Comment => {
                browser::focus_selector("main .composer textarea");
            }
            KeyAction::OpenMergeSheet => {
                self.pr_merge_trigger.update(|n| *n = n.wrapping_add(1));
            }
            KeyAction::CycleScheme => self.cycle_scheme(),
            KeyAction::Tab(tab) => {
                if let Some(Route::PrDetail { repo, number, .. }) = self.resolved_route() {
                    self.navigate_route(&Route::PrDetail {
                        repo,
                        number,
                        tab,
                        target_comment: None,
                    });
                }
            }
            KeyAction::Go(target) => self.handle_go(target),
        }
    }

    fn handle_go(&self, target: GoTarget) {
        let caps = self.caps.get_untracked();
        let repo = self.web_route.get_untracked().repo().map(str::to_owned);
        match target {
            GoTarget::Repos => self.navigate_route(&Route::Repos),
            GoTarget::Events => self.navigate_route(&Route::Events),
            GoTarget::Prs => {
                if let Some(r) = repo {
                    self.navigate_route(&Route::Prs {
                        repo: r,
                        all: false,
                    });
                }
            }
            GoTarget::Issues => {
                if let Some(r) = repo {
                    self.navigate_route(&Route::Issues {
                        repo: r,
                        all: false,
                    });
                }
            }
            GoTarget::Code => {
                if caps.supports_browse()
                    && let Some(r) = repo
                {
                    self.navigate_route(&Route::Tree {
                        repo: r,
                        rest: None,
                    });
                }
            }
            GoTarget::Commits => {
                if caps.supports_browse()
                    && let Some(r) = repo
                {
                    self.navigate_route(&Route::Commits {
                        repo: r,
                        git_ref: None,
                        skip: 0,
                    });
                }
            }
            GoTarget::Branches => {
                if let Some(r) = repo {
                    self.navigate_route(&Route::Branches { repo: r });
                }
            }
            GoTarget::Stats => {
                if caps.supports_stats()
                    && let Some(r) = repo
                {
                    self.navigate_route(&Route::Stats {
                        repo: r,
                        git_ref: None,
                    });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_prefs_decodes_legacy_json_and_raw_storage_with_actor_validation_and_idle_zero() {
        // Legacy SPA stored values with JSON.stringify (including quotes around strings).
        let legacy: HashMap<&str, &str> = HashMap::from([
            (KEY_ACTOR, "\"alice\""),
            (KEY_SCHEME, "\"github-dark\""),
            (KEY_DIFF, "\"split\""),
            (KEY_COLLAPSE, "120"),
            (KEY_IDLE, "0"),
            (KEY_SEARCH_DELAY, "350"),
        ]);
        let prefs = WebPrefs::load_from(|k| legacy.get(k).map(|v| (*v).to_owned()));
        assert_eq!(prefs.actor, "alice");
        assert_eq!(prefs.scheme, SchemeChoice::CleanDark);
        assert_eq!(prefs.diff, DiffMode::Split);
        assert_eq!(prefs.collapse_lines, 120);
        assert_eq!(prefs.idle_pause_mins, 0);
        assert_eq!(prefs.search_delay_ms, 350);

        // Plain unquoted values also decode cleanly.
        let raw: HashMap<&str, &str> = HashMap::from([
            (KEY_ACTOR, "bob.dev@team/1"),
            (KEY_SCHEME, "paper"),
            (KEY_DIFF, "split"),
            (KEY_COLLAPSE, "250"),
            (KEY_IDLE, "15"),
        ]);
        let raw_prefs = WebPrefs::load_from(|k| raw.get(k).map(|v| (*v).to_owned()));
        assert_eq!(raw_prefs.actor, "bob.dev@team/1");
        assert_eq!(raw_prefs.scheme, SchemeChoice::CleanLight);
        assert_eq!(raw_prefs.diff, DiffMode::Split);
        assert_eq!(raw_prefs.collapse_lines, 250);
        assert_eq!(raw_prefs.idle_pause_mins, 15);
        assert_eq!(raw_prefs.search_delay_ms, DEFAULT_SEARCH_DELAY_MS);

        // Invalid actor / corrupt JSON fall back cleanly to defaults.
        let corrupt: HashMap<&str, &str> = HashMap::from([
            (KEY_ACTOR, "\"bad<script>\""),
            (KEY_SCHEME, "null"),
            (KEY_DIFF, "123"),
            (KEY_COLLAPSE, "5"),
            (KEY_IDLE, "99999"),
        ]);
        let fallback = WebPrefs::load_from(|k| corrupt.get(k).map(|v| (*v).to_owned()));
        assert_eq!(fallback, WebPrefs::default());

        // Round-trip save_to -> load_from preserves all fields including idle=0.
        let mut saved = HashMap::<String, String>::new();
        prefs.save_to(|k, v| {
            saved.insert(k.to_owned(), v.to_owned());
        });
        assert_eq!(saved.get(KEY_ACTOR).map(String::as_str), Some("\"alice\""));
        assert_eq!(saved.get(KEY_IDLE).map(String::as_str), Some("0"));
        let reloaded = WebPrefs::load_from(|k| saved.get(k).cloned());
        assert_eq!(reloaded, prefs);
    }

    #[test]
    fn clear_composer_if_unchanged_is_safe_after_signal_disposal() {
        let root_owner = Owner::new();
        root_owner.with(|| {
            let ctx = AppCtx::init();
            ctx.write_draft("inline-1", "ship it");

            // Mount a child scope owning the inline composer signal, then dispose it before completion.
            let child_owner = Owner::new();
            let disposed_text = child_owner.with(|| RwSignal::new("ship it".to_owned()));
            child_owner.cleanup();

            // Must not panic when signal is disposed; clears persistent draft when unchanged.
            assert!(ctx.clear_composer_if_unchanged("inline-1", disposed_text, "ship it"));
            assert_eq!(ctx.read_draft_opt("inline-1"), None);

            // If newer edits were typed in a newly mounted composer before the old request finished,
            // the persistent draft must be preserved.
            ctx.write_draft("inline-2", "updated text");
            let child2 = Owner::new();
            let disposed_text2 = child2.with(|| RwSignal::new("first text".to_owned()));
            child2.cleanup();
            assert!(!ctx.clear_composer_if_unchanged("inline-2", disposed_text2, "first text"));
            assert_eq!(ctx.read_draft("inline-2"), "updated text");
        });
    }

    #[test]
    fn pending_anchor_retries_until_rendered_consumes_once_and_cancels_on_user_scroll() {
        let mut pending = PendingAnchor::default();
        pending.set(Some("c42".into()));

        // Before async comments render, target is not found and stays queued.
        assert!(!pending.try_consume(|_| false));
        assert_eq!(pending.target(), Some("c42"));

        // Once rendered, scroll succeeds and consumes the anchor.
        let mut scrolled_to = Vec::new();
        assert!(pending.try_consume(|id| {
            scrolled_to.push(id.to_owned());
            true
        }));
        assert_eq!(scrolled_to, vec!["c42"]);
        assert_eq!(pending.target(), None);

        // Subsequent refreshes do not re-scroll after consumption.
        assert!(!pending.try_consume(|id| {
            scrolled_to.push(id.to_owned());
            true
        }));
        assert_eq!(scrolled_to, vec!["c42"]);

        // Manual user scroll cancels pending anchor before async render completes.
        pending.set(Some("L99".into()));
        pending.cancel();
        assert_eq!(pending.target(), None);
        assert!(!pending.try_consume(|_| true));
    }

    #[test]
    fn draft_store_preserves_deliberately_emptied_fields_across_reload_and_clears_explicitly() {
        let mut storage = HashMap::<String, String>::new();
        let mut store = DraftStore::default();

        // Initially absent -> falls back to server value.
        assert_eq!(
            store.get_opt("eb:demo#1", |k| storage.get(k).cloned()),
            None
        );

        // User clears description to "" -> persisted as Some("") in storage.
        store.set("eb:demo#1", "", |k, v| {
            storage.insert(k.to_owned(), v.to_owned());
        });
        assert_eq!(
            store.get_opt("eb:demo#1", |k| storage.get(k).cloned()),
            Some(String::new())
        );

        // Simulate page reload with a fresh in-memory DraftStore backed by the same storage.
        let reloaded = DraftStore::default();
        assert_eq!(
            reloaded.get_opt("eb:demo#1", |k| storage.get(k).cloned()),
            Some(String::new()),
            "deliberately emptied draft must survive reload instead of reverting to server value"
        );

        // Explicit save or cancel clears the draft from memory and storage.
        store.clear("eb:demo#1", |k| {
            storage.remove(k);
        });
        assert_eq!(
            store.get_opt("eb:demo#1", |k| storage.get(k).cloned()),
            None
        );
        assert_eq!(
            reloaded.get_opt("eb:demo#1", |k| storage.get(k).cloned()),
            None
        );
    }

    #[test]
    fn draft_store_clear_if_unchanged_preserves_newer_typing() {
        let storage = std::cell::RefCell::new(HashMap::<String, String>::new());
        let mut store = DraftStore::default();

        store.set("c:demo#7", "first comment", |k, v| {
            storage.borrow_mut().insert(k.to_owned(), v.to_owned());
        });
        // While submit is in flight, user keeps typing.
        store.set("c:demo#7", "first comment + follow-up", |k, v| {
            storage.borrow_mut().insert(k.to_owned(), v.to_owned());
        });

        let cleared = store.clear_if_unchanged(
            "c:demo#7",
            "first comment",
            |k| storage.borrow().get(k).cloned(),
            |k| {
                storage.borrow_mut().remove(k);
            },
        );
        assert!(
            !cleared,
            "newer edits must not be erased on submit completion"
        );
        assert_eq!(
            store.get("c:demo#7", |k| storage.borrow().get(k).cloned()),
            "first comment + follow-up"
        );

        // Submitting the latest text clears cleanly when unchanged.
        let cleared2 = store.clear_if_unchanged(
            "c:demo#7",
            "first comment + follow-up",
            |k| storage.borrow().get(k).cloned(),
            |k| {
                storage.borrow_mut().remove(k);
            },
        );
        assert!(cleared2);
        assert_eq!(
            store.get_opt("c:demo#7", |k| storage.borrow().get(k).cloned()),
            None
        );
    }
}
