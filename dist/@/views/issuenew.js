// New issue "/{repo}/issues/new".

import { html, EMPTY } from "../lib/html.js";
import { btn, composer, errLine } from "./parts.js";

export const newKeys = (repo) => ({ title: `nt:${repo}`, body: `nb:${repo}`, labels: `nl:${repo}` });

export function render(ctx) {
  const { repo } = ctx.route.params;
  const k = newKeys(repo);
  const busy = ctx.ui.busy === "issue-create";
  return {
    title: `new issue · ${repo}`,
    body: html`<h1 class="title">new issue</h1>
<input class="filter" type="text" data-draft="${k.title}" data-key="nt" value="${ctx.drafts.get(k.title)}" placeholder="title" aria-label="title">
${composer({ key: k.body, text: ctx.drafts.get(k.body), mode: ctx.ui.mdMode?.[k.body], mdctx: { repo }, placeholder: "description (markdown)", buttons: EMPTY })}
<input class="filter" type="text" data-draft="${k.labels}" data-key="nl" value="${ctx.drafts.get(k.labels)}" placeholder="labels, comma separated" aria-label="labels" autocapitalize="off">
${ctx.ui.err?.act === "issue-create" ? errLine(ctx.ui.err) : EMPTY}
<div class="acts">${busy ? html`<span class="m">…</span>` : EMPTY}${btn("create", "issue-create", { "data-repo": repo, disabled: busy, "data-submit": true })}</div>`,
  };
}
