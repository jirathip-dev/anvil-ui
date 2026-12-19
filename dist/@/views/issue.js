// Issue detail "/{repo}/issues/{n}": body, comment thread, composer, edit, close/reopen.

import { html, EMPTY } from "../lib/html.js";
import { md } from "../lib/md.js";
import { ago } from "../lib/fmt.js";
import { gate, stateTag, labels, btn, composer, errLine } from "./parts.js";

export const draftKeys = (repo, n) => ({ comment: `c:${repo}#${n}`, title: `et:${repo}#${n}`, body: `eb:${repo}#${n}`, labels: `el:${repo}#${n}` });

export const parseLabels = (s) => [...new Set(String(s || "").split(",").map((x) => x.trim()).filter(Boolean))];

function editForm(ctx, it, keys) {
  const busy = ctx.ui.busy === "issue-save";
  return html`<div class="edit">
<input class="filter" type="text" data-draft="${keys.title}" data-key="et" value="${ctx.drafts.get(keys.title)}" aria-label="title">
${composer({ key: keys.body, text: ctx.drafts.get(keys.body), mode: ctx.ui.mdMode?.[keys.body], mdctx: { repo: it.repo }, placeholder: "description", buttons: EMPTY })}
<input class="filter" type="text" data-draft="${keys.labels}" data-key="el" value="${ctx.drafts.get(keys.labels)}" placeholder="labels, comma separated" aria-label="labels" autocapitalize="off">
${ctx.ui.err?.act === "issue-save" ? errLine(ctx.ui.err) : EMPTY}
<div class="acts">${busy ? html`<span class="m">…</span>` : EMPTY}${btn("cancel", "issue-cancel")}${btn("save", "issue-save", {
    "data-repo": it.repo,
    "data-n": it.number,
    disabled: busy,
  })}</div></div>`;
}

export function render(ctx) {
  const { repo, n } = ctx.route.params;
  const issue = ctx.data(`issue:${repo}:${n}`, (api, signal) => api.issue(repo, n, { signal }));
  const g = gate(issue);
  if (g) return { title: `${repo} #${n}`, body: g };
  const it = issue.data;
  const cs = ctx.data(`comments:${repo}:${n}`, (api, signal) => api.comments(repo, n, { signal }));
  const mdctx = { repo, commits: ctx.caps.has("browse") };
  const keys = draftKeys(repo, n);
  const open = it.state === "open";
  const head = html`<h1 class="title">${it.title} <span class="m">#${it.number}</span></h1>
<div class="meta">${stateTag(it.state)}${labels(it.labels)}<span>opened ${ago(it.created_at, ctx.now)}</span>${
    it.closed_at ? html`<span>closed ${ago(it.closed_at, ctx.now)}</span>` : EMPTY
  }</div>`;
  if (ctx.ui.editing) return { title: `${it.title} · ${repo} #${n}`, body: html`${head}${editForm(ctx, it, keys)}` };
  const stateAct = { "data-repo": repo, "data-n": n, "data-val": open ? "closed" : "open", disabled: Boolean(ctx.ui.busy) };
  const thread = cs.has
    ? cs.data.map(
        (c) => html`<div class="cm"><div class="who"><b>${c.author}</b> · ${ago(c.created_at, ctx.now)}</div><div class="md">${md(c.body, mdctx)}</div></div>`,
      )
    : gate(cs);
  const text = ctx.drafts.get(keys.comment);
  const busy = ctx.ui.busy === "comment" || ctx.ui.busy === "issue-state";
  const box = composer({
    key: keys.comment,
    text,
    mode: ctx.ui.mdMode?.[keys.comment],
    mdctx,
    placeholder: "comment  (⌘↵ to send)",
    busy,
    err: ctx.ui.err?.act === "comment" || ctx.ui.err?.act === "issue-state" ? ctx.ui.err : null,
    buttons: html`${btn(open ? "close with comment" : "reopen with comment", "comment", {
      "data-repo": repo,
      "data-n": n,
      "data-dk": keys.comment,
      "data-state": open ? "closed" : "open",
      disabled: busy,
    })}${btn("comment", "comment", { "data-repo": repo, "data-n": n, "data-dk": keys.comment, "data-submit": true, disabled: busy })}`,
  });
  return {
    title: `${it.title} · ${repo} #${n}`,
    body: html`${head}<div class="bar"><span class="grow"></span>${btn("edit", "issue-edit", { "data-repo": repo, "data-n": n })}${btn(
      open ? "close" : "reopen",
      "issue-state",
      stateAct,
    )}</div>
<div class="md">${it.body.trim() ? md(it.body, mdctx) : html`<p class="m">no description</p>`}</div>
${thread}
${box}`,
  };
}
