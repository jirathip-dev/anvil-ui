// Keyed stale-while-revalidate cache. Each render calls begin(), read()s the keys it needs, then
// end(); requests no render wants any more are aborted, and tick() refreshes only the keys the
// current screen read. Immutable entries (keyed by commit sha) are never refetched.

export function createCache({ cap = 200, onChange = () => {} } = {}) {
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

  function fetchEntry(key, ent) {
    const ctrl = new AbortController();
    ent.ctrl = ctrl;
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
          ent.stale = false;
        },
        (err) => {
          if (ent.inflight !== p) return;
          if (err && err.name === "AbortError") return;
          ent.error = err;
          ent.stale = false;
        },
      )
      .finally(() => {
        if (ent.inflight !== p) return;
        ent.inflight = null;
        ent.ctrl = null;
        if (entries.get(key) === ent) onChange(key);
      });
    ent.inflight = p;
    return p;
  }

  function read(key, loader, { immutable = false } = {}) {
    touched.add(key);
    let ent = entries.get(key);
    if (!ent) {
      ent = { data: undefined, has: false, error: null, stale: true, inflight: null, ctrl: null, loader, immutable };
      entries.set(key, ent);
      evict();
    } else {
      ent.loader = loader;
      touch(key, ent);
    }
    if ((ent.stale || (!ent.has && !ent.error)) && !ent.inflight) fetchEntry(key, ent);
    return { data: ent.data, has: ent.has, error: ent.error, loading: Boolean(ent.inflight) };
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
      for (const ent of entries.values()) if (!ent.immutable) ent.stale = true;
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
        ent.stale = true;
        if (current.has(key) && !ent.inflight) fetchEntry(key, ent);
      }
    },
    size: () => entries.size,
    keys: () => [...entries.keys()],
    current: () => [...current],
  };
}
