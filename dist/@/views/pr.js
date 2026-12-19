// PR detail "/{repo}/pulls/{n}[/files|/checks]" and the merge sheet.

import { html, EMPTY } from "../lib/html.js";
import { href } from "../lib/route.js";
import { md } from "../lib/md.js";
import { ago, shortSha, plural } from "../lib/fmt.js";
import { classify, summary, sorted } from "../lib/checks.js";
import { isProtected } from "../lib/merge.js";
import { parseDiff } from "../lib/diff.js";
import { byLine, isInline, draftKey } from "../lib/comments.js";
import { gate, stateTag, labels, btn, errLine, empty, tag, composer } from "./parts.js";
import { renderFiles } from "./diffview.js";
import { checkDots } from "./prs.js";
import { sheet } from "./shell.js";

const parsed = new WeakMap();
// Parse once per response object; the cache hands back the same object until it refetches.
export function filesOf(resp) {
  if (!resp || typeof resp.diff !== "string") return [];
  if (!parsed.has(resp)) parsed.set(resp, parseDiff(resp.diff));
  return parsed.get(resp);
}

const CHECK_CLS = { ok: "ok", warn: "warn", bad: "bad", other: "" };
const TEXT_CLS = { ok: "ok", warn: "wa", bad: "ba", other: "m" };

export function checkRows(runs, now) {
  if (!runs.length) return empty("no checks");
  return html`${sorted(runs).map(
    (c) =>
      html`<div class="row" data-row tabindex="-1"><span class="main"><span class="rt">${c.name}</span><span class="rs">${c.summary}</span></span><span class="rv">${ago(
        c.updated_at,
        now,
      )}</span>${tag(CHECK_CLS[classify(c.state)], c.state)}</div>`,
  )}`;
}

function summaryText(s) {
  const parts = [];
  if (s.ok) parts.push(html`<span class="ok">${s.ok} pass</span>`);
  if (s.warn) parts.push(html`<span class="wa">${s.warn} pending</span>`);
  if (s.bad) parts.push(html`<span class="ba">${s.bad} fail</span>`);
  if (s.other) parts.push(html`<span class="m">${s.other} other</span>`);
  return parts.length ? html`${parts.map((p, i) => (i ? html` · ${p}` : p))}` : html`<span class="m">no checks</span>`;
}

// Timeline entries for this PR from the repo's event feed.
export function timeline(events, pr) {
  return (events || [])
    .filter((ev) => {
      const d = ev.data || {};
      if (ev.kind.startsWith("pr.")) return d.number === pr.number;
      if (ev.kind === "check.updated") return d.sha === pr.head_sha;
      return false;
    })
    .sort((a, b) => a.ts - b.ts || a.seq - b.seq);
}

function eventLine(ev, now) {
  const d = ev.data || {};
  const what = {
    "pr.opened": () => html`opened by ${ev.actor}`,
    "pr.synchronize": () => html`${ev.actor} pushed <span class="sha">${shortSha(d.sha ?? d.head_sha)}</span>`,
    "pr.merged": () => html`merged by ${ev.actor} <span class="sha">${shortSha(d.merge_sha)}</span>`,
    "check.updated": () => html`check <span class="${TEXT_CLS[classify(d.state)]}">${d.name} ${d.state}</span>`,
  }[ev.kind];
  return what ? html`<div class="ev">${what()} · ${ago(ev.ts, now)}</div>` : EMPTY;
}

function comments(list, repo, issueN, now, mdctx) {
  return list.map(
    (c) =>
      html`<div class="cm"><div class="who"><b>${c.author}</b> on <a href="${href.issue(repo, issueN)}">#${issueN}</a> · ${ago(c.created_at, now)}</div><div class="md">${md(
        c.body,
        mdctx,
      )}</div></div>`,
  );
}

// Inline diff comments. A server without the PR comments route (404) has none, and no "+".
const noRoute = (entry) => entry.error?.status === 404;
const commentId = (c) => `c${c.id}`;

function lineThread(list, now, mdctx, where = false) {
  return list.map(
    (c) =>
      html`<div class="cm" id="${commentId(c)}"><div class="who"><b>${c.author}</b>${where ? html` on ${c.side} line ${c.line}` : EMPTY} · ${ago(
        c.created_at,
        now,
      )}</div><div class="md">${md(c.body, mdctx)}</div></div>`,
  );
}

// Conversation tab: each inline comment, linking to its line on the files tab.
function inlineSummary(list, repo, n, now, mdctx) {
  return list.map(
    (c) =>
      html`<div class="cm"><div class="who"><b>${c.author}</b> on <a href="${href.pr(repo, n, "files")}#${commentId(c)}">${c.file_path}:${c.line}</a>${
        c.side === "old" ? html` <span class="m">(old)</span>` : EMPTY
      } · ${ago(c.created_at, now)}</div><div class="md">${md(c.body, mdctx)}</div></div>`,
  );
}

function lineComposer(ctx, repo, n, a, mdctx) {
  const key = draftKey(repo, n, a);
  const busy = ctx.ui.busy === "line-comment";
  return composer({
    key,
    text: ctx.drafts.get(key),
    mode: ctx.ui.mdMode?.[key],
    mdctx,
    placeholder: `comment on ${a.file_path}:${a.line}  (⌘↵ to send)`,
    busy,
    err: ctx.ui.err?.act === "line-comment" ? ctx.ui.err : null,
    buttons: html`${btn("cancel", "line-cancel")}${btn("comment", "line-send", {
      "data-path": a.file_path,
      "data-side": a.side,
      "data-line": a.line,
      "data-dk": key,
      "data-submit": true,
      disabled: busy,
    })}`,
  });
}

function mergeBox(pr, s) {
  if (pr.state === "merged") {
    return html`<div class="card"><span class="tag merged">merged</span> into <span class="sha">${pr.base_branch}</span> ${
      pr.merge_sha ? html`as <span class="sha">${shortSha(pr.merge_sha)}</span>` : EMPTY
    }</div>`;
  }
  if (pr.state !== "open") return EMPTY;
  const prot = isProtected(pr.base_branch);
  return html`<div class="card${prot ? " warn" : ""}"><div class="meta flat">${summaryText(s)}</div><div class="line"><span class="grow"><span class="sha">${pr.head_branch}</span> → <span class="sha">${
    pr.base_branch
  }</span>${prot ? html` <span class="wa">⛨ protected</span>` : EMPTY}</span>${btn(prot ? `merge into ${pr.base_branch}…` : "merge", "sheet", {
    "data-arg": "merge",
    class: prot ? "warn" : "",
  })}</div></div>`;
}

// Checks that aren't passing by name, then a count of the passing ones. Also the promote sheet.
export function checksMeta(runs) {
  const bad = sorted(runs).filter((c) => classify(c.state) !== "ok");
  const okN = runs.length - bad.length;
  return html`<div class="meta">${bad.map((c) => html`<span class="${classify(c.state) === "bad" ? "ba" : "wa"}">${classify(c.state) === "bad" ? "✕" : "○"} ${c.name}</span>`)}${
    okN ? html`<span class="ok">✓ ${plural(okN, "check")} pass</span>` : EMPTY
  }${runs.length ? EMPTY : html`<span class="m">no checks</span>`}</div>`;
}

// The type-the-name input of a protected merge; app.js enables [data-confirm] as it is typed.
export function typeToConfirm(base, typed) {
  return html`<div class="m small">protected branch · type <b class="fg">${base}</b> to confirm</div><input class="filter" type="text" data-ui="typed" data-key="typed" value="${typed}" aria-label="type ${base} to confirm" autocomplete="off" autocapitalize="off" autocorrect="off" spellcheck="false">`;
}

// The merge sheet. A protected base needs its name typed; only then is the button enabled.
export function mergeSheet(pr, runs, ui) {
  const prot = isProtected(pr.base_branch);
  const typed = ui.typed || "";
  const ready = !prot || typed === pr.base_branch;
  const label = prot ? `merge into ${pr.base_branch}` : "merge";
  return sheet(
    html`<h3>merge #${pr.number} into <span class="${prot ? "wa" : "sha"}">${pr.base_branch}${prot ? " ⛨" : ""}</span></h3>
${checksMeta(runs)}
<div class="m small"><span class="sha">${pr.head_branch}</span> → <span class="sha">${pr.base_branch}</span></div>
${prot ? typeToConfirm(pr.base_branch, typed) : EMPTY}
${ui.err?.act === "merge" ? errLine(ui.err) : EMPTY}
<div class="acts">${ui.busy === "merge" ? html`<span class="m">…</span>` : EMPTY}${btn("cancel", "close-sheet")}${btn(label, "merge-confirm", {
      class: prot ? "warn" : "",
      disabled: !ready || ui.busy === "merge",
      "data-confirm": true,
      "data-base": pr.base_branch,
    })}</div>`,
    "merge",
    { footer: false },
  );
}

export function render(ctx) {
  const { repo, n, tab } = ctx.route.params;
  const pr = ctx.data(`pr:${repo}:${n}`, (api, signal) => api.pr(repo, n, { signal }));
  const g = gate(pr);
  if (g) return { title: `${repo} #${n}`, body: g };
  const p = pr.data;
  const sha = p.head_sha;
  const checks = ctx.data(`checks:${repo}:${sha}`, (api, signal) => api.checks(repo, sha, { signal }));
  // The diff can be large: fetch it only for the files tab. Elsewhere the tab shows a count
  // only if the diff is already cached (sha-keyed, so it can't be stale).
  const diffKey = `diff:${repo}:${n}@${sha}`;
  const diff = tab === "files" ? ctx.data(diffKey, (api, signal) => api.prDiff(repo, n, { signal }), { immutable: true }) : null;
  const diffData = diff ? (diff.has ? diff.data : undefined) : ctx.peek(diffKey);
  const runs = checks.data || [];
  const s = summary(runs);
  const files = diffData !== undefined ? filesOf(diffData) : null;
  const mdctx = { repo, commits: ctx.caps.has("browse") };
  const tabBtn = (name, label) =>
    html`<a class="btn${tab === name ? " on" : ""}" href="${href.pr(repo, n, name)}"${tab === name ? html` aria-current="page"` : EMPTY}>${label}</a>`;
  const head = html`<h1 class="title">${p.title} <span class="m">#${p.number}</span></h1>
<div class="meta">${stateTag(p.state)}<span><span class="sha">${p.head_branch}</span> → <span class="sha">${p.base_branch}</span></span><span>${ago(
    p.created_at,
    ctx.now,
  )}</span>${checkDots(s)}${labels(p.labels)}</div>
<div class="bar">${tabBtn("conversation", "conversation")}${tabBtn("files", files ? `files ${files.length}` : "files")}${tabBtn(
    "checks",
    s.total ? `checks ${s.total}` : "checks",
  )}</div>`;

  const prc = tab === "checks" ? null : ctx.data(`prcomments:${repo}:${n}`, (api, signal) => api.prComments(repo, n, { signal }));
  const inline = prc?.has && Array.isArray(prc.data) ? prc.data.filter(isInline) : [];
  let body;
  if (tab === "files") {
    const grouped = byLine(inline);
    // A deep link to a comment opens its file.
    const target = inline.find((c) => commentId(c) === ctx.target);
    const lines = {
      comments: grouped,
      canAdd: Boolean(prc.has),
      open: ctx.ui.line || null,
      thread: (list, where) => lineThread(list, ctx.now, mdctx, where),
      composer: (a) => lineComposer(ctx, repo, n, a, mdctx),
    };
    const warn = prc.error && !noRoute(prc) && !prc.has ? errLine(prc.error) : EMPTY;
    body = diff.has
      ? html`${warn}${renderFiles(files, {
          mode: ctx.wide ? ctx.prefs.diff : "unified",
          wide: ctx.wide,
          lines,
          isOpen: (path, count) => ctx.ui.open?.get(path) ?? (target?.file_path === path || count <= ctx.prefs.collapse),
        })}`
      : gate(diff);
  } else if (tab === "checks") {
    body = checks.has ? checkRows(runs, ctx.now) : gate(checks);
  } else {
    const events = ctx.data(`events:${repo}:200`, (api, signal) => api.events(repo, 200, { signal }));
    const issueN = p.issue;
    let thread = EMPTY;
    let box = EMPTY;
    if (issueN) {
      const cs = ctx.data(`comments:${repo}:${issueN}`, (api, signal) => api.comments(repo, issueN, { signal }));
      thread = cs.has ? comments(cs.data, repo, issueN, ctx.now, mdctx) : gate(cs);
      const key = `c:${repo}#${issueN}`;
      box = composer({
        key,
        text: ctx.drafts.get(key),
        mode: ctx.ui.mdMode?.[key],
        mdctx,
        placeholder: `comment on #${issueN}  (⌘↵ to send)`,
        busy: ctx.ui.busy === "comment",
        err: ctx.ui.err?.act === "comment" ? ctx.ui.err : null,
        buttons: btn("comment", "comment", { "data-repo": repo, "data-n": issueN, "data-dk": key, "data-submit": true, disabled: ctx.ui.busy === "comment" }),
      });
    }
    const rail = html`<aside class="rail"><div><b>state</b>${p.state}</div><div><b>branches</b>${p.head_branch} → ${p.base_branch}</div><div><b>head</b><span class="sha">${shortSha(
      sha,
    )}</span></div><div><b>checks</b>${summaryText(s)}</div>${
      issueN ? html`<div><b>linked</b><a href="${href.issue(repo, issueN)}">#${issueN}</a></div>` : EMPTY
    }${p.labels.length ? html`<div><b>labels</b>${labels(p.labels)}</div>` : EMPTY}</aside>`;
    body = html`<div class="wrap"><div class="col"><div class="md">${p.body.trim() ? md(p.body, mdctx) : html`<p class="m">no description</p>`}</div>
${timeline(events.data, p).map((ev) => eventLine(ev, ctx.now))}
${thread}
${inlineSummary(inline, repo, n, ctx.now, mdctx)}
${mergeBox(p, s)}
${box}</div>${rail}</div>`;
  }
  const showSheet = ctx.ui.sheet === "merge" && p.state === "open";
  return { title: `${p.title} · ${repo} #${n}`, body: html`${head}${body}`, sheet: showSheet ? mergeSheet(p, runs, ctx.ui) : undefined };
}
