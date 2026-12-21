//! Stale-while-revalidate `Loadable` container, typed cache keys, and bounded LRU cache.

use std::borrow::Borrow;
use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::diff::DiffFile;

/// Default maximum number of cached entries per dynamic map (mirrors `dist/@/store/cache.js`).
pub const DEFAULT_CACHE_CAP: usize = 200;

/// Default maximum number of parsed PR diffs kept in [`PrDiffCache`].
pub const DEFAULT_PR_DIFF_CACHE_CAP: usize = 16;

/// Stale-while-revalidate container for one fetched slice of forge state.
///
/// Mirrors `dist/@/store/cache.js`: each fetch start and each invalidation bumps `version`;
/// `active_version` tracks the latest in-flight request so superseded or cancelled replies never
/// overwrite newer data or clear `loading` prematurely, while a response that started before a
/// concurrent invalidation (`mark_stale`) still populates `data` with `stale = true`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loadable<T> {
    pub data: Option<T>,
    pub loading: bool,
    pub stale: bool,
    pub error: Option<String>,
    pub version: u64,
    pub active_version: Option<u64>,
    pub immutable: bool,
}

impl<T> Default for Loadable<T> {
    fn default() -> Self {
        Self {
            data: None,
            loading: false,
            stale: true,
            error: None,
            version: 0,
            active_version: None,
            immutable: false,
        }
    }
}

impl<T> Loadable<T> {
    /// Creates an immutable entry (e.g. commit details keyed by SHA) that never goes stale on ticks.
    #[must_use]
    pub fn immutable() -> Self {
        Self {
            immutable: true,
            ..Self::default()
        }
    }

    /// Marks the entry as loading, bumps `version`, and records the active in-flight token so an
    /// older overlapping fetch cannot overwrite a newer one.
    pub fn begin_load(&mut self) -> u64 {
        let next = self.version.saturating_add(1);
        self.begin_load_with(next)
    }

    /// Marks the entry as loading using a strictly monotonic version at least `next_version`,
    /// preventing version reuse when a cache entry is evicted and later re-created.
    pub fn begin_load_with(&mut self, next_version: u64) -> u64 {
        self.version = self.version.saturating_add(1).max(next_version);
        self.loading = true;
        self.active_version = Some(self.version);
        self.version
    }

    /// Applies a completed fetch result started at `started_version`.
    ///
    /// Returns `true` if the result belonged to the active fetch (or initialized an untouched slot
    /// directly at version 0 without `begin_load`), and `false` if it was superseded or cancelled.
    pub fn apply_result(&mut self, started_version: u64, result: Result<T, String>) -> bool {
        let matches = match self.active_version {
            Some(active) => active == started_version,
            None => {
                started_version == 0
                    && self.version == 0
                    && self.data.is_none()
                    && self.error.is_none()
            }
        };
        if !matches {
            return false;
        }
        self.active_version = None;
        self.loading = false;
        match result {
            Ok(value) => {
                self.data = Some(value);
                self.error = None;
                self.stale = self.version != started_version;
            }
            Err(message) => {
                self.error = Some(message);
                self.stale = false;
            }
        }
        true
    }

    /// Clears `loading` when an in-flight fetch started at `started_version` is dropped/cancelled.
    ///
    /// No-op if a newer fetch has already superseded `started_version`.
    pub fn cancel_load(&mut self, started_version: u64) -> bool {
        if self.active_version != Some(started_version) {
            return false;
        }
        self.active_version = None;
        self.loading = false;
        self.version = self.version.saturating_add(1);
        if self.data.is_none() && self.error.is_none() {
            self.stale = true;
        }
        true
    }

    /// Immediately stores a known-fresh value (e.g. returned from a write mutation).
    pub fn set_fresh(&mut self, value: T) {
        self.version = self.version.saturating_add(1);
        self.active_version = None;
        self.data = Some(value);
        self.loading = false;
        self.stale = false;
        self.error = None;
    }

    /// Marks the entry stale and bumps its version unless it is immutable.
    pub fn mark_stale(&mut self) {
        if !self.immutable {
            self.stale = true;
            self.version = self.version.saturating_add(1);
        }
    }
}

/// Open-only and all-state cached list slots for issues or pull requests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilteredList<T> {
    pub open: Loadable<Vec<T>>,
    pub all: Loadable<Vec<T>>,
}

impl<T> Default for FilteredList<T> {
    fn default() -> Self {
        Self {
            open: Loadable::default(),
            all: Loadable::default(),
        }
    }
}

impl<T> FilteredList<T> {
    /// Returns the slot matching the `open_only` filter.
    #[must_use]
    pub const fn get(&self, open_only: bool) -> &Loadable<Vec<T>> {
        if open_only { &self.open } else { &self.all }
    }

    /// Returns a mutable reference to the slot matching the `open_only` filter.
    pub const fn get_mut(&mut self, open_only: bool) -> &mut Loadable<Vec<T>> {
        if open_only {
            &mut self.open
        } else {
            &mut self.all
        }
    }

    /// Marks both the open-only and all-state lists stale.
    pub fn mark_stale(&mut self) {
        self.open.mark_stale();
        self.all.mark_stale();
    }
}

/// Cache key distinguishing global vs per-repo event feeds and page limits.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EventsKey {
    pub repo: Option<String>,
    pub limit: usize,
}

/// Cache key distinguishing commit log pages by git ref, offset (`skip`), and page size (`limit`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CommitLogKey {
    pub git_ref: String,
    pub skip: usize,
    pub limit: usize,
}

/// Cache key distinguishing single-repo vs global code searches by scope, query, ref, and limit.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SearchKey {
    pub repo: Option<String>,
    pub query: String,
    pub git_ref: Option<String>,
    pub limit: Option<usize>,
}

#[derive(Debug)]
struct CacheEntry<V> {
    last_used: AtomicU64,
    value: V,
}

impl<V: Clone> Clone for CacheEntry<V> {
    fn clone(&self) -> Self {
        Self {
            last_used: AtomicU64::new(self.last_used.load(Ordering::Relaxed)),
            value: self.value.clone(),
        }
    }
}

/// Bounded LRU cache backed by a `BTreeMap` for deterministic iteration order.
///
/// Entries currently pinned (e.g. in-flight loads) are skipped during eviction and trimmed as
/// soon as they finish. Reading via [`Self::get`] marks the entry most-recently used, and
/// [`Self::next_version`] allocates strictly increasing fetch versions that never reset after
/// eviction.
#[derive(Debug)]
pub struct BoundedCache<K, V> {
    cap: usize,
    tick: AtomicU64,
    version_seq: u64,
    entries: BTreeMap<K, CacheEntry<V>>,
}

impl<K: Clone, V: Clone> Clone for BoundedCache<K, V> {
    fn clone(&self) -> Self {
        Self {
            cap: self.cap,
            tick: AtomicU64::new(self.tick.load(Ordering::Relaxed)),
            version_seq: self.version_seq,
            entries: self.entries.clone(),
        }
    }
}

impl<K, V> Default for BoundedCache<K, V> {
    fn default() -> Self {
        Self::with_cap(DEFAULT_CACHE_CAP)
    }
}

impl<K: PartialEq, V: PartialEq> PartialEq for BoundedCache<K, V> {
    fn eq(&self, other: &Self) -> bool {
        self.cap == other.cap
            && self.entries.len() == other.entries.len()
            && self
                .entries
                .iter()
                .zip(other.entries.iter())
                .all(|((lk, lv), (rk, rv))| lk == rk && lv.value == rv.value)
    }
}

impl<K: Eq, V: Eq> Eq for BoundedCache<K, V> {}

impl<K, V> BoundedCache<K, V> {
    /// Creates a cache capped at [`DEFAULT_CACHE_CAP`] entries.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a cache capped at `cap` entries (minimum 1).
    #[must_use]
    pub const fn with_cap(cap: usize) -> Self {
        Self {
            cap: if cap == 0 { 1 } else { cap },
            tick: AtomicU64::new(0),
            version_seq: 0,
            entries: BTreeMap::new(),
        }
    }

    /// Maximum number of unpinned entries retained by the cache.
    #[must_use]
    pub const fn cap(&self) -> usize {
        self.cap
    }

    /// Number of entries currently stored.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` when the cache has no entries.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Iterates over `(key, value)` pairs in deterministic key order.
    pub fn iter(&self) -> impl Iterator<Item = (&K, &V)> {
        self.entries.iter().map(|(k, e)| (k, &e.value))
    }

    /// Iterates mutably over `(key, value)` pairs in deterministic key order.
    pub fn iter_mut(&mut self) -> impl Iterator<Item = (&K, &mut V)> {
        self.entries.iter_mut().map(|(k, e)| (k, &mut e.value))
    }

    /// Iterates over cached values.
    pub fn values(&self) -> impl Iterator<Item = &V> {
        self.entries.values().map(|e| &e.value)
    }

    /// Iterates mutably over cached values.
    pub fn values_mut(&mut self) -> impl Iterator<Item = &mut V> {
        self.entries.values_mut().map(|e| &mut e.value)
    }

    /// Allocates a strictly monotonic fetch version greater than both every prior version handed
    /// out by this cache and `current_slot_version`, so re-creating an evicted key never collides
    /// with an older in-flight reply.
    pub fn next_version(&mut self, current_slot_version: u64) -> u64 {
        self.version_seq = self.version_seq.max(current_slot_version).saturating_add(1);
        self.version_seq
    }

    fn next_tick(&self) -> u64 {
        self.tick.fetch_add(1, Ordering::Relaxed).saturating_add(1)
    }
}

impl<K: Ord, V> BoundedCache<K, V> {
    /// Returns `true` if `key` is present.
    #[must_use]
    pub fn contains_key<Q>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        self.entries.contains_key(key)
    }

    /// Looks up a cached value by key without mutating LRU recency.
    #[must_use]
    pub fn peek<Q>(&self, key: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        self.entries.get(key).map(|e| &e.value)
    }

    /// Looks up a cached value mutably without mutating LRU recency.
    pub fn peek_mut<Q>(&mut self, key: &Q) -> Option<&mut V>
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        self.entries.get_mut(key).map(|e| &mut e.value)
    }

    /// Marks `key` as most-recently used if present.
    pub fn touch<Q>(&mut self, key: &Q)
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        let used = self.next_tick();
        if let Some(entry) = self.entries.get_mut(key) {
            *entry.last_used.get_mut() = used;
        }
    }

    /// Looks up a cached value by key and marks it most-recently used.
    #[must_use]
    pub fn get<Q>(&self, key: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        let entry = self.entries.get(key)?;
        entry.last_used.store(self.next_tick(), Ordering::Relaxed);
        Some(&entry.value)
    }

    /// Looks up a cached value mutably and marks it most-recently used.
    pub fn get_mut<Q>(&mut self, key: &Q) -> Option<&mut V>
    where
        K: Borrow<Q>,
        Q: Ord + ?Sized,
    {
        let used = self.next_tick();
        self.entries.get_mut(key).map(|e| {
            *e.last_used.get_mut() = used;
            &mut e.value
        })
    }

    /// Evicts least-recently-used unpinned entries until `len() <= target_len`.
    fn evict_to(&mut self, target_len: usize, is_pinned: impl Fn(&V) -> bool)
    where
        K: Clone,
    {
        while self.entries.len() > target_len {
            let victim = self
                .entries
                .iter()
                .filter(|(_, entry)| !is_pinned(&entry.value))
                .min_by_key(|(_, entry)| entry.last_used.load(Ordering::Relaxed))
                .map(|(k, _)| k.clone());
            let Some(key) = victim else {
                break;
            };
            let _ = self.entries.remove(&key);
        }
    }

    /// Evicts least-recently-used unpinned entries until `len() <= self.cap`.
    pub fn evict_unpinned(&mut self, is_pinned: impl Fn(&V) -> bool)
    where
        K: Clone,
    {
        self.evict_to(self.cap, is_pinned);
    }

    /// Looks up `key`, inserting `create()` and evicting the oldest unpinned entry if full.
    pub fn get_or_insert_with(
        &mut self,
        key: K,
        create: impl FnOnce() -> V,
        is_pinned: impl Fn(&V) -> bool,
    ) -> &mut V
    where
        K: Clone,
    {
        let used = self.next_tick();
        if !self.entries.contains_key(&key) {
            self.evict_to(self.cap.saturating_sub(1), is_pinned);
        }
        let entry = self.entries.entry(key).or_insert_with(|| CacheEntry {
            last_used: AtomicU64::new(used),
            value: create(),
        });
        *entry.last_used.get_mut() = used;
        &mut entry.value
    }
}

#[derive(Debug, Clone)]
struct PrDiffEntry {
    repo: String,
    number: u64,
    head_sha: String,
    files: Arc<Vec<DiffFile>>,
}

/// Bounded cache of parsed pull-request diffs keyed by `(repo, number, head_sha)`.
///
/// Reuses parsed diffs when switching tabs or revisiting a PR at the same head SHA, and
/// automatically invalidates whenever `head_sha` advances.
#[derive(Debug, Clone)]
pub struct PrDiffCache {
    cap: usize,
    entries: VecDeque<PrDiffEntry>,
}

impl Default for PrDiffCache {
    fn default() -> Self {
        Self::with_capacity(DEFAULT_PR_DIFF_CACHE_CAP)
    }
}

impl PrDiffCache {
    /// Creates an empty cache holding at most `cap` entries (minimum 1).
    #[must_use]
    pub fn with_capacity(cap: usize) -> Self {
        Self {
            cap: cap.max(1),
            entries: VecDeque::new(),
        }
    }

    /// Number of cached PR diff entries.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` when the cache holds no entries.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Returns cached parsed diff files if `(repo, number, head_sha)` matches.
    #[must_use]
    pub fn get(&self, repo: &str, number: u64, head_sha: &str) -> Option<Arc<Vec<DiffFile>>> {
        if head_sha.is_empty() {
            return None;
        }
        self.entries
            .iter()
            .find(|e| e.repo == repo && e.number == number && e.head_sha == head_sha)
            .map(|e| Arc::clone(&e.files))
    }

    /// Stores parsed diff files for `(repo, number, head_sha)`, replacing any older SHA for the
    /// same PR and evicting the oldest entry if the cache is full.
    pub fn insert(
        &mut self,
        repo: String,
        number: u64,
        head_sha: String,
        files: Arc<Vec<DiffFile>>,
    ) {
        if head_sha.is_empty() {
            return;
        }
        self.entries
            .retain(|e| !(e.repo == repo && e.number == number));
        while self.entries.len() >= self.cap {
            self.entries.pop_front();
        }
        self.entries.push_back(PrDiffEntry {
            repo,
            number,
            head_sha,
            files,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::parse_diff;

    #[test]
    fn pr_diff_cache_hits_same_sha_invalidates_on_new_sha_and_evicts_oldest() {
        let mut cache = PrDiffCache::with_capacity(2);
        let diff_a = Arc::new(parse_diff(
            "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1 +1 @@\n-old\n+new\n",
        ));
        let diff_b = Arc::new(parse_diff(
            "diff --git a/b.rs b/b.rs\n--- a/b.rs\n+++ b/b.rs\n@@ -1 +1 @@\n-x\n+y\n",
        ));

        // Empty head_sha is never cached or matched.
        cache.insert("demo".into(), 1, String::new(), Arc::clone(&diff_a));
        assert!(cache.is_empty());
        assert!(cache.get("demo", 1, "").is_none());

        cache.insert("demo".into(), 1, "sha1".into(), Arc::clone(&diff_a));
        assert_eq!(cache.len(), 1);
        assert!(cache.get("demo", 1, "sha1").is_some());
        assert!(cache.get("demo", 1, "sha2").is_none());

        // Updating head SHA for the same PR replaces the previous SHA entry.
        cache.insert("demo".into(), 1, "sha2".into(), Arc::clone(&diff_b));
        assert_eq!(cache.len(), 1);
        assert!(cache.get("demo", 1, "sha1").is_none());
        assert_eq!(
            cache.get("demo", 1, "sha2").map(|f| f.len()),
            Some(diff_b.len())
        );

        // Filling past capacity evicts the oldest entry.
        cache.insert("demo".into(), 2, "shaA".into(), Arc::clone(&diff_a));
        cache.insert("demo".into(), 3, "shaB".into(), Arc::clone(&diff_a));
        assert_eq!(cache.len(), 2);
        assert!(cache.get("demo", 1, "sha2").is_none());
        assert!(cache.get("demo", 2, "shaA").is_some());
        assert!(cache.get("demo", 3, "shaB").is_some());
    }

    #[test]
    fn loadable_ignores_superseded_fetch_and_keeps_newer_fresh() {
        let mut slot: Loadable<&str> = Loadable::default();
        let v1 = slot.begin_load();
        let v2 = slot.begin_load();
        assert_ne!(v1, v2);
        assert!(slot.loading);

        // Newer response finishes first -> fresh.
        assert!(slot.apply_result(v2, Ok("foobar")));
        assert!(!slot.loading);
        assert!(!slot.stale);
        assert_eq!(slot.data, Some("foobar"));

        // Older response arrives late -> ignored, does not overwrite data or error.
        assert!(!slot.apply_result(v1, Ok("foo")));
        assert!(!slot.apply_result(v1, Err("late error".into())));
        assert_eq!(slot.data, Some("foobar"));
        assert_eq!(slot.error, None);
        assert!(!slot.stale);
    }

    #[test]
    fn loadable_older_reply_while_newer_in_flight_leaves_loading_true() {
        let mut slot: Loadable<&str> = Loadable::default();
        let v1 = slot.begin_load();
        let v2 = slot.begin_load();

        assert!(!slot.apply_result(v1, Ok("stale")));
        assert!(slot.loading);
        assert_eq!(slot.data, None);

        assert!(slot.apply_result(v2, Ok("fresh")));
        assert!(!slot.loading);
        assert_eq!(slot.data, Some("fresh"));
    }

    #[test]
    fn loadable_cancel_clears_loading_unless_superseded() {
        let mut slot: Loadable<&str> = Loadable::default();
        let v1 = slot.begin_load();
        assert!(slot.cancel_load(v1));
        assert!(!slot.loading);
        assert!(slot.stale);
        assert!(!slot.apply_result(v1, Ok("zombie")));

        // Supersede v2 with v3; cancelling v2 must not clear v3's loading state.
        let v2 = slot.begin_load();
        let v3 = slot.begin_load();
        assert!(!slot.cancel_load(v2));
        assert!(slot.loading);
        assert!(slot.cancel_load(v3));
        assert!(!slot.loading);
    }

    #[test]
    fn bounded_cache_evicts_lru_touches_on_get_and_preserves_pinned_entries() {
        let mut cache: BoundedCache<String, Loadable<u64>> = BoundedCache::with_cap(3);
        let pinned = |v: &Loadable<u64>| v.loading;

        for idx in 0..3u64 {
            let ver = cache.next_version(0);
            let entry = cache.get_or_insert_with(format!("k{idx}"), Loadable::default, pinned);
            let v = entry.begin_load_with(ver);
            let _ = entry.apply_result(v, Ok(idx));
        }
        // Immutable read via `get` marks k0 as recently used so k1 becomes the LRU victim.
        assert_eq!(cache.get("k0").and_then(|s| s.data), Some(0));
        let ver = cache.next_version(0);
        let entry = cache.get_or_insert_with("k3".into(), Loadable::default, pinned);
        let v = entry.begin_load_with(ver);
        let _ = entry.apply_result(v, Ok(3));

        assert_eq!(cache.len(), 3);
        assert!(cache.contains_key("k0"));
        assert!(!cache.contains_key("k1"));
        assert!(cache.contains_key("k2"));
        assert!(cache.contains_key("k3"));

        // Pin all 3 entries as loading, insert a 4th, then finish one and trim back to cap.
        for key in ["k0", "k2", "k3"] {
            let cur = cache.peek(key).map_or(0, |s| s.version);
            let ver = cache.next_version(cur);
            if let Some(slot) = cache.get_mut(key) {
                let _ = slot.begin_load_with(ver);
            }
        }
        let _ = cache.get_or_insert_with("k4".into(), Loadable::default, pinned);
        assert_eq!(cache.len(), 4);
        if let Some(slot) = cache.get_mut("k0") {
            let v = slot.version;
            let _ = slot.apply_result(v, Ok(0));
        }
        cache.evict_unpinned(pinned);
        assert_eq!(cache.len(), 3);
    }
}
