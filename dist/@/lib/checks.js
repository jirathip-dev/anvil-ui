// Anvil check `state` is free text; map it to a display class.

const OK = new Set(["success", "pass", "passed", "ok", "green"]);
const WARN = new Set(["pending", "queued", "running", "in_progress", "started", "waiting"]);
const BAD = new Set(["fail", "failed", "failure", "error", "errored", "cancelled", "canceled", "timed_out", "red"]);

export function classify(state) {
  const s = String(state ?? "").trim().toLowerCase();
  if (OK.has(s)) return "ok";
  if (WARN.has(s)) return "warn";
  if (BAD.has(s)) return "bad";
  return "other";
}

export function summary(runs) {
  const out = { ok: 0, warn: 0, bad: 0, other: 0, total: 0 };
  for (const r of runs || []) {
    out[classify(r.state)] += 1;
    out.total += 1;
  }
  return out;
}

// Failing first, then pending, then others, then passing; by name within a group.
const ORDER = { bad: 0, warn: 1, other: 2, ok: 3 };
export const sorted = (runs) =>
  [...(runs || [])].sort((a, b) => ORDER[classify(a.state)] - ORDER[classify(b.state)] || a.name.localeCompare(b.name));
