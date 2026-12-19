// Keyed stale-while-revalidate cache. Each render calls begin(), read()s the keys it needs, then
// end(); requests no render wants any more are aborted, and tick() refreshes only the keys the
// current screen read. Immutable entries (keyed by commit sha) are never refetched.
// A failed fetch retries with backoff (retryMs doubling up to retryMaxMs) while its key is on
// screen; off screen it is just marked stale, so the next read() refetches it.
// Each entry has a version, bumped whenever it goes stale. A response that started before a bump
// is kept but leaves the entry stale, so a write during a request is never hidden by the old answer.

export function createCache({ cap = 200, onChange = () => {}, retryMs = 2000, retryMaxMs = 60000, timers = globalThis } = {}) {
  const entries = new Map();
  let touched = new Set();
  let current = new Set();

  const touch = (key, ent) => {
    entries.delete(key);
    entries.set(key, ent);
  };

  function evict() {
    if (entries.size <= cap) return;
    for (const [key, ent] of entries) {
      if (entries.size <= cap) break;
      if (current.has(key) || touched.has(key) || ent.inflight) continue;
      entries.delete(key);
    }
  }

  function scheduleRetry(key, ent) {
    const delay = Math.min(retryMaxMs, retryMs * 2 ** Math.min(ent.fails - 1, 30));
    ent.retry = timers.setTimeout(() => {
      ent.retry = null;
      if (entries.get(key) !== ent || ent.inflight || !ent.error) return;
      ent.stale = true;
      if (current.has(key)) fetchEntry(key, ent);
    }, delay);
  }

  function fetchEntry(key, ent) {
    if (ent.retry) {
      timers.clearTimeout(ent.retry);
      ent.retry = null;
    }
    const ctrl = new AbortController();
    ent.ctrl = ctrl;
    const ver = ent.ver;
    let started;
    try {
      started = Promise.resolve(ent.loader(ctrl.signal));
    } catch (err) {
      started = Promise.reject(err);
    }
    const p = started
      .then(
        (data) => {
          if (ent.inflight !== p) return;
          ent.data = data;
          ent.has = true;
          ent.error = null;
          ent.stale = ent.ver !== ver;
          ent.fails = 0;
        },
        (err) => {
          if (ent.inflight !== p) return;
          if (err && err.name === "AbortError") return;
          ent.error = err;
          ent.stale = false;
          ent.fails++;
          scheduleRetry(key, ent);
        },
      )
      .finally(() => {
        if (ent.inflight !== p) return;
        ent.inflight = null;
        ent.ctrl = null;
        if (entries.get(key) !== ent) return;
        if (ent.stale && !ent.error && current.has(key)) fetchEntry(key, ent);
        onChange(key);
      });
    ent.inflight = p;
    return p;
  }

  function read(key, loader, { immutable = false } = {}) {
    touched.add(key);
    let ent = entries.get(key);
    if (!ent) {
      ent = { data: undefined, has: false, error: null, stale: true, inflight: null, ctrl: null, loader, immutable, fails: 0, retry: null, ver: 0 };
      entries.set(key, ent);
      evict();
    } else {
      ent.loader = loader;
      touch(key, ent);
    }
    if ((ent.stale || (!ent.has && !ent.error)) && !ent.inflight) fetchEntry(key, ent);
    return { data: ent.data, has: ent.has, error: ent.error, loading: Boolean(ent.inflight) };
  }

  function markStale(ent) {
    ent.stale = true;
    ent.ver++;
  }

  function abortEntry(ent) {
    if (!ent.inflight) return;
    const ctrl = ent.ctrl;
    ent.inflight = null;
    ent.ctrl = null;
    if (!ent.has && !ent.error) ent.stale = true;
    ctrl?.abort();
  }

  return {
    read,
    peek: (key) => entries.get(key)?.data,
    begin() {
      touched = new Set();
    },
    end() {
      for (const [key, ent] of entries) if (!touched.has(key)) abortEntry(ent);
      current = touched;
      evict();
    },
    // Something changed on the server: everything is stale, refresh what is on screen.
    tick() {
      for (const ent of entries.values()) if (!ent.immutable) markStale(ent);
      for (const key of current) {
        const ent = entries.get(key);
        if (ent && ent.stale && !ent.inflight) fetchEntry(key, ent);
      }
    },
    // After a write: mark matching keys stale and refresh the ones on screen.
    invalidate(match) {
      const test = typeof match === "function" ? match : (k) => k.startsWith(match);
      for (const [key, ent] of entries) {
        if (!test(key)) continue;
        markStale(ent);
        if (current.has(key) && !ent.inflight) fetchEntry(key, ent);
      }
    },
    size: () => entries.size,
    keys: () => [...entries.keys()],
    current: () => [...current],
  };
}
