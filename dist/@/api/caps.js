// What the connected Anvil can do. Features missing from the server are hidden from the UI.
// Anvil has no feature list yet, so routes are detected by asking a listed repo:
// "browse" (branches, tree, blob, commits, commit, compare) via its branches and "protection"
// (GET/PATCH /protection) at boot, and "stats" via its default branch's stats after boot (computing stats can be slow).

export const BASE = ["repos", "issues", "prs", "checks", "events", "stream"];

// listed: the server said what it has (health.features), so nothing is probed.
// absent: features confirmed absent by probing (null means any unlisted feature is treated as absent).
export function createCaps(features = BASE, listed = false, absent = null) {
  const set = new Set(features);
  const missing = absent === null ? null : new Set(absent);
  return {
    has: (f) => set.has(f),
    absent: (f) => !set.has(f) && (listed || missing === null || missing.has(f)),
    list: () => [...set],
    listed,
    with: (f) => createCaps([...set, f], listed, missing === null ? null : [...missing].filter((x) => x !== f)),
  };
}

export async function detect(api, repos, fallback = null) {
  const features = [...BASE];
  try {
    const health = await api.health();
    if (health && Array.isArray(health.features)) return createCaps([...new Set([...BASE, ...health.features.map(String)])], true);
  } catch {
    // fall through to probing
  }
  const list = (typeof repos === "function" ? await repos() : repos) || [];
  const isObj = (d) => d !== null && typeof d === "object";
  let [browse, protection] = await Promise.all([
    probe(api, list, (r) => api.branches(r.name), Array.isArray),
    probe(api, list, (r) => api.protection(r.name), isObj),
  ]);
  if ((browse === null || protection === null) && fallback) {
    const seen = new Set(list.map((r) => r?.name).filter(Boolean));
    let more = [];
    try {
      const loaded = typeof fallback === "function" ? await fallback() : fallback;
      more = (Array.isArray(loaded) ? loaded : []).filter((r) => r && !seen.has(r.name));
    } catch {
      more = [];
    }
    if (more.length) {
      const [b2, p2] = await Promise.all([
        browse === null ? probe(api, more, (r) => api.branches(r.name), Array.isArray) : browse,
        protection === null ? probe(api, more, (r) => api.protection(r.name), isObj) : protection,
      ]);
      browse = b2;
      protection = p2;
    }
  }
  const absent = [];
  if (browse === "yes") features.push("browse");
  else if (browse === "no") absent.push("browse");
  if (protection === "yes") features.push("protection");
  else if (protection === "no") absent.push("protection");
  return createCaps(features, false, absent);
}

// True when the stats route exists. A 404 here can also be an empty repo (no default branch
// commit yet), so it moves on to the next repo instead of asking /prs.
export async function detectStats(api, repos, caps, fallback = null) {
  if (caps.listed || caps.has("stats")) return caps.has("stats");
  const list = (typeof repos === "function" ? await repos() : repos) || [];
  const withDefault = list.filter((r) => r && r.default_branch);
  const isObj = (d) => d !== null && typeof d === "object";
  let res = await probe(api, withDefault, (r) => api.stats(r.name, r.default_branch), isObj, true);
  if (res === null && fallback) {
    const seen = new Set(withDefault.map((r) => `${r.name}\0${r.default_branch}`));
    let more = [];
    try {
      const loaded = typeof fallback === "function" ? await fallback() : fallback;
      more = (Array.isArray(loaded) ? loaded : []).filter(
        (r) => r && r.default_branch && !seen.has(`${r.name}\0${r.default_branch}`),
      );
    } catch {
      more = [];
    }
    if (more.length) res = await probe(api, more, (r) => api.stats(r.name, r.default_branch), isObj, true);
  }
  return res === "yes";
}

// Any HTTP answer other than 404 means the route exists (a 500 is still the route).
// A 404 is either an unknown route or a missing repo, so the same repo's /prs (always served)
// tells them apart: found there means no such route; missing there too means try the next repo.
// nextOn404 skips that check and just tries the next repo.
// No answer at all (status 0) proves nothing, so absence is NOT confirmed.
// Returns "yes" (supported), "no" (confirmed absent), "offline" (unreachable), or null (inconclusive).
const PROBES = 3;

async function probe(api, repos, call, ok, nextOn404 = false) {
  for (const repo of repos.slice(0, PROBES)) {
    try {
      return ok(await call(repo)) ? "yes" : "no";
    } catch (err) {
      const status = err?.status;
      if (!status) return "offline";
      if (status !== 404) return "yes";
    }
    if (nextOn404) continue;
    try {
      await api.prs(repo.name, true);
      return "no";
    } catch (err) {
      if (!err?.status) return "offline";
      // repo gone too: inconclusive, try the next one
    }
  }
  return null;
}
