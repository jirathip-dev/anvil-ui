// Issue list "/{repo}/issues".

import { html } from "../lib/html.js";
import { href } from "../lib/route.js";
import { ago } from "../lib/fmt.js";
import { gate, filterInput, matches, stateTag, labels, empty } from "./parts.js";
import { openBar } from "./prs.js";

export function render(ctx) {
  const { repo, all } = ctx.route.params;
  const issues = ctx.data(`issues:${repo}:${!all}`, (api, signal) => api.issues(repo, !all, { signal }));
  const head = html`<div class="bar">${openBar(all, href.issues(repo), href.issues(repo, true))}<span class="grow"></span><a class="btn" href="${href.issueNew(
    repo,
  )}">new</a></div>`;
  const g = gate(issues);
  if (g) return { title: `${repo} issues`, body: html`${head}${g}` };
  const q = ctx.ui.q ?? ctx.route.params.q ?? "";
  const rows = issues.data.map((it) => {
    const text = `#${it.number} ${it.title} ${it.labels.join(" ")}`;
    return html`<a class="row" data-row data-text="${text}" href="${href.issue(repo, it.number)}"${matches(text, q) ? "" : html` hidden`}><span class="main"><span class="rt"><span class="m">#${it.number}</span> ${it.title} ${labels(
      it.labels,
    )}</span><span class="rs">opened ${ago(it.created_at, ctx.now)} · updated ${ago(it.updated_at, ctx.now)}</span></span>${stateTag(it.state)}</a>`;
  });
  return {
    title: `${repo} issues`,
    body: html`${head}${issues.data.length ? html`${filterInput("f filter issues", q)}${rows}` : empty(all ? "no issues" : "no open issues")}`,
  };
}
