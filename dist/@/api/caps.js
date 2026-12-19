// What the connected Anvil can do. Features missing from the server are hidden from the UI.
// Anvil has no feature list yet, so "browse" (branches, tree, blob, commits, commit, compare) is
// detected by asking a listed repo for its branches (see probeBrowse).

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
  if (await probeBrowse(api, repos || [])) features.push("browse");
  return createCaps(features);
}

// Any HTTP answer from /branches other than 404 means the route exists (a 500 is still the route).
// A 404 is either an unknown route or a missing repo, so the same repo's /prs (always served)
// tells them apart: found there means no browse; missing there too means try the next repo.
// No answer at all (status 0) proves nothing, so browse stays hidden.
const PROBES = 3;

async function probeBrowse(api, repos) {
  for (const repo of repos.slice(0, PROBES)) {
    try {
      return Array.isArray(await api.branches(repo.name));
    } catch (err) {
      const status = err?.status;
      if (!status) return false;
      if (status !== 404) return true;
    }
    try {
      await api.prs(repo.name, true);
      return false;
    } catch {
      // repo gone too: inconclusive, try the next one
    }
  }
  return false;
}
