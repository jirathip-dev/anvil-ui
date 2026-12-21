// Branches "/{repo}/branches". Names come from the repo list; with git browse the server also
// gives sha, ahead/behind the default branch and the last commit.

import { html, EMPTY } from "../lib/html.js";
import { href } from "../lib/route.js";
import { ago, shortSha } from "../lib/fmt.js";
import { isProtected } from "../lib/merge.js";
import { gate, tag, empty } from "./parts.js";

const marks = (name, def) => html`${def ? html` ${tag("", "default")}` : EMPTY}${isProtected(name) ? html` <span class="wa" title="protected">⛨</span>` : EMPTY}`;

// Promotion shortcut: what staging has that main doesn't.
export function promoteLink(repo, names) {
  if (!names.includes("staging")) return EMPTY;
  const base = names.includes("main") ? "main" : names.includes("master") ? "master" : null;
  if (!base) return EMPTY;
  return html`<a class="card link" href="${href.compare(repo, base, "staging")}"><span class="sha">${base}</span> ← <span class="sha">staging</span> <span class="m">compare</span></a>`;
}

export function render(ctx) {
  const { repo } = ctx.route.params;
  if (!ctx.caps.has("browse")) {
    const repos = ctx.data("repos", (api, signal) => api.repos({ signal }));
    if (!repos.has) return { title: `${repo} branches`, body: gate(repos) };
    const info = (repos.data || []).find((r) => r.name === repo);
    if (!info) return { title: `${repo} branches`, body: empty("no such repo") };
    return {
      title: `${repo} branches`,
      body: html`${info.branches.map(
        (b) => html`<div class="row" data-row tabindex="-1"><span class="main"><span class="rt"><b>${b}</b>${marks(b, b === info.default_branch)}</span></span></div>`,
      )}`,
    };
  }
  const br = ctx.data(`branches:${repo}`, (api, signal) => api.branches(repo, { signal }));
  const g = gate(br, "no branches");
  if (g) return { title: `${repo} branches`, body: g };
  const list = [...br.data].sort((a, b) => Number(b.default) - Number(a.default) || b.timestamp - a.timestamp);
  const def = list.find((b) => b.default)?.name;
  const rows = list.map(
    (b) => html`<div class="row"><a class="main" data-row href="${href.tree(repo, b.name)}"><span class="rt"><b>${b.name}</b>${marks(b.name, b.default)}</span><span class="rs"><span class="sha">${shortSha(
      b.sha,
    )}</span> ${b.summary} · ${b.author} · ${ago(b.timestamp, ctx.now)}</span></a>${
      b.default || !def
        ? EMPTY
        : html`<a class="rv ab" href="${href.compare(repo, def, b.name)}" title="ahead / behind ${def}"><span class="ok">↑${b.ahead}</span> <span class="ba">↓${b.behind}</span></a>`
    }<a class="btn" href="${href.commits(repo, b.name)}">log</a></div>`,
  );
  return { title: `${repo} branches`, body: html`${promoteLink(repo, list.map((b) => b.name))}${rows}` };
}
