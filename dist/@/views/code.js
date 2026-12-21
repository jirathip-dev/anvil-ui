// Code browser: tree "/{repo}/tree/{ref}/{path}" and blob "/{repo}/blob/{ref}/{path}".

import { html, EMPTY } from "../lib/html.js";
import { href } from "../lib/route.js";
import { md } from "../lib/md.js";
import { size, count, shortSha } from "../lib/fmt.js";
import { gate, btn, empty, loading, repoRef, repoBranches } from "./parts.js";

export const unavailable = (what) => ({ title: what, body: empty(`${what} not available on this server`) });
export const browseOff = (ctx) =>
  ctx.capsReady !== false && !ctx.caps.has("browse") && (ctx.caps.absent ? ctx.caps.absent("browse") : true);
export const browseGate = (ctx, entry) => (!entry.has && entry.error?.status === 404 && ctx.capsReady === false ? loading() : gate(entry));

// Resolve a relative markdown link against the directory of the file it is in. A target ending
// in "/" (or ".", "..") or listed in dirs (known directory paths) is a tree link, else a blob link.
// Link targets are URLs, so "my%20guide.md" names "my guide.md": segments are decoded here and
// encoded once by href.*. A segment that isn't valid percent-encoding is kept as written.
const decodeSeg = (s) => {
  try {
    return decodeURIComponent(s);
  } catch {
    return s;
  }
};

export function resolver(repo, ref, dir, dirs = new Set()) {
  return (url) => {
    if (/^[a-z][a-z0-9+.-]*:/i.test(url) || url.startsWith("/") || url.startsWith("#") || url.startsWith("?")) return url;
    const [pathPart, frag = ""] = url.split("#");
    const parts = dir ? dir.split("/") : [];
    const segs = pathPart.split("/").map(decodeSeg);
    for (const p of segs) {
      if (p === "..") parts.pop();
      else if (p && p !== ".") parts.push(p);
    }
    const path = parts.join("/");
    const isDir = !path || ["", ".", ".."].includes(segs[segs.length - 1]) || dirs.has(path);
    return (isDir ? href.tree(repo, ref, path) : href.blob(repo, ref, path)) + (frag ? `#${frag}` : "");
  };
}

export function crumbs(repo, ref, path, leafIsFile) {
  const segs = path ? path.split("/") : [];
  const out = [html`<a href="${href.tree(repo, ref)}"><b>${repo}</b></a>`];
  segs.forEach((s, i) => {
    const p = segs.slice(0, i + 1).join("/");
    const last = i === segs.length - 1;
    out.push(html` <span class="sep">/</span> ${last ? html`<b>${s}</b>` : html`<a href="${href.tree(repo, ref, p)}">${s}</a>`}`);
  });
  if (leafIsFile === false && segs.length) out.push(html`<span class="sep">/</span>`);
  return html`<div class="crumbs">${out}</div>`;
}

// Branch <select>; urlFor(branch) is where picking it goes.
export function refPicker(ref, info, urlFor) {
  const names = info?.branches?.length ? info.branches : [ref];
  const opts = (names.includes(ref) ? names : [ref, ...names]).map(
    (b) => html`<option value="${urlFor(b)}"${b === ref ? html` selected` : EMPTY}>${b === ref ? "* " : ""}${b}</option>`,
  );
  return html`<select class="ref" data-nav aria-label="branch">${opts}</select>`;
}

const byKind = (a, b) => (a.kind === "tree" ? 0 : 1) - (b.kind === "tree" ? 0 : 1) || a.name.localeCompare(b.name);

export function renderTree(ctx) {
  if (browseOff(ctx)) return unavailable("code");
  const { repo, rest: explicit } = ctx.route.params;
  let rest = explicit;
  let info = null;
  if (!explicit) {
    const r = repoRef(ctx, repo);
    if (r.gate) return { title: repo, body: r.gate };
    rest = r.ref;
    info = r.info;
  }
  const tree = ctx.data(`tree:${repo}:${rest}`, (api, signal) => api.tree(repo, rest, { signal }));
  if (explicit && (ctx.caps.has("browse") || tree.has)) info = repoRef(ctx, repo, explicit).info;
  const g = browseGate(ctx, tree);
  if (g) return { title: repo, body: g };
  const t = tree.data;
  const rows = [...t.entries].sort(byKind).map((e) => {
    const isDir = e.kind === "tree";
    const label = html`<span class="main"><span class="rt">${isDir ? html`<span class="m">▸</span> ${e.name}/` : e.name}</span></span><span class="rv">${
      e.kind === "blob" && e.size !== null && e.size !== undefined ? size(e.size) : e.kind === "commit" ? html`<span class="sha">${shortSha(e.sha)}</span>` : ""
    }</span>`;
    if (e.kind === "commit") return html`<div class="row" data-row tabindex="-1">${label}</div>`;
    return html`<a class="row" data-row href="${isDir ? href.tree(repo, t.ref, e.path) : href.blob(repo, t.ref, e.path)}">${label}</a>`;
  });
  const readme = t.readme
    ? html`<div class="card readme"><div class="m small">${t.readme.name}</div><div class="md">${md(t.readme.content, {
        repo,
        commits: true,
        rel: resolver(
          repo,
          t.ref,
          t.readme.path.split("/").slice(0, -1).join("/"),
          new Set(t.entries.filter((e) => e.kind === "tree").map((e) => e.path)),
        ),
      })}</div></div>`
    : EMPTY;
  return {
    title: `${t.path || repo} · ${t.ref}`,
    body: html`<div class="bar">${refPicker(t.ref, info, (x) => href.tree(repo, x, t.path))}<span class="sha small">${shortSha(t.commit)}</span><span class="grow"></span><a class="btn" href="${href.commits(
      repo,
      t.ref,
    )}">log</a></div>${crumbs(repo, t.ref, t.path, false)}${rows.length ? rows : empty("empty directory")}${readme}`,
  };
}

const isMarkdown = (name) => /\.(md|markdown)$/i.test(name);

export function renderBlob(ctx) {
  if (browseOff(ctx)) return unavailable("code");
  const { repo, rest } = ctx.route.params;
  const blob = ctx.data(`blob:${repo}:${rest}`, (api, signal) => api.blob(repo, rest, { signal }));
  const branches = ctx.caps.has("browse") || blob.has ? repoBranches(ctx, repo) : null;
  const info = branches ? { branches } : null;
  const g = browseGate(ctx, blob);
  if (g) return { title: repo, body: g };
  const b = blob.data;
  const rendered = isMarkdown(b.name) && !ctx.ui.src;
  let content;
  if (b.binary) content = empty(`binary file · ${size(b.size)}`);
  else if (b.too_large || typeof b.content !== "string") content = empty(`file too large to show · ${size(b.size)}`);
  else if (rendered) {
    const dir = b.path.split("/").slice(0, -1).join("/");
    content = html`<div class="card"><div class="md">${md(b.content, { repo, commits: true, rel: resolver(repo, b.ref, dir) })}</div></div>`;
  } else {
    const lines = b.content.replace(/\n$/, "").split("\n");
    content = html`<table class="code"><colgroup><col class="lnc"><col></colgroup>${lines.map(
      (l, i) => html`<tr id="L${i + 1}"${ctx.target === `L${i + 1}` ? html` class="hl"` : EMPTY}><td class="ln"><a href="#L${i + 1}">${i + 1}</a></td><td>${l.replace(/\r$/, "")}</td></tr>`,
    )}</table>`;
  }
  return {
    title: `${b.path} · ${b.ref}`,
    body: html`<div class="bar">${refPicker(b.ref, info, (x) => href.blob(repo, x, b.path))}<span class="m small">${b.lines !== null && b.lines !== undefined ? `${count(b.lines)} lines · ` : ""}${size(
      b.size,
    )}</span><span class="grow"></span>${isMarkdown(b.name) && !b.binary ? btn(rendered ? "source" : "rendered", "toggle-src") : EMPTY}</div>${crumbs(
      repo,
      b.ref,
      b.path,
      true,
    )}${content}`,
  };
}
