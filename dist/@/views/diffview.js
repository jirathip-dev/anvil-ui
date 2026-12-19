// Renders parsed diff files (lib/diff.js) as unified or split tables. Text is only escaped.

import { html, EMPTY } from "../lib/html.js";
import { splitRows, lineCount, totals } from "../lib/diff.js";
import { anchorOf, lineKey } from "../lib/comments.js";
import { count } from "../lib/fmt.js";
import { btn, empty } from "./parts.js";

const seg = (ln) => {
  if (!ln.em) return ln.text;
  const [a, b] = ln.em;
  return html`${ln.text.slice(0, a)}<em>${ln.text.slice(a, b)}</em>${ln.text.slice(b)}`;
};
const cls = (ln) => (ln.t === "+" ? "a" : ln.t === "-" ? "d" : "");
const num = (v) => (v === null || v === undefined ? "" : String(v));

// Inline comments (opts.lines): { comments: Map from lib/comments byLine, canAdd, open: the
// anchor whose composer is showing, thread(list) and composer(anchor) render the rows' content }.
const NO_LINES = { comments: new Map(), canAdd: false, open: null };

// The "+" gutter button that opens a composer under this line.
function plus(lines, a) {
  if (!lines.canAdd || !a) return EMPTY;
  return html`<button type="button" class="lc" data-act="line-comment" data-path="${a.file_path}" data-side="${a.side}" data-line="${a.line}" aria-label="comment on ${a.side} line ${a.line}">+</button>`;
}

// Comment and composer rows under a table row, for each anchor on it.
function below(lines, anchors) {
  const out = [];
  for (const a of anchors) {
    if (!a) continue;
    const k = lineKey(a.file_path, a.side, a.line);
    const list = lines.comments.get(k);
    if (list) out.push(html`<tr class="lcm"><td colspan="4">${lines.thread(list)}</td></tr>`);
    const o = lines.open;
    if (o && lineKey(o.file_path, o.side, o.line) === k) out.push(html`<tr class="lcm"><td colspan="4">${lines.composer(a)}</td></tr>`);
  }
  return out;
}

function unified(file, lines) {
  return html`<table class="diff u"><colgroup><col class="lnc"><col class="lnc"><col class="sgc"><col></colgroup>${file.hunks.map(
    (h) =>
      html`<tr class="hk"><td colspan="4">${h.header}</td></tr>${h.lines.map((ln) => {
        if (ln.t === "\\") return html`<tr class="nl"><td colspan="4">${ln.text}</td></tr>`;
        const a = anchorOf(file.path, ln);
        const old = a.side === "old" ? plus(lines, a) : EMPTY;
        const neu = a.side === "new" ? plus(lines, a) : EMPTY;
        return html`<tr><td class="ln">${old}${num(ln.o)}</td><td class="ln">${neu}${num(ln.n)}</td><td class="sg ${cls(ln)}">${ln.t === " " ? "" : ln.t}</td><td class="${cls(
          ln,
        )}">${seg(ln)}</td></tr>${below(lines, [a])}`;
      })}`,
  )}</table>`;
}

// A context line shows on both sides; only the right one gets the "+" (it anchors to "new").
function side(ln, which, a, lines) {
  if (!ln) return html`<td class="ln"></td><td class="e"></td>`;
  const n = which === "l" ? ln.o : ln.n;
  const p = which === "l" && ln.t === " " ? EMPTY : plus(lines, a);
  return html`<td class="ln">${p}${num(n)}</td><td class="${cls(ln)}">${seg(ln)}</td>`;
}

function split(file, lines) {
  return html`<table class="diff s"><colgroup><col class="lnc"><col><col class="lnc"><col></colgroup>${file.hunks.map(
    (h) =>
      html`<tr class="hk"><td colspan="4">${h.header}</td></tr>${splitRows(h).map((row) => {
        if (row.meta !== undefined) return html`<tr class="nl"><td colspan="4">${row.meta}</td></tr>`;
        const l = anchorOf(file.path, row.l);
        const r = anchorOf(file.path, row.r);
        return html`<tr>${side(row.l, "l", l, lines)}${side(row.r, "r", r, lines)}</tr>${below(lines, row.l === row.r ? [r] : [l, r])}`;
      })}`,
  )}</table>`;
}

// Inline comments on this file whose line isn't in the diff (the code moved on): under the file.
function stray(file, lines) {
  const seen = new Set();
  for (const h of file.hunks) for (const ln of h.lines) {
    const a = anchorOf(file.path, ln);
    if (a) seen.add(lineKey(a.file_path, a.side, a.line));
  }
  const rest = [];
  for (const [k, list] of lines.comments) if (!seen.has(k) && list[0].file_path === file.path) rest.push(...list);
  return rest.length ? html`<div class="fmeta lcs">${lines.thread(rest, true)}</div>` : EMPTY;
}

const commentCount = (file, lines) => {
  let n = 0;
  for (const list of lines.comments.values()) if (list[0].file_path === file.path) n += list.length;
  return n;
};

function meta(file) {
  if (file.binary) return "binary file";
  if (file.status === "mode") return `mode ${file.oldMode} → ${file.newMode}`;
  if (file.status === "renamed") return "renamed without changes";
  if (file.status === "added") return "empty file added";
  if (file.status === "deleted") return "empty file deleted";
  return "no changes";
}

// opts: { mode: "unified"|"split", wide, isOpen(path, lines) -> bool, truncated, lines (above) }
export function renderFiles(files, opts) {
  if (!files.length) return empty("no changes");
  const lines = opts.lines || NO_LINES;
  const t = totals(files);
  const head = html`<div class="bar"><span class="m">${files.length} ${files.length === 1 ? "file" : "files"} · <span class="ok">+${count(t.add)}</span> <span class="ba">−${count(
    t.del,
  )}</span></span><span class="grow"></span>${
    opts.wide
      ? html`${btn("unified", "pref", { "data-pref": "diff", "data-val": "unified", class: opts.mode === "unified" ? "on" : "" })}${btn("split", "pref", {
          "data-pref": "diff",
          "data-val": "split",
          class: opts.mode === "split" ? "on" : "",
        })}`
      : EMPTY
  }</div>`;
  const list = files.map((f, i) => {
    const n = lineCount(f);
    const open = opts.isOpen(f.path, n);
    const name =
      (f.status === "renamed" || f.status === "copied") && f.oldPath && f.oldPath !== f.newPath ? html`${f.oldPath} → ${f.newPath}` : f.path;
    const st = f.status !== "modified" ? html` <span class="tag">${f.status}</span>` : EMPTY;
    const toggle = n ? btn(open ? "x" : `show ${count(n)} lines`, "toggle-file", { "data-arg": f.path, "aria-expanded": String(open) }) : EMPTY;
    const body = !n ? html`<div class="fmeta">${meta(f)}</div>` : open ? html`${opts.mode === "split" ? split(f, lines) : unified(f, lines)}${stray(f, lines)}` : EMPTY;
    const cc = commentCount(f, lines);
    const ccTag = cc ? html`<span class="m">${cc} ${cc === 1 ? "comment" : "comments"}</span>` : EMPTY;
    return html`<section class="file" data-file="${i}" id="f${i}"><div class="fh"><span class="grow path">${name}${st}</span>${ccTag}<span class="ok">+${f.add}</span> <span class="ba">−${
      f.del
    }</span>${toggle}</div>${body}</section>`;
  });
  return html`${head}${opts.truncated ? html`<div class="card warn">diff truncated by the server</div>` : EMPTY}${list}`;
}
