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

  function evict(keep = null) {
    if (entries.size <= cap) return;
    for (const [key, ent] of entries) {
      if (entries.size <= cap) break;
      if (key === keep || current.has(key) || touched.has(key) || ent.inflight || ent.waiters > 0) continue;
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
    ent.inflightVer = ver;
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
          const active = current.has(key) || touched.has(key);
          ent.stale = !active;
          ent.fails++;
          if (active) scheduleRetry(key, ent);
        },
      )
      .finally(() => {
        if (ent.inflight !== p) return;
        ent.inflight = null;
        ent.inflightVer = null;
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
      ent = { data: undefined, has: false, error: null, stale: true, inflight: null, inflightVer: null, ctrl: null, loader, immutable, fails: 0, retry: null, ver: 0, waiters: 0 };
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
    if (!ent.inflight || ent.waiters > 0) return;
    const ctrl = ent.ctrl;
    ent.inflight = null;
    ent.inflightVer = null;
    ent.ctrl = null;
    if (!ent.has && !ent.error) ent.stale = true;
    ctrl?.abort();
  }

  function seed(key, data) {
    let ent = entries.get(key);
    if (ent && ent.has) return;
    if (!ent) {
      ent = { data, has: true, error: null, stale: false, inflight: null, inflightVer: null, ctrl: null, loader: null, immutable: false, fails: 0, retry: null, ver: 0, waiters: 0 };
      entries.set(key, ent);
      evict(key);
    } else {
      ent.data = data;
      ent.has = true;
      ent.error = null;
      ent.stale = false;
      touch(key, ent);
    }
  }

  function wait(key) {
    const ent = entries.get(key);
    if (!ent) return Promise.resolve(undefined);
    if (ent.has) return Promise.resolve(ent.data);
    if (ent.inflight) return ent.inflight.then(() => ent.data);
    return Promise.resolve(undefined);
  }

  const abortError = () => {
    const err = new Error("Aborted");
    err.name = "AbortError";
    return err;
  };

  // Imperative read that shares cached data and in-flight requests with view read()s.
  // Keeps the in-flight request alive across render cycles until all load() callers settle.
  // With { fresh: true }, never returns idle cached data without revalidating, never reuses
  // an in-flight request that predates a version bump (replacing it when unshared or awaiting
  // revalidation once it settles), and keeps awaiting mid-flight invalidations until fresh data
  // settles (up to maxFresh attempts) or signal aborts.
  function load(key, loader, { fresh = false, maxFresh = 5, signal = null } = {}) {
    if (signal?.aborted) return Promise.reject(abortError());
    let ent = entries.get(key);
    let created = false;
    if (!ent) {
      ent = { data: undefined, has: false, error: null, stale: true, inflight: null, inflightVer: null, ctrl: null, loader, immutable: false, fails: 0, retry: null, ver: 0, waiters: 0 };
      entries.set(key, ent);
      created = true;
    } else {
      if (!ent.loader) ent.loader = loader;
      touch(key, ent);
    }
    if (!fresh && ent.has && !ent.stale && !ent.error) return Promise.resolve(ent.data);
    if (fresh && ent.inflight && ent.inflightVer !== ent.ver && ent.waiters === 0) abortEntry(ent);
    ent.waiters++;
    if (!ent.inflight) fetchEntry(key, ent);
    if (created) evict(key);
    const p = ent.inflight;
    const dropFailed = () => {
      if (ent.waiters === 0 && !ent.has && !ent.inflight && !current.has(key) && !touched.has(key) && entries.get(key) === ent) {
        if (ent.retry) {
          timers.clearTimeout(ent.retry);
          ent.retry = null;
        }
        entries.delete(key);
      }
    };
    return new Promise((resolve, reject) => {
      let settled = false;
      const done = () => {
        if (settled) return false;
        settled = true;
        signal?.removeEventListener("abort", onAbort);
        ent.waiters--;
        return true;
      };
      const onAbort = () => {
        if (!done()) return;
        if (!current.has(key) && !touched.has(key)) abortEntry(ent);
        dropFailed();
        reject(abortError());
      };
      signal?.addEventListener("abort", onAbort, { once: true });
      p.then(
        () => {
          if (!done()) return;
          const err = ent.error;
          dropFailed();
          if (err) {
            reject(err);
            return;
          }
          if (fresh && ent.stale && entries.get(key) === ent) {
            if (maxFresh <= 1) {
              const staleErr = new Error("stale");
              staleErr.code = "STALE";
              reject(staleErr);
              return;
            }
            load(key, loader, { fresh: true, maxFresh: maxFresh - 1, signal }).then(resolve, reject);
            return;
          }
          resolve(ent.has ? ent.data : undefined);
        },
        (err) => {
          if (!done()) return;
          dropFailed();
          reject(err);
        },
      );
    });
  }

  return {
    read,
    peek: (key) => entries.get(key)?.data,
    pending: (key) => Boolean(entries.get(key)?.inflight),
    seed,
    wait,
    load,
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
        if (ent && ent.stale && !ent.inflight && ent.loader) fetchEntry(key, ent);
      }
    },
    // Advance entry versions without marking idle entries stale or starting fetches.
    // In-flight requests started earlier settle stale and are not reused by fresh loads.
    bump(match) {
      const test = match == null ? null : typeof match === "function" ? match : (k) => k === match;
      for (const [key, ent] of entries) {
        if (ent.immutable) continue;
        if (test && !test(key)) continue;
        ent.ver++;
      }
    },
    // After a write: mark matching keys stale and refresh the ones on screen.
    invalidate(match) {
      const test = typeof match === "function" ? match : (k) => k.startsWith(match);
      for (const [key, ent] of entries) {
        if (!test(key)) continue;
        markStale(ent);
        if (current.has(key) && !ent.inflight && ent.loader) fetchEntry(key, ent);
      }
    },
    size: () => entries.size,
    keys: () => [...entries.keys()],
    current: () => [...current],
  };
}
