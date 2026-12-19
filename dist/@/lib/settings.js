// Repo settings: branch protection lists and the mirror leak-check result.

// "main, release/*\nstaging" -> ["main", "release/*", "staging"]: commas or whitespace, no
// empties, no duplicates, order kept.
export function parseList(text) {
  return [...new Set(String(text || "").split(/[\s,]+/).filter(Boolean))];
}

export const showList = (list) => (list || []).join(", ");

// anvil git.rs mirror_push refuses with "mirror push refused — potential secret leak detected: a; b".
// Returns the hits, or null when the error isn't a leak refusal.
const LEAK = /potential secret leak detected:\s*(.*)$/s;

export function leakHits(message) {
  const m = LEAK.exec(String(message || ""));
  if (!m) return null;
  return m[1].split(/;\s*/).map((s) => s.trim()).filter(Boolean);
}
