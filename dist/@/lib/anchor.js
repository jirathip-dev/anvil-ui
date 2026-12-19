// The URL fragment to scroll to. The first render of a page usually has no data yet, so the
// element isn't there: every render retries until it appears, the route changes, or the user
// takes over scrolling.

export function createAnchor() {
  let id = null;
  return {
    set(v) {
      id = v || null;
    },
    cancel() {
      id = null;
    },
    pending: () => id,
    // find(id) -> element or null. Returns the element once, the first time it exists.
    take(find) {
      if (!id) return null;
      const el = find(id);
      if (el) id = null;
      return el || null;
    },
  };
}
