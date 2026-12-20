// Commits "/{repo}/commits/{ref}", single commit "/{repo}/commit/{sha}", compare
// "/{repo}/compare/{base}...{head}". Needs anvil git browse.

import { html, EMPTY } from "../lib/html.js";
import { href } from "../lib/route.js";
import { ago, day, shortSha, plural } from "../lib/fmt.js";
import { parseDiff } from "../lib/diff.js";
import { empty, stateTag, repoRef } from "./parts.js";
import { renderFiles } from "./diffview.js";
import { unavailable, browseOff, browseGate } from "./code.js";
import { promotionPair, openPromotion } from "../lib/promote.js";
import { promoteButton, promoteSheet } from "./promote.js";

const parsed = new WeakMap();
const filesOf = (resp) => {
  if (!parsed.has(resp)) parsed.set(resp, parseDiff(resp.diff || ""));
  return parsed.get(resp);
};

const diffOpts = (ctx, truncated) => ({
  mode: ctx.wide ? ctx.prefs.diff : "unified",
  wide: ctx.wide,
  truncated,
  isOpen: (path, lines) => ctx.ui.open?.get(path) ?? lines <= ctx.prefs.collapse,
});

export function commitRows(repo, commits, now) {
  const out = [];
  let lastDay = null;
  for (const c of commits) {
    const d = day(c.author_time);
    if (d !== lastDay) {
      out.push(html`<div class="day">${d}</div>`);
      lastDay = d;
    }
    out.push(
      html`<a class="row" data-row href="${href.commit(repo, c.sha)}"><span class="main"><span class="rt">${c.summary}</span><span class="rs">${c.author_name} · ${ago(
        c.author_time,
        now,
      )}</span></span><span class="rv sha">${c.short_sha || shortSha(c.sha)}</span></a>`,
    );
  }
  return out;
}

export function renderCommits(ctx) {
  if (browseOff(ctx)) return unavailable("commits");
  const { repo, ref: explicit, skip } = ctx.route.params;
  let ref = explicit;
  let info = null;
  if (!explicit) {
    const r = repoRef(ctx, repo);
    if (r.gate) return { title: repo, body: r.gate };
    ref = r.ref;
    info = r.info;
  }
  const log = ctx.data(`commits:${repo}:${ref}:${skip}`, (api, signal) => api.commits(repo, ref, skip, 50, { signal }));
  if (explicit && (ctx.caps.has("browse") || log.has)) info = repoRef(ctx, repo, explicit).info;
  const g = browseGate(ctx, log);
  if (g) return { title: `${repo} commits`, body: g };
  const l = log.data;
  const names = info?.branches || [ref];
  const picker = html`<select class="ref" data-nav aria-label="branch">${(names.includes(ref) ? names : [ref, ...names]).map(
    (b) => html`<option value="${href.commits(repo, b)}"${b === ref ? html` selected` : EMPTY}>${b === ref ? "* " : ""}${b}</option>`,
  )}</select>`;
  const pager = html`<div class="bar">${skip > 0 ? html`<a class="btn" href="${href.commits(repo, ref, Math.max(0, skip - 50))}">newer</a>` : EMPTY}<span class="grow"></span>${
    l.has_more ? html`<a class="btn" href="${href.commits(repo, ref, skip + 50)}">older</a>` : EMPTY
  }</div>`;
  return {
    title: `${repo} commits · ${ref}`,
    body: html`<div class="bar">${picker}<span class="grow"></span><a class="btn" href="${href.tree(repo, ref)}">code</a></div>${
      l.commits.length ? commitRows(repo, l.commits, ctx.now) : empty("no commits")
    }${skip > 0 || l.has_more ? pager : EMPTY}`,
  };
}

export function renderCommit(ctx) {
  if (browseOff(ctx)) return unavailable("commits");
  const { repo, sha } = ctx.route.params;
  const c = ctx.data(`commit:${repo}:${sha}`, (api, signal) => api.commit(repo, sha, { signal }), { immutable: /^[0-9a-f]{40,64}$/i.test(sha) });
  const g = browseGate(ctx, c);
  if (g) return { title: `${repo} ${sha}`, body: g };
  const d = c.data;
  const mdctx = { repo, commits: true };
  return {
    title: `${d.summary} · ${shortSha(d.sha)}`,
    body: html`<h1 class="title">${d.summary}</h1>
<div class="meta"><span>${d.author_name}</span><span>${ago(d.author_time, ctx.now)}</span><span class="sha">${d.sha}</span>${d.parents.map(
      (p) => html`<span>parent <a class="sha" href="${href.commit(repo, p)}">${shortSha(p)}</a></span>`,
    )}<a href="${href.tree(repo, d.sha)}">browse</a></div>
${d.body.trim() ? html`<pre class="msg">${d.body.trim()}</pre>` : EMPTY}
${renderFiles(filesOf(d), diffOpts(ctx, d.diff_truncated))}`,
    mdctx,
  };
}

export function renderCompare(ctx) {
  if (browseOff(ctx)) return unavailable("compare");
  const { repo, base, head, threeDot } = ctx.route.params;
  const key = `compare:${repo}:${base}${threeDot ? "..." : ".."}${head}`;
  const cmp = ctx.data(key, (api, signal) => api.compare(repo, base, head, threeDot, { signal }));
  const prs = ctx.data(`prs:${repo}:true`, (api, signal) => api.prs(repo, true, { signal }));
  const g = browseGate(ctx, cmp);
  if (g) return { title: `${repo} compare`, body: g };
  const c = cmp.data;
  const pr = (prs.data || []).find((p) => p.head_branch === head && p.base_branch === base);
  const pair = promotionPair(base, head);
  // The sheet stays up after the merge (ahead_by is 0 then) to show the result.
  const promoting = pair && ctx.ui.sheet === "promote";
  const runs = promoting ? ctx.data(`checks:${repo}:${c.head_sha}`, (api, signal) => api.checks(repo, c.head_sha, { signal })).data : null;
  return {
    sheet: promoting ? promoteSheet({ repo, pair, cmp: c, pr: openPromotion(prs.data, pair), runs, ui: ctx.ui }) : undefined,
    title: `${base}${threeDot ? "..." : ".."}${head} · ${repo}`,
    body: html`<h1 class="title"><span class="sha">${base}</span> ← <span class="sha">${head}</span></h1>
<div class="meta"><span class="ok">${plural(c.ahead_by, "commit")} ahead</span><span class="ba">${c.behind_by} behind</span>${
      pr ? html`<a href="${href.pr(repo, pr.number)}">#${pr.number}</a> ${stateTag(pr.state)}` : EMPTY
    }<a href="${href.compare(repo, head, base, threeDot)}">swap</a></div>
${promoteButton(pair, c)}
${c.commits.length ? commitRows(repo, c.commits, ctx.now) : empty(`${head} has nothing ${base} doesn't`)}
${renderFiles(filesOf(c), diffOpts(ctx, c.diff_truncated))}`,
  };
}
