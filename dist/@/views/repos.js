// Repos dashboard "/": one row per repo, sorted by last activity.

import { html } from "../lib/html.js";
import { href } from "../lib/route.js";
import { ago, plural } from "../lib/fmt.js";
import { gate, filterInput, matches, empty } from "./parts.js";

export function lastActivity(events) {
  const last = new Map();
  for (const ev of events || []) if (!last.has(ev.repo) || last.get(ev.repo) < ev.ts) last.set(ev.repo, ev.ts);
  return last;
}

export function render(ctx) {
  const repos = ctx.data("repos", (api, signal) => api.repos({ signal }));
  const events = ctx.data("events::200", (api, signal) => api.events("", 200, { signal }));
  const g = gate(repos, "no repos");
  if (g) return { title: "repos", body: g };
  const last = lastActivity(events.data);
  const q = ctx.ui.q || "";
  const list = [...repos.data].sort((a, b) => (last.get(b.name) || 0) - (last.get(a.name) || 0) || a.name.localeCompare(b.name));
  const rows = list.map((r) => {
    const t = last.get(r.name);
    return html`<a class="row" data-row data-text="${r.name}" href="${href.repo(r.name)}"${matches(r.name, q) ? "" : html` hidden`}><span class="main"><span class="rt"><b>${r.name}</b> <span class="m">${r.default_branch}</span></span><span class="rs">${plural(
      r.open_prs,
      "pr",
    )} · ${plural(r.open_issues, "issue")}</span></span><span class="rv">${t ? ago(t, ctx.now) : ""}</span></a>`;
  });
  return { title: "repos", body: html`${filterInput("/ filter repos", q)}${rows.length ? rows : empty("no repos")}` };
}
