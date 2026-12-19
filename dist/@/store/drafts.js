// Unsent text (comments, new issues, edits), kept in sessionStorage so a re-render or reload
// never loses it. The memory copy is always the latest text (storage may be full, disabled or
// fail to remove), so it wins; storage only fills in after a reload. An empty string the user
// typed is still a draft (has() is true); clear() marks "no draft" so views fall back to server values.

export function createDrafts(storage) {
  const mem = new Map();
  const k = (key) => `anvil.draft.${key}`;
  return {
    get(key) {
      if (mem.has(key)) return mem.get(key) ?? "";
      try {
        const v = storage?.getItem(k(key));
        if (v !== null && v !== undefined) return v;
      } catch {
        // no storage: nothing saved before this page load
      }
      return "";
    },
    has(key) {
      if (mem.has(key)) return mem.get(key) !== null;
      try {
        return Boolean(storage?.getItem(k(key)));
      } catch {
        return false;
      }
    },
    set(key, text) {
      mem.set(key, text || "");
      try {
        if (text) storage?.setItem(k(key), text);
        else storage?.removeItem(k(key));
      } catch {
        // memory copy is enough
      }
    },
    clear(key) {
      this.set(key, "");
      mem.set(key, null);
    },
  };
}
