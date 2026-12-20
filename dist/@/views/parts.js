// Small shared pieces of markup.

import { html, EMPTY } from "../lib/html.js";
import { md } from "../lib/md.js";

export const tag = (cls, text) => html`<span class="tag ${cls}">${text}</span>`;

export function stateTag(state) {
  const cls = state === "open" ? "open" : state === "merged" ? "merged" : "";
  return tag(cls, state);
}

export const labels = (ls) => (ls || []).map((l) => html`<span class="lbl">${l}</span>`);

export const empty = (text) => html`<div class="empty">${text}</div>`;

export const errLine = (err) => html`<div class="err" role="alert">${err?.message || String(err)}</div>`;

export const loading = () => html`<div class="empty" aria-busy="true">…</div>`;

export const btn = (label, act, attrs = {}) => {
  const extra = Object.entries(attrs)
    .filter(([, v]) => v !== undefined && v !== null && v !== false)
    .map(([k, v]) => (v === true ? html` ${k}` : html` ${k}="${v}"`));
  return html`<button type="button" data-act="${act}"${extra}>${label}</button>`;
};

// Shows loading / error / empty for a cache entry; returns null when the data is ready.
export function gate(entry, emptyText) {
  if (!entry.has) return entry.error ? errLine(entry.error) : loading();
  if (emptyText && Array.isArray(entry.data) && entry.data.length === 0) return empty(emptyText);
  return null;
}

// Rows are filtered in place by app.js on input; this is the same rule for the first render.
export const matches = (text, q) => !q || String(text).toLowerCase().includes(String(q).toLowerCase().trim());

export const filterInput = (placeholder, q) =>
  html`<div class="bar"><input class="filter" type="search" data-filter data-key="filter" placeholder="${placeholder}" value="${q || ""}" aria-label="${placeholder}" autocomplete="off" autocapitalize="off" spellcheck="false"></div>`;

// Markdown textarea with write/preview. key names the draft; buttons are passed in.
export function composer({ key, text, mode, mdctx, placeholder, buttons, busy, err }) {
  const preview = mode === "preview";
  return html`<div class="composer">
<div class="bar tight">${btn("write", "md-mode", { "data-dk": key, "data-val": "write", class: preview ? "" : "on" })}${btn("preview", "md-mode", {
    "data-dk": key,
    "data-val": "preview",
    class: preview ? "on" : "",
  })}</div>
${preview ? html`<div class="md preview">${text.trim() ? md(text, mdctx) : empty("nothing to preview")}</div>` : html`<textarea data-draft="${key}" data-key="ta:${key}" data-composer placeholder="${placeholder}" aria-label="${placeholder}">\n${text}</textarea>`}
${err ? errLine(err) : EMPTY}<div class="acts">${busy ? html`<span class="m">…</span>` : EMPTY}${buttons}</div>
</div>`;
}

const readRepos = (ctx) => ctx.data("repos", (api, signal) => api.repos({ signal }));
const readBranches = (ctx, repo) => ctx.data(`branches:${repo}`, (api, signal) => api.branches(repo, { signal }));
const defaultBranchName = (list) => (Array.isArray(list) ? list.find((b) => b.default)?.name || "" : "");

// If repos is already cached and contains this repo, register a live cache read on "repos"
// so cache.tick() refreshes it instead of returning stale peeked metadata.
export function cachedRepo(ctx, repo) {
  if (!(ctx.repos || []).some((r) => r.name === repo)) return null;
  const repos = readRepos(ctx);
  return (repos.data || []).find((r) => r.name === repo) || null;
}

// Confirmed default branch for a repo from already-cached repos or branches:{repo}.
// Registers a live cache read on whichever cached entry is present so cache.tick() refreshes it,
// without triggering cold fetches for uncached metadata.
export function cachedDefaultBranch(ctx, repo) {
  const info = cachedRepo(ctx, repo);
  if (info?.default_branch) return info.default_branch;
  if ((!ctx.caps || ctx.caps.has("browse")) && ctx.peek?.(`branches:${repo}`) !== undefined) {
    const br = readBranches(ctx, repo);
    return defaultBranchName(br.data);
  }
  return "";
}

// Resolve a repo's branch list lazily without blocking the caller. Uses cached repos if present
// (registering a live cache read), otherwise reads branches:{repo} when browse is available,
// falling back to /repos when browse is unavailable or /branches fails or is empty.
export function repoBranches(ctx, repo) {
  const info = cachedRepo(ctx, repo);
  if (info?.branches?.length) return info.branches;
  if (ctx.capsReady === false) return null;
  if (ctx.caps.has("browse")) {
    const br = readBranches(ctx, repo);
    if (!br.has && !br.error) return null;
    if (br.has && Array.isArray(br.data) && br.data.length) return br.data.map((b) => b.name);
  }
  const repos = readRepos(ctx);
  const found = (repos.data || []).find((r) => r.name === repo)?.branches;
  return found?.length ? found : null;
}

// Resolve a repo's confirmed default branch lazily without fabricating "main". Uses cached repos
// if present (registering a live cache read), otherwise reads branches:{repo} when browse is
// available, falling back to /repos if browse is unavailable or /branches has no default branch.
export function repoDefaultBranch(ctx, repo) {
  const info = cachedRepo(ctx, repo);
  if (info?.default_branch) return { branch: info.default_branch, loading: false };
  if (ctx.capsReady === false) return { branch: "", loading: true };
  if (ctx.caps.has("browse")) {
    const br = readBranches(ctx, repo);
    if (!br.has && !br.error) return { branch: "", loading: true };
    const found = br.has ? defaultBranchName(br.data) : "";
    if (found) return { branch: found, loading: false };
  }
  const repos = readRepos(ctx);
  if (!repos.has) return { branch: "", loading: !repos.error };
  return { branch: (repos.data || []).find((r) => r.name === repo)?.default_branch || "", loading: false };
}

// Resolve a repo's ref and branch list for code/commits/stats views without eagerly fetching /repos.
// When explicitRef is given, uses it immediately while lazily loading branches for the picker;
// otherwise checks cached repos (registering a live cache read), then branches:{repo} (when browse
// is available), falling back to /repos when browse is unavailable or /branches cannot resolve a default branch.
export function repoRef(ctx, repo, explicitRef) {
  const info = cachedRepo(ctx, repo);
  if (explicitRef) {
    const branches = repoBranches(ctx, repo);
    return { ref: explicitRef, info: branches ? { ...info, branches } : info, gate: null };
  }
  if (info?.default_branch) return { ref: info.default_branch, info, gate: null };
  if (ctx.capsReady === false) return { ref: null, info: null, gate: loading() };
  let branchNames = null;
  let brEmpty = false;
  let brError = null;
  if (ctx.caps.has("browse")) {
    const br = readBranches(ctx, repo);
    if (!br.has && !br.error) return { ref: null, info: null, gate: loading() };
    if (br.has && Array.isArray(br.data)) {
      if (br.data.length) {
        branchNames = br.data.map((b) => b.name);
        const marked = defaultBranchName(br.data);
        if (marked) return { ref: marked, info: { default_branch: marked, branches: branchNames }, gate: null };
      } else {
        brEmpty = true;
      }
    } else if (br.error) {
      brError = br.error;
    }
  }
  const repos = readRepos(ctx);
  const rg = gate(repos);
  if (rg) return { ref: null, info: null, gate: rg };
  const found = (repos.data || []).find((r) => r.name === repo);
  if (!found) return { ref: null, info: null, gate: empty("no such repo") };
  if (!found.default_branch) {
    return { ref: null, info: null, gate: brError ? errLine(brError) : empty(brEmpty ? "no branches" : "no default branch") };
  }
  return { ref: found.default_branch, info: branchNames ? { ...found, branches: branchNames } : found, gate: null };
}
