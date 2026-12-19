// Renders parsed diff files (lib/diff.js) as unified or split tables. Text is only escaped.

import { html, EMPTY } from "../lib/html.js";
import { splitRows, lineCount, totals } from "../lib/diff.js";
import { count } from "../lib/fmt.js";
import { btn, empty } from "./parts.js";

const seg = (ln) => {
  if (!ln.em) return ln.text;
  const [a, b] = ln.em;
  return html`${ln.text.slice(0, a)}<em>${ln.text.slice(a, b)}</em>${ln.text.slice(b)}`;
};
const cls = (ln) => (ln.t === "+" ? "a" : ln.t === "-" ? "d" : "");
const num = (v) => (v === null || v === undefined ? "" : String(v));

function unified(file) {
  return html`<table class="diff u"><colgroup><col class="lnc"><col class="lnc"><col class="sgc"><col></colgroup>${file.hunks.map(
    (h) =>
      html`<tr class="hk"><td colspan="4">${h.header}</td></tr>${h.lines.map((ln) =>
        ln.t === "\\"
          ? html`<tr class="nl"><td colspan="4">${ln.text}</td></tr>`
          : html`<tr><td class="ln">${num(ln.o)}</td><td class="ln">${num(ln.n)}</td><td class="sg ${cls(ln)}">${ln.t === " " ? "" : ln.t}</td><td class="${cls(ln)}">${seg(ln)}</td></tr>`,
      )}`,
  )}</table>`;
}

function side(ln, which) {
  if (!ln) return html`<td class="ln"></td><td class="e"></td>`;
  const n = which === "l" ? ln.o : ln.n;
  return html`<td class="ln">${num(n)}</td><td class="${cls(ln)}">${seg(ln)}</td>`;
}

function split(file) {
  return html`<table class="diff s"><colgroup><col class="lnc"><col><col class="lnc"><col></colgroup>${file.hunks.map(
    (h) =>
      html`<tr class="hk"><td colspan="4">${h.header}</td></tr>${splitRows(h).map((row) =>
        row.meta !== undefined ? html`<tr class="nl"><td colspan="4">${row.meta}</td></tr>` : html`<tr>${side(row.l, "l")}${side(row.r, "r")}</tr>`,
      )}`,
  )}</table>`;
}

function meta(file) {
  if (file.binary) return "binary file";
  if (file.status === "mode") return `mode ${file.oldMode} → ${file.newMode}`;
  if (file.status === "renamed") return "renamed without changes";
  if (file.status === "added") return "empty file added";
  if (file.status === "deleted") return "empty file deleted";
  return "no changes";
}

// opts: { mode: "unified"|"split", isOpen(path, lines) -> bool, truncated }
export function renderFiles(files, opts) {
  if (!files.length) return empty("no changes");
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
    const lines = lineCount(f);
    const open = opts.isOpen(f.path, lines);
    const name =
      (f.status === "renamed" || f.status === "copied") && f.oldPath && f.oldPath !== f.newPath ? html`${f.oldPath} → ${f.newPath}` : f.path;
    const st = f.status !== "modified" ? html` <span class="tag">${f.status}</span>` : EMPTY;
    const toggle = lines ? btn(open ? "x" : `show ${count(lines)} lines`, "toggle-file", { "data-arg": f.path, "aria-expanded": String(open) }) : EMPTY;
    const body = !lines ? html`<div class="fmeta">${meta(f)}</div>` : open ? (opts.mode === "split" ? split(f) : unified(f)) : EMPTY;
    return html`<section class="file" data-file="${i}" id="f${i}"><div class="fh"><span class="grow path">${name}${st}</span><span class="ok">+${f.add}</span> <span class="ba">−${
      f.del
    }</span>${toggle}</div>${body}</section>`;
  });
  return html`${head}${opts.truncated ? html`<div class="card warn">diff truncated by the server</div>` : EMPTY}${list}`;
}
