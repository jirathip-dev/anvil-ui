// Code & file search: the `/` / ⌘K modal (searchSheet) and the results page
// "/{repo}/search?q=" or "/?view=search&q=" (render). Both read the same cached search.

import { html, EMPTY } from "../lib/html.js";
import { href } from "../lib/route.js";
import { normalize, byFile, segments } from "../lib/search.js";
import { count } from "../lib/fmt.js";
import { empty, errLine, loading, cachedDefaultBranch } from "./parts.js";
import { unavailable } from "./code.js";

// How much the modal shows before "all results".
export const SHEET_FILES = 8;
export const SHEET_LINES = 20;

const marked = (text, q) => segments(text, q).map(([s, hit]) => (hit ? html`<mark>${s}</mark>` : s));

export function searchKey(repo, q) {
  return `search:${repo || ""}:${String(q).trim()}`;
}

// The cache entry for a search, or null for an empty query.
function lookup(ctx, repo, q) {
  const needle = String(q || "").trim();
  if (!needle) return null;
  return ctx.data(searchKey(repo, needle), (api, signal) => api.search(repo || "", needle, { signal }));
}

const refOf = (ctx) => {
  const seen = new Map();
  return (r) => {
    if (!seen.has(r)) seen.set(r, cachedDefaultBranch(ctx, r));
    return seen.get(r);
  };
};

// Rows for one search. limit: {files, lines} or null for everything. A 404 means this Anvil has
// no search route.
function results(ctx, repo, q, limit) {
  const entry = lookup(ctx, repo, q);
  if (!entry) return { body: EMPTY, total: 0, shown: 0 };
  if (!entry.has) {
    const e = entry.error;
    const body = !e ? loading() : e.status === 404 ? empty("search not available on this server") : errLine(e);
    return { body, total: 0, shown: 0 };
  }
  const needle = String(q).trim();
  const { files, matches } = normalize(entry.data, { repo: repo || null, refOf: refOf(ctx) });
  const total = files.length + matches.length;
  if (!total) return { body: empty("no matches"), total, shown: 0 };
  const where = (it) => (repo ? EMPTY : html`<span class="m">${it.repo} / </span>`);
  const fileRows = (limit ? files.slice(0, limit.files) : files).map(
    (f) => html`<a class="row hit" data-row data-hit href="${href.blob(f.repo, f.ref, f.path)}"><span class="main">${where(f)}${marked(f.path, needle)}</span></a>`,
  );
  let budget = limit ? limit.lines : Infinity;
  const groups = [];
  for (const g of byFile(matches)) {
    if (budget <= 0) break;
    const lines = g.lines.slice(0, budget);
    budget -= lines.length;
    groups.push(
      html`<div class="hitfile">${where(g)}${g.path}</div>${lines.map(
        (l) =>
          html`<a class="row hit line" data-row data-hit href="${`${href.blob(g.repo, g.ref, g.path)}#L${l.line}`}"><span class="ln">${l.line}</span><code class="main">${marked(
            l.text,
            needle,
          )}</code></a>`,
      )}`,
    );
  }
  const shown = fileRows.length + (limit ? Math.min(matches.length, limit.lines) : matches.length);
  const body = html`${fileRows.length ? html`<h3 class="hits">files</h3>${fileRows}` : EMPTY}${groups.length ? html`<h3 class="hits">code</h3>${groups}` : EMPTY}`;
  return { body, total, shown };
}

const input = (mode, value, scope) =>
  html`<input class="filter" type="search" data-search="${mode}" data-key="search-${mode}" value="${value}" placeholder="${`search ${scope}`}" aria-label="${`search ${scope}`}" autocomplete="off" autocapitalize="off" autocorrect="off" spellcheck="false">`;

const scopeOf = (repo) => repo || "all repos";

// Modal content. ctx.ui.search: {text (input value), q (debounced query)}.
export function searchSheet(ctx) {
  const repo = ctx.route.params.repo || "";
  const { text = "", q = "" } = ctx.ui.search || {};
  const r = results(ctx, repo, q, { files: SHEET_FILES, lines: SHEET_LINES });
  const more =
    r.total > 0
      ? html`<a class="row more" data-row data-hit href="${href.search(repo, q.trim())}"><span class="main m">${
          r.shown < r.total ? `all ${count(r.total)} results` : "results page"
        }</span><span class="rv m">↵</span></a>`
      : EMPTY;
  return html`${input("sheet", text, scopeOf(repo))}<div class="hits-list">${r.body}${more}</div>`;
}

export function render(ctx) {
  if (!ctx.caps.has("browse")) return unavailable("search");
  const { repo, q = "" } = ctx.route.params;
  const r = results(ctx, repo, q, null);
  const needle = q.trim();
  return {
    title: needle ? `search: ${needle}` : "search",
    body: html`<div class="bar">${input("page", q, scopeOf(repo))}</div>${needle && r.total ? html`<div class="m small">${count(r.total)} results</div>` : EMPTY}${r.body}`,
  };
}
