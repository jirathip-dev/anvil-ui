// PR list "/{repo}/pulls".

import { html, EMPTY } from "../lib/html.js";
import { href } from "../lib/route.js";
import { ago } from "../lib/fmt.js";
import { summary } from "../lib/checks.js";
import { gate, filterInput, matches, stateTag, labels, empty } from "./parts.js";

export const checkDots = (s) =>
  s.total
    ? html`<span class="dots" title="${s.ok} pass, ${s.warn} pending, ${s.bad} fail">${s.ok ? html`<span class="ok">${"●".repeat(s.ok)}</span>` : EMPTY}${
        s.warn ? html`<span class="wa">${"○".repeat(s.warn)}</span>` : EMPTY
      }${s.bad ? html`<span class="ba">${"✕".repeat(s.bad)}</span>` : EMPTY}${s.other ? html`<span class="m">${"·".repeat(s.other)}</span>` : EMPTY}</span>`
    : EMPTY;

export const openBar = (all, openUrl, allUrl) =>
  html`<a class="btn${all ? "" : " on"}" href="${openUrl}">open</a><a class="btn${all ? " on" : ""}" href="${allUrl}">all</a>`;

export function render(ctx) {
  const { repo, all } = ctx.route.params;
  const prs = ctx.data(`prs:${repo}:${!all}`, (api, signal) => api.prs(repo, !all, { signal }));
  const head = html`<div class="bar">${openBar(all, href.prs(repo), href.prs(repo, true))}</div>`;
  const g = gate(prs);
  if (g) return { title: `${repo} prs`, body: html`${head}${g}` };
  const q = ctx.ui.q || "";
  const rows = prs.data.map((pr, i) => {
    // Checks only for the first open PRs on screen, to keep requests bounded.
    const checks =
      pr.state === "open" && i < 30 ? ctx.data(`checks:${repo}:${pr.head_sha}`, (api, signal) => api.checks(repo, pr.head_sha, { signal })) : null;
    const text = `#${pr.number} ${pr.title} ${pr.labels.join(" ")} ${pr.head_branch}`;
    return html`<a class="row" data-row data-text="${text}" href="${href.pr(repo, pr.number)}"${matches(text, q) ? "" : html` hidden`}><span class="main"><span class="rt"><span class="m">#${pr.number}</span> ${pr.title} ${labels(
      pr.labels,
    )}</span><span class="rs"><span class="sha">${pr.head_branch}</span> → <span class="sha">${pr.base_branch}</span> · ${ago(pr.updated_at, ctx.now)} ${
      checks?.has ? checkDots(summary(checks.data)) : EMPTY
    }</span></span>${stateTag(pr.state)}</a>`;
  });
  return {
    title: `${repo} prs`,
    body: html`${head}${prs.data.length ? html`${filterInput("/ filter prs", q)}${rows}` : empty(all ? "no prs" : "no open prs")}`,
  };
}
