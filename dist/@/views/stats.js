// Code stats: the language strip on repo pages and "/{repo}/stats[/{ref}]".
// Data is anvil's GET /repos/{repo}/stats/{ref}, shown only when caps.has("stats").

import { html, EMPTY } from "../lib/html.js";
import { href } from "../lib/route.js";
import { count, shortSha } from "../lib/fmt.js";
import { summary } from "../lib/checks.js";
import { normalize, segments, pct } from "../lib/stats.js";
import { refPicker } from "./code.js";
import { gate, empty } from "./parts.js";

const load = (ctx, repo, ref) => ctx.data(`stats:${repo}:${ref}`, (api, signal) => api.stats(repo, ref, { signal }));

// Proportional bar. SVG attributes, not style=, so the CSP stays default-src 'self'.
export function bar(segs, label) {
  return html`<svg class="sb" viewBox="0 0 100 1" preserveAspectRatio="none" role="img" aria-label="${label}: ${segs.map((s) => s.label).join(", ")}">${segs.map(
    (s) => html`<rect class="k-${s.cls}" x="${s.x}" width="${s.w}" height="1"><title>${s.label}</title></rect>`,
  )}</svg>`;
}

const dot = (cls) => html`<i class="sd k-${cls}"></i>`;

const prodTest = (split) => (split.testPct === null ? "" : `prod ${pct(100 - split.testPct)} / test ${pct(split.testPct)}`);

// Thin language bar under the tabs of every repo page but stats itself. Nothing while loading
// or when the repo has no stats, so pages never wait on it.
export function strip(ctx) {
  const { view, params } = ctx.route;
  const repo = params.repo;
  if (!repo || view === "stats" || !ctx.caps.has("stats")) return EMPTY;
  const ref = (ctx.repos || []).find((r) => r.name === repo)?.default_branch;
  if (!ref) return EMPTY;
  const e = load(ctx, repo, ref);
  if (!e.has) return EMPTY;
  const s = normalize(e.data);
  if (!s.languages.length) return EMPTY;
  const top = s.languages.slice(0, 3).map((l) => html`<span>${dot(l.cls)}${l.name} ${pct(l.pct)}</span>`);
  const chip = prodTest(s.split);
  return html`<a class="strip" href="${href.stats(repo)}">${bar(segments(s.languages), "languages")}<span class="sl">${top}<span class="grow"></span>${
    chip ? html`<span class="tag">${chip}</span>` : EMPTY
  }</span></a>`;
}

const num = (v) => (v === null ? "—" : Number.isInteger(v) ? count(v) : v.toFixed(2));
const ratio = (v) => (v === null ? "—" : v.toFixed(2));

const card = (label, value, cls = "") => html`<div class="card q"><div class="m small">${label}</div><b class="${cls}">${value}</b></div>`;

function checksCard(ctx, repo, sha) {
  if (!sha) return card("checks", "—");
  const e = ctx.data(`checks:${repo}:${sha}`, (api, signal) => api.checks(repo, sha, { signal }));
  if (!e.has) return card("checks", e.error ? "—" : "…");
  const s = summary(e.data);
  const [text, cls] = !s.total ? ["none", "m"] : s.bad ? [`failing ${s.bad}/${s.total}`, "ba"] : s.warn ? [`pending ${s.warn}/${s.total}`, "wa"] : [`passing ${s.ok}/${s.total}`, "ok"];
  return card(html`checks <span class="sha">${shortSha(sha)}</span>`, text, cls);
}

const sec = (title) => html`<h2 class="day">${title}</h2>`;

function fileRows(ctx, repo, ref, rows, side) {
  if (!rows.length) return empty("none");
  const blob = ctx.caps.has("browse");
  return rows.map((f) => {
    const { rs, rv } = side(f);
    const inner = html`<span class="main"><span class="rt">${f.path}</span>${rs}</span><span class="rv">${rv}</span>`;
    return blob ? html`<a class="row" data-row href="${href.blob(repo, ref, f.path)}">${inner}</a>` : html`<div class="row" data-row tabindex="-1">${inner}</div>`;
  });
}

const largestSide = (f) => ({
  rs: html`<span class="rs">${f.language || "—"}${f.prod !== null && f.test !== null ? ` · prod ${count(f.prod)} · test ${count(f.test)}` : ""}</span>`,
  rv: `${count(f.loc)} loc`,
});
const hotSide = (f) => ({ rs: EMPTY, rv: `${count(f.changes)} ${f.changes === 1 ? "commit" : "commits"}` });

export function render(ctx) {
  const { repo } = ctx.route.params;
  const title = `${repo} stats`;
  if (!ctx.caps.has("stats")) return { title, body: empty("stats not available on this server") };
  const info = (ctx.repos || []).find((r) => r.name === repo);
  const ref = ctx.route.params.ref || info?.default_branch;
  if (!ref) return { title, body: ctx.reposEntry?.has ? empty("no such repo") : gate(ctx.reposEntry) };
  const e = load(ctx, repo, ref);
  const g = gate(e);
  if (g) return { title, body: g };
  const s = normalize(e.data);
  const sp = s.split;
  const q = s.quality;
  const langTable = s.languages.length
    ? html`<table class="st"><tr><th>language</th><th>%</th><th>loc</th><th>files</th></tr>${s.languages.map(
        (l) => html`<tr><td>${dot(l.cls)}${l.name}</td><td>${pct(l.pct)}</td><td>${count(l.loc)}</td><td>${count(l.files)}</td></tr>`,
      )}</table>`
    : empty("no source files");
  const parts = sp.parts.filter((p) => p.loc > 0);
  const body = html`<div class="bar">${refPicker(ref, info, (b) => href.stats(repo, b))}${
    s.commit ? html`<span class="sha small">${shortSha(s.commit)}</span>` : EMPTY
  }<span class="grow"></span>${ctx.caps.has("browse") ? html`<a class="btn" href="${href.tree(repo, ref)}">code</a>` : EMPTY}</div>
${sec("languages")}${s.languages.length ? bar(segments(s.languages), "languages") : EMPTY}${langTable}
${sec(html`lines <span class="fg">${count(sp.total)}</span>`)}${parts.length ? bar(segments(parts), "lines") : EMPTY}<div class="sl">${sp.parts.map(
    (p) => html`<span>${dot(p.cls)}${p.name} ${count(p.loc)} <span class="m">${pct(p.pct)}</span></span>`,
  )}<span class="grow"></span>${sp.testPct === null ? EMPTY : html`<span class="tag ok">test ${pct(sp.testPct)} of code</span>`}</div>
${sec("quality")}<div class="qc">${card("duplication ceiling", num(q.duplication))}${card("test ratio ceiling", ratio(q.testRatio))}${card(
    "complexity baseline",
    num(q.complexity),
  )}${card("dead-code baseline", num(q.deadCode))}${checksCard(ctx, repo, s.commit)}</div>
${sec("largest files")}${fileRows(ctx, repo, ref, s.largest, largestSide)}
${sec("hotspots · 14d")}${fileRows(ctx, repo, ref, s.hotspots, hotSide)}`;
  return { title, body };
}
