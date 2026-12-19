// Unsent text (comments, new issues, edits), kept in sessionStorage so a re-render or reload
// never loses it. A memory copy covers storage that is full or disabled.

export function createDrafts(storage) {
  const mem = new Map();
  const k = (key) => `anvil.draft.${key}`;
  return {
    get(key) {
      try {
        const v = storage?.getItem(k(key));
        if (v !== null && v !== undefined) return v;
      } catch {
        // fall back to memory
      }
      return mem.get(key) ?? "";
    },
    set(key, text) {
      if (text) mem.set(key, text);
      else mem.delete(key);
      try {
        if (text) storage?.setItem(k(key), text);
        else storage?.removeItem(k(key));
      } catch {
        // memory copy is enough
      }
    },
    clear(key) {
      this.set(key, "");
    },
  };
}
