// What the connected Anvil can do. Features missing from the server are hidden from the UI.
// Anvil has no feature list yet, so routes are detected by asking a listed repo:
// "browse" (branches, tree, blob, commits, commit, compare) via its branches and "protection"
// (GET/PATCH /protection) at boot, and "stats" via its default branch's stats after boot (computing stats can be slow).

export const BASE = ["repos", "issues", "prs", "checks", "events", "stream"];

// listed: the server said what it has (health.features), so nothing is probed.
export function createCaps(features = BASE, listed = false) {
  const set = new Set(features);
  return { has: (f) => set.has(f), list: () => [...set], listed, with: (f) => createCaps([...set, f], listed) };
}

export async function detect(api, repos) {
  const features = [...BASE];
  try {
    const health = await api.health();
    if (health && Array.isArray(health.features)) return createCaps([...new Set([...BASE, ...health.features.map(String)])], true);
  } catch {
    // fall through to probing
  }
  const isObj = (d) => d !== null && typeof d === "object";
  const [browse, protection] = await Promise.all([
    probe(api, repos || [], (r) => api.branches(r.name), Array.isArray),
    probe(api, repos || [], (r) => api.protection(r.name), isObj),
  ]);
  if (browse) features.push("browse");
  if (protection) features.push("protection");
  return createCaps(features);
}

// True when the stats route exists. A 404 here can also be an empty repo (no default branch
// commit yet), so it moves on to the next repo instead of asking /prs.
export async function detectStats(api, repos, caps) {
  if (caps.listed || caps.has("stats")) return caps.has("stats");
  return probe(api, repos || [], (r) => api.stats(r.name, r.default_branch), (d) => d !== null && typeof d === "object", true);
}

// Any HTTP answer other than 404 means the route exists (a 500 is still the route).
// A 404 is either an unknown route or a missing repo, so the same repo's /prs (always served)
// tells them apart: found there means no such route; missing there too means try the next repo.
// nextOn404 skips that check and just tries the next repo.
// No answer at all (status 0) proves nothing, so the feature stays hidden.
const PROBES = 3;

async function probe(api, repos, call, ok, nextOn404 = false) {
  for (const repo of repos.slice(0, PROBES)) {
    try {
      return ok(await call(repo));
    } catch (err) {
      const status = err?.status;
      if (!status) return false;
      if (status !== 404) return true;
    }
    if (nextOn404) continue;
    try {
      await api.prs(repo.name, true);
      return false;
    } catch {
      // repo gone too: inconclusive, try the next one
    }
  }
  return false;
}
