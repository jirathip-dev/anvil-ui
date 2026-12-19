// The only module that writes HTML into the page, and it only accepts Safe values from html``.
// Focus, uncommitted input text, text selection and scroll position survive a re-render.
// Uncommitted text is put back only when the render left the field's value unchanged: if the
// view now renders a different value (a sent comment's cleared draft), the view wins.
// The focused element is found again by a key built from its tag and identifying attributes
// (data-key alone when it has one), plus its index among elements with the same key.

import { isSafe } from "../lib/html.js";

const IDENT = ["id", "name", "type", "href", "data-row", "data-nav", "data-act", "data-arg", "data-val", "data-pref", "data-draft", "data-ui", "data-filter", "aria-label"];
const TEXT = /^(text|search|number|url|email|tel|password)$/;

export function focusSelector(el, esc) {
  const attr = (n) => `[${n}="${esc(el.getAttribute(n))}"]`;
  if (el.hasAttribute("data-key")) return attr("data-key");
  return el.tagName.toLowerCase() + IDENT.filter((n) => el.hasAttribute(n)).map(attr).join("");
}

const isText = (el) => el.tagName === "TEXTAREA" || (el.tagName === "INPUT" && TEXT.test(el.type || "text"));

export function mount(root, safe) {
  if (!isSafe(safe)) throw new TypeError("mount() needs html`` output");
  const doc = root.ownerDocument;
  const win = doc.defaultView;
  const esc = (v) => win.CSS.escape(v);
  const active = doc.activeElement;
  let saved = null;
  if (active && active !== root && root.contains(active)) {
    const sel = focusSelector(active, esc);
    saved = { sel, idx: [...root.querySelectorAll(sel)].indexOf(active) };
    if (isText(active)) {
      saved.value = active.value;
      saved.base = active.defaultValue;
      if (typeof active.selectionStart === "number") saved.range = [active.selectionStart, active.selectionEnd];
    }
  }
  const y = win.scrollY;
  root.innerHTML = safe.html;
  if (saved) {
    const found = root.querySelectorAll(saved.sel);
    const el = found[saved.idx] || (found.length === 1 ? found[0] : null);
    if (el) {
      if (saved.value !== undefined && isText(el) && el.defaultValue === saved.base && el.value !== saved.value) el.value = saved.value;
      el.focus({ preventScroll: true });
      if (saved.range && typeof el.setSelectionRange === "function") {
        try {
          el.setSelectionRange(saved.range[0], saved.range[1]);
        } catch {
          // number inputs have no selection
        }
      }
    }
  }
  win.scrollTo(0, y);
}
