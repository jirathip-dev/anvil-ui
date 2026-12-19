// Small shared pieces of markup.

import { html, EMPTY } from "../lib/html.js";
import { md } from "../lib/md.js";

export const tag = (cls, text) => html`<span class="tag ${cls}">${text}</span>`;

export function stateTag(state) {
  const cls = state === "open" ? "open" : state === "merged" ? "merged" : "";
  return tag(cls, state);
}

export const labels = (ls) => (ls || []).map((l) => html`<span class="lbl">${l}</span>`);

export const empty = (text) => html`<div class="empty">${text}</div>`;

export const errLine = (err) => html`<div class="err" role="alert">${err?.message || String(err)}</div>`;

export const loading = () => html`<div class="empty" aria-busy="true">…</div>`;

export const btn = (label, act, attrs = {}) => {
  const extra = Object.entries(attrs)
    .filter(([, v]) => v !== undefined && v !== null && v !== false)
    .map(([k, v]) => (v === true ? html` ${k}` : html` ${k}="${v}"`));
  return html`<button type="button" data-act="${act}"${extra}>${label}</button>`;
};

// Shows loading / error / empty for a cache entry; returns null when the data is ready.
export function gate(entry, emptyText) {
  if (!entry.has) return entry.error ? errLine(entry.error) : loading();
  if (emptyText && Array.isArray(entry.data) && entry.data.length === 0) return empty(emptyText);
  return null;
}

// Rows are filtered in place by app.js on input; this is the same rule for the first render.
export const matches = (text, q) => !q || String(text).toLowerCase().includes(String(q).toLowerCase().trim());

export const filterInput = (placeholder, q) =>
  html`<div class="bar"><input class="filter" type="search" data-filter data-key="filter" placeholder="${placeholder}" value="${q || ""}" aria-label="${placeholder}" autocomplete="off" autocapitalize="off" spellcheck="false"></div>`;

// Markdown textarea with write/preview. key names the draft; buttons are passed in.
export function composer({ key, text, mode, mdctx, placeholder, buttons, busy, err }) {
  const preview = mode === "preview";
  return html`<div class="composer">
<div class="bar tight">${btn("write", "md-mode", { "data-dk": key, "data-val": "write", class: preview ? "" : "on" })}${btn("preview", "md-mode", {
    "data-dk": key,
    "data-val": "preview",
    class: preview ? "on" : "",
  })}</div>
${preview ? html`<div class="md preview">${text.trim() ? md(text, mdctx) : empty("nothing to preview")}</div>` : html`<textarea data-draft="${key}" data-key="ta:${key}" data-composer placeholder="${placeholder}" aria-label="${placeholder}">\n${text}</textarea>`}
${err ? errLine(err) : EMPTY}<div class="acts">${busy ? html`<span class="m">…</span>` : EMPTY}${buttons}</div>
</div>`;
}
