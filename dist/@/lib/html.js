// Escaping and the html`` template. Every interpolated value is escaped unless it is a Safe value,
// and Safe values can only be made here (html``, join), so markup can't be forged from strings.

const safes = new WeakSet();

function mark(s) {
  const o = Object.freeze({ html: s, toString: () => s });
  safes.add(o);
  return o;
}

export const isSafe = (v) => typeof v === "object" && v !== null && safes.has(v);

const ENT = { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;", "`": "&#96;" };

export function esc(v) {
  return String(v ?? "").replace(/[&<>"'`]/g, (c) => ENT[c]);
}

function part(v) {
  if (v === null || v === undefined || v === false) return "";
  if (isSafe(v)) return v.html;
  if (Array.isArray(v)) return v.map(part).join("");
  return esc(v);
}

export function html(strings, ...vals) {
  let out = strings[0];
  for (let i = 0; i < vals.length; i++) out += part(vals[i]) + strings[i + 1];
  return mark(out);
}

export const join = (items, sep = "") => mark(items.map(part).join(part(sep)));

export const EMPTY = mark("");
