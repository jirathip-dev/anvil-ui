// One function per Anvil endpoint. Shapes follow anvil crates/core/src/model.rs (and browse.rs for
// branches/tree/blob/commits/commit/compare; stats is anvil issue #12).

import { encPath } from "../lib/route.js";
import { isMergeBody } from "../lib/merge.js";

const e = encodeURIComponent;

export function createAnvil(request, { actor = () => "ui" } = {}) {
  const r = (repo) => `/repos/${e(repo)}`;
  const get = (path, opts) => request("GET", path, undefined, opts);
  return {
    health: (o) => get("/health", o),
    repos: (o) => get("/repos", o),
    // open=false means "not open-only", i.e. all states (anvil db.rs list_issues/list_prs).
    issues: (repo, open, o) => get(`${r(repo)}/issues?open=${open ? "true" : "false"}`, o),
    issue: (repo, n, o) => get(`${r(repo)}/issues/${n}`, o),
    createIssue: (repo, { title, body = "", labels = [] }) =>
      request("POST", `${r(repo)}/issues`, { title, body, labels, actor: actor() }),
    updateIssue: (repo, n, patch) => {
      const body = { actor: actor() };
      for (const k of ["title", "body", "state", "labels"]) if (patch[k] !== undefined) body[k] = patch[k];
      return request("PATCH", `${r(repo)}/issues/${n}`, body);
    },
    comments: (repo, n, o) => get(`${r(repo)}/issues/${n}/comments`, o),
    comment: (repo, n, body) => request("POST", `${r(repo)}/issues/${n}/comments`, { body, author: actor() }),
    prs: (repo, open, o) => get(`${r(repo)}/prs?open=${open ? "true" : "false"}`, o),
    pr: (repo, n, o) => get(`${r(repo)}/prs/${n}`, o),
    createPr: (repo, { head_branch, base_branch, title, body = "" }) =>
      request("POST", `${r(repo)}/prs`, { head_branch, base_branch, title, body, actor: actor() }),
    prDiff: (repo, n, o) => get(`${r(repo)}/prs/${n}/diff`, o),
    // PR comments (anvil #13). An inline one carries { file_path, line, side: "old"|"new" }.
    prComments: (repo, n, o) => get(`${r(repo)}/prs/${n}/comments`, o),
    prComment: (repo, n, { body, file_path, line, side }) =>
      request("POST", `${r(repo)}/prs/${n}/comments`, { body, file_path, line, side, author: actor() }),
    merge: (repo, n, body) => {
      if (!isMergeBody(body)) return Promise.reject(new TypeError("merge body must come from mergeBody()"));
      return request("POST", `${r(repo)}/prs/${n}/merge`, { ...body });
    },
    // Branch protection: patterns that refuse direct pushes, and checks a merge needs passing.
    protection: (repo, o) => get(`${r(repo)}/protection`, o),
    setProtection: (repo, { protected_branches, require_checks }) =>
      request("PATCH", `${r(repo)}/protection`, { protected_branches, require_checks, actor: actor() }),
    // Push one branch to an external remote. The UI never turns the server's leak check off.
    mirror: (repo, { remote_url, branch }) => request("POST", `${r(repo)}/mirror`, { remote_url, branch, leak_check: true, actor: actor() }),
    checks: (repo, sha, o) => get(`${r(repo)}/checks/${e(sha)}`, o),
    events: (repo, limit = 100, o) => {
      const q = new URLSearchParams({ limit: String(limit) });
      if (repo) q.set("repo", repo);
      return get(`/events?${q}`, o);
    },
    // Read-only git browse (anvil PR #6). Only called when caps.has("browse").
    branches: (repo, o) => get(`${r(repo)}/branches`, o),
    tree: (repo, rest, o) => get(`${r(repo)}/tree/${encPath(rest)}`, o),
    blob: (repo, rest, o) => get(`${r(repo)}/blob/${encPath(rest)}`, o),
    commits: (repo, ref, skip = 0, limit = 50, o) => get(`${r(repo)}/commits/${encPath(ref)}?limit=${limit}&skip=${skip}`, o),
    commit: (repo, sha, o) => get(`${r(repo)}/commit/${e(sha)}`, o),
    // Code & file search (anvil #13): one repo, or every repo when repo is empty.
    search: (repo, q, o) => get(`${repo ? `${r(repo)}/search` : "/search"}?${new URLSearchParams({ q })}`, o),
    compare: (repo, base, head, threeDot = true, o) =>
      get(`${r(repo)}/compare/${encPath(base)}${threeDot ? "..." : ".."}${encPath(head)}`, o),
    // Code stats (anvil issue #12). Only called when caps.has("stats").
    stats: (repo, ref, o) => get(`${r(repo)}/stats/${encPath(ref)}`, o),
  };
}
