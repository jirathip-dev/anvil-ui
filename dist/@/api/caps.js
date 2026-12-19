// What the connected Anvil can do. Features missing from the server are hidden from the UI.
// Anvil has no feature list yet, so "browse" (branches, tree, blob, commits, commit, compare) is
// detected by asking for one repo's branches: an unknown route answers 404 with an empty body.

export const BASE = ["repos", "issues", "prs", "checks", "events", "stream"];

export function createCaps(features = BASE) {
  const set = new Set(features);
  return { has: (f) => set.has(f), list: () => [...set] };
}

export async function detect(api, repos) {
  const features = [...BASE];
  try {
    const health = await api.health();
    if (health && Array.isArray(health.features)) return createCaps([...new Set([...BASE, ...health.features.map(String)])]);
  } catch {
    // fall through to probing
  }
  const first = (repos || [])[0];
  if (first) {
    try {
      const b = await api.branches(first.name);
      if (Array.isArray(b)) features.push("browse");
    } catch (err) {
      // Only a 404 (unknown route) means no browse; any other failure is not evidence either way.
      if (!(err && err.status === 404)) features.push("browse");
    }
  }
  return createCaps(features);
}
