// The only module that writes HTML into the page, and it only accepts Safe values from html``.
// Focus (by data-key), text selection and scroll position survive a re-render.

import { isSafe } from "../lib/html.js";

export function mount(root, safe) {
  if (!isSafe(safe)) throw new TypeError("mount() needs html`` output");
  const doc = root.ownerDocument;
  const win = doc.defaultView;
  const active = doc.activeElement;
  const key = active && root.contains(active) ? active.getAttribute("data-key") : null;
  let sel = null;
  if (key && typeof active.selectionStart === "number") sel = [active.selectionStart, active.selectionEnd];
  const y = win.scrollY;
  root.innerHTML = safe.html;
  if (key) {
    const el = root.querySelector(`[data-key="${win.CSS.escape(key)}"]`);
    if (el) {
      el.focus({ preventScroll: true });
      if (sel && typeof el.setSelectionRange === "function") {
        try {
          el.setSelectionRange(sel[0], sel[1]);
        } catch {
          // not a text control
        }
      }
    }
  }
  win.scrollTo(0, y);
}
