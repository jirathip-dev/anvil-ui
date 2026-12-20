// Route table. match() is pure; href.* are the only way views build in-app links.

const REPO = /^[A-Za-z0-9_-][A-Za-z0-9._-]{0,99}$/;
// Anvil owns these top-level paths, so a repo with one of these names has no UI URL.
const RESERVED = new Set(["api", "git", "mcp", "@"]);
const NUM = /^[1-9][0-9]{0,15}$/;
const PR_TABS = new Set(["conversation", "files", "checks"]);

export const validRepo = (r) => REPO.test(r) && !r.includes("..") && !RESERVED.has(r);

function decode(seg) {
  try {
    return decodeURIComponent(seg);
  } catch {
    return null;
  }
}

const NOT_FOUND = Object.freeze({ view: "notfound", params: {} });

// pathname: "/anvil/pulls/3/files"; search: "?state=all" or URLSearchParams.
export function match(pathname, search = "") {
  const q = search instanceof URLSearchParams ? search : new URLSearchParams(search);
  const segs = String(pathname).split("/").filter(Boolean).map(decode);
  if (segs.includes(null)) return NOT_FOUND;
  if (segs.length === 0) {
    const v = q.get("view");
    if (v === "search") return { view: "search", params: { q: q.get("q") || "" } };
    return { view: v === "events" ? "events" : "repos", params: {} };
  }
  const [repo, section, ...rest] = segs;
  if (!validRepo(repo)) return NOT_FOUND;
  const all = q.get("state") === "all";
  const p = (view, extra = {}) => ({ view, params: { repo, ...extra } });
  switch (section) {
    case undefined:
      return p("repo");
    case "pulls":
      if (rest.length === 0) return p("prs", { all });
      if (!NUM.test(rest[0]) || rest.length > 2) return NOT_FOUND;
      if (rest.length === 2 && !PR_TABS.has(rest[1])) return NOT_FOUND;
      return p("pr", { n: Number(rest[0]), tab: rest[1] || "conversation" });
    case "issues":
      if (rest.length === 0) return p("issues", { all, q: q.get("q") || "" });
      if (rest.length === 1 && rest[0] === "new") return p("issuenew");
      if (rest.length === 1 && NUM.test(rest[0])) return p("issue", { n: Number(rest[0]) });
      return NOT_FOUND;
    case "branches":
      return rest.length ? NOT_FOUND : p("branches");
    case "stats":
      return p("stats", { ref: rest.join("/") });
    case "settings":
      return rest.length ? NOT_FOUND : p("settings");
    case "search":
      return rest.length ? NOT_FOUND : p("search", { q: q.get("q") || "" });
    case "tree":
      return p("tree", { rest: rest.join("/") });
    case "blob":
      return rest.length >= 2 ? p("blob", { rest: rest.join("/") }) : NOT_FOUND;
    case "commits":
      return p("commits", { ref: rest.join("/"), skip: Math.max(0, Number.parseInt(q.get("skip"), 10) || 0) });
    case "commit":
      return rest.length === 1 && /^[0-9a-f]{4,64}$/i.test(rest[0]) ? p("commit", { sha: rest[0] }) : NOT_FOUND;
    case "compare": {
      const spec = rest.join("/");
      const m = /^(.+?)(\.\.\.?)(.+)$/.exec(spec);
      return m ? p("compare", { spec, base: m[1], head: m[3], threeDot: m[2] === "..." }) : NOT_FOUND;
    }
    default:
      return NOT_FOUND;
  }
}

// "#frag" -> element id, or null when the fragment isn't valid percent-encoding.
export function hashId(hash) {
  try {
    return decodeURIComponent(String(hash).replace(/^#/, "")) || null;
  } catch {
    return null;
  }
}

// Encode each "/"-separated part, keeping the separators (refs and paths may contain "/").
export const encPath = (s) =>
  String(s ?? "")
    .split("/")
    .filter(Boolean)
    .map(encodeURIComponent)
    .join("/");

const e = encodeURIComponent;
const tail = (...parts) => parts.map(encPath).filter(Boolean).join("/");

export const href = {
  repos: () => "/",
  events: () => "/?view=events",
  repo: (r) => `/${e(r)}`,
  prs: (r, all = false) => `/${e(r)}/pulls${all ? "?state=all" : ""}`,
  pr: (r, n, tab = "conversation") => `/${e(r)}/pulls/${n}${tab === "conversation" ? "" : `/${tab}`}`,
  issues: (r, all = false, q = "") => {
    const s = new URLSearchParams();
    if (all) s.set("state", "all");
    if (q) s.set("q", q);
    const qs = s.toString();
    return `/${e(r)}/issues${qs ? `?${qs}` : ""}`;
  },
  issue: (r, n) => `/${e(r)}/issues/${n}`,
  issueNew: (r) => `/${e(r)}/issues/new`,
  branches: (r) => `/${e(r)}/branches`,
  // Code search in one repo, or across all repos when r is empty.
  search: (r, q = "") => {
    const qs = q ? `q=${e(q)}` : "";
    return r ? `/${e(r)}/search${qs ? `?${qs}` : ""}` : `/?view=search${qs ? `&${qs}` : ""}`;
  },
  tree: (r, ref = "", path = "") => {
    const t = tail(ref, path);
    return `/${e(r)}/tree${t ? `/${t}` : ""}`;
  },
  blob: (r, ref, path) => `/${e(r)}/blob/${tail(ref, path)}`,
  commits: (r, ref = "", skip = 0) => {
    const t = encPath(ref);
    return `/${e(r)}/commits${t ? `/${t}` : ""}${skip > 0 ? `?skip=${skip}` : ""}`;
  },
  commit: (r, sha) => `/${e(r)}/commit/${e(sha)}`,
  compare: (r, base, head, threeDot = true) => `/${e(r)}/compare/${encPath(base)}${threeDot ? "..." : ".."}${encPath(head)}`,
  stats: (r, ref = "") => {
    const t = encPath(ref);
    return `/${e(r)}/stats${t ? `/${t}` : ""}`;
  },
  settings: (r) => `/${e(r)}/settings`,
};

// Which bottom-bar tab a view belongs to.
export const SECTION = {
  repos: "repos",
  events: "events",
  prs: "prs",
  pr: "prs",
  issues: "issues",
  issue: "issues",
  issuenew: "issues",
  branches: "branches",
  tree: "code",
  blob: "code",
  commits: "commits",
  commit: "commits",
  compare: "branches",
  stats: "stats",
  settings: "settings",
  search: "code",
};

// Views whose first render depends on capability probing (browse / protection / stats)
// or redirecting /{repo}. Direct code links with explicit refs/targets (tree/ref, blob,
// commits/ref, commit, compare) and core views (pr, prs, issue, issues, repos, events, etc.)
// can render and fire their API requests immediately on boot in parallel with detect().
export const CAPS_VIEWS = new Set(["repo", "tree", "commits", "branches", "search", "settings", "stats"]);
export function needsCaps(route) {
  if (!route) return false;
  if (typeof route === "string") return CAPS_VIEWS.has(route);
  const { view, params = {} } = route;
  if (view === "tree") return !params.rest;
  if (view === "commits") return !params.ref;
  return CAPS_VIEWS.has(view);
}
