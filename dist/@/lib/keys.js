// Keyboard shortcuts as a pure reducer: step(state, event) -> { state, action }.
// No shortcut ever merges: `m` only opens the merge sheet.

export const GO = { r: "repos", e: "events", p: "prs", i: "issues", c: "code", m: "commits", b: "branches", s: "stats" };

const SINGLE = {
  "?": { type: "help" },
  j: { type: "next" },
  k: { type: "prev" },
  o: { type: "open" },
  "/": { type: "search" },
  f: { type: "filter" },
  1: { type: "tab", tab: "conversation" },
  2: { type: "tab", tab: "files" },
  3: { type: "tab", tab: "checks" },
  n: { type: "file", dir: 1 },
  p: { type: "file", dir: -1 },
  u: { type: "toggle-split" },
  x: { type: "toggle-file" },
  c: { type: "comment" },
  m: { type: "open-merge-sheet" },
  t: { type: "scheme" },
};

export const HELP = [
  ["?", "help"],
  ["g r / g e", "repos / events"],
  ["g p / g i / g c / g m / g b / g s", "prs / issues / code / commits / branches / stats"],
  ["j / k", "next / previous row"],
  ["o / enter", "open row"],
  ["/ or ⌘/ctrl k", "search code"],
  ["f", "filter"],
  ["1 2 3", "pr tabs"],
  ["n / p", "next / previous file"],
  ["u", "unified / split"],
  ["x", "collapse file"],
  ["c", "comment"],
  ["⌘/ctrl enter", "send comment"],
  ["m", "merge sheet"],
  ["t", "cycle scheme"],
  ["esc", "close / blur"],
];

export const initial = () => ({ pending: null, at: 0 });

// ev: { key, ctrl, meta, alt, shift, typing, t }   timeoutMs: how long `g` waits for its second key.
export function step(state, ev, timeoutMs = 1200) {
  const none = (s = initial()) => ({ state: s, action: null });
  if (ev.key === "Escape") return { state: initial(), action: { type: "escape" } };
  if ((ev.ctrl || ev.meta) && ev.key === "Enter") return { state: initial(), action: { type: "submit" } };
  if ((ev.ctrl || ev.meta) && !ev.alt && !ev.typing && String(ev.key).toLowerCase() === "k") return { state: initial(), action: { type: "search" } };
  if (ev.typing || ev.ctrl || ev.meta || ev.alt) return none(state.pending ? initial() : state);
  if (state.pending === "g" && ev.t - state.at <= timeoutMs) {
    const to = GO[ev.key];
    return { state: initial(), action: to ? { type: "go", to } : null };
  }
  if (ev.key === "g") return { state: { pending: "g", at: ev.t }, action: null };
  const a = SINGLE[ev.key];
  return { state: initial(), action: a ? { ...a } : null };
}
