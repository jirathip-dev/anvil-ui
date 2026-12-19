// Live feed of forge events (GET /events).

import { html, EMPTY } from "../lib/html.js";
import { href } from "../lib/route.js";
import { ago, shortSha } from "../lib/fmt.js";
import { classify } from "../lib/checks.js";
import { gate } from "./parts.js";

const CLS = { ok: "ok", warn: "wa", bad: "ba", other: "m" };

// Link target and one-line detail for an event, from its kind and data.
export function describe(ev) {
  const d = ev.data && typeof ev.data === "object" ? ev.data : {};
  const n = Number.isInteger(d.number) ? d.number : null;
  switch (ev.kind) {
    case "issue.opened":
      return { to: n && href.issue(ev.repo, n), text: html`#${n} ${d.title ?? ""}` };
    case "issue.updated":
      return { to: n && href.issue(ev.repo, n), text: html`#${n} ${d.state ?? ""}` };
    case "issue.commented":
      return { to: n && href.issue(ev.repo, n), text: html`#${n}` };
    case "pr.opened":
      return { to: n && href.pr(ev.repo, n), text: html`#${n} ${d.head ?? ""} → ${d.base ?? ""}` };
    case "pr.synchronize":
      return { to: n && href.pr(ev.repo, n), text: html`#${n} <span class="sha">${shortSha(d.sha ?? d.head_sha)}</span>` };
    case "pr.merged":
      return { to: n && href.pr(ev.repo, n), text: html`#${n} into ${d.base ?? ""}` };
    case "check.updated":
      return { to: null, text: html`${d.name ?? ""} <span class="${CLS[classify(d.state)]}">${d.state ?? ""}</span> <span class="sha">${shortSha(d.sha)}</span>` };
    case "repo.mirrored":
      return { to: null, text: html`${d.branch ?? ""} → ${d.remote ?? ""}` };
    default:
      return { to: null, text: EMPTY };
  }
}

export function eventRow(ev, now, showRepo = true) {
  const { to, text } = describe(ev);
  const inner = html`<span class="main"><span class="rt">${showRepo ? html`<b>${ev.repo}</b> ` : EMPTY}${ev.kind} ${text}</span><span class="rs">${ev.actor}</span></span><span class="rv">${ago(ev.ts, now)}</span>`;
  return to ? html`<a class="row" data-row href="${to}">${inner}</a>` : html`<div class="row" data-row tabindex="-1">${inner}</div>`;
}

export function render(ctx) {
  const events = ctx.data("events::100", (api, signal) => api.events("", 100, { signal }));
  const g = gate(events, "no events");
  if (g) return { title: "events", body: g };
  return { title: "events", body: html`${events.data.map((ev) => eventRow(ev, ctx.now))}` };
}
