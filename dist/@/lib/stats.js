// Code stats from anvil GET /repos/{repo}/stats/{ref} (anvil issue #12), normalised for the views.
// The server shape isn't final, so every field is optional and missing numbers stay null
// (shown as "—"), never 0. docs/architecture.md §4.5 has the shape this expects.

const n0 = (v) => (Number.isFinite(Number(v)) && Number(v) > 0 ? Number(v) : 0);
const nOrNull = (v) => (v === null || v === undefined || v === "" || !Number.isFinite(Number(v)) ? null : Number(v));
const str = (v) => (typeof v === "string" ? v : "");
const list = (v) => (Array.isArray(v) ? v : []);

// Colour slots are scheme tokens (--a, --link, …), so bars follow the active scheme.
// A language keeps its usual slot when it is free; once all are taken the rest share "o".
export const SLOTS = ["a", "link", "g", "p", "c", "r"];
const PREFER = { rust: "a", swift: "r", typescript: "link", javascript: "g", css: "p", html: "r", shell: "c", python: "link", go: "c", markdown: "p", toml: "c", json: "c", yaml: "c" };

export function slots(names) {
  const used = new Set();
  return names.map((name) => {
    const want = PREFER[String(name).toLowerCase()];
    const slot = want && !used.has(want) ? want : SLOTS.find((s) => !used.has(s));
    if (!slot) return "o";
    used.add(slot);
    return slot;
  });
}

// "62%", "3.2%", "<0.1%", "0%". value is 0..100.
export function pct(value) {
  const v = Number(value);
  if (!Number.isFinite(v) || v <= 0) return "0%";
  if (v < 0.1) return "<0.1%";
  return v < 10 ? `${v.toFixed(1).replace(/\.0$/, "")}%` : `${Math.round(v)}%`;
}

const share = (part, whole) => (whole > 0 ? (part / whole) * 100 : 0);

// Accepts [{name, loc, bytes, files}] or {Rust: {loc, …}} or {Rust: 123}. Largest first.
export function languages(raw) {
  const rows = Array.isArray(raw)
    ? raw.map((l) => ({ name: str(l?.name ?? l?.language), loc: n0(l?.loc ?? l?.lines), bytes: n0(l?.bytes), files: n0(l?.files) }))
    : Object.entries(raw && typeof raw === "object" ? raw : {}).map(([name, v]) =>
        typeof v === "object" && v ? { name, loc: n0(v.loc ?? v.lines), bytes: n0(v.bytes), files: n0(v.files) } : { name, loc: n0(v), bytes: 0, files: 0 },
      );
  const named = rows.filter((l) => l.name && l.loc > 0).sort((a, b) => b.loc - a.loc || a.name.localeCompare(b.name));
  const total = named.reduce((s, l) => s + l.loc, 0);
  const cls = slots(named.map((l) => l.name));
  return named.map((l, i) => ({ ...l, pct: share(l.loc, total), cls: cls[i] }));
}

// Production / test / docs / config lines. test_pct is test / (prod + test), from the counts
// when there are any so the chip always agrees with the bar; else the server's 0..100 value.
export function split(s) {
  const out = { prod: n0(s?.prod_loc), test: n0(s?.test_loc), docs: n0(s?.docs_loc), config: n0(s?.config_loc) };
  const sum = out.prod + out.test + out.docs + out.config;
  out.total = Math.max(n0(s?.total_loc), sum);
  const code = out.prod + out.test;
  out.testPct = code > 0 ? share(out.test, code) : nOrNull(s?.test_pct);
  out.parts = [
    ["prod", out.prod, "link"],
    ["test", out.test, "g"],
    ["docs", out.docs, "p"],
    ["config", out.config, "a"],
  ].map(([name, loc, cls]) => ({ name, loc, cls, pct: share(loc, sum) }));
  return out;
}

const fileRow = (f) => ({
  path: str(f?.path),
  language: str(f?.language),
  loc: n0(f?.loc ?? f?.lines),
  prod: nOrNull(f?.prod_loc),
  test: nOrNull(f?.test_loc),
  changes: n0(f?.commits ?? f?.changes ?? f?.count),
});

export function files(raw, limit = 10) {
  return list(raw).map(fileRow).filter((f) => f.path).slice(0, limit);
}

// Gatekeeper ratchets and baselines committed in the tree; null when the repo has none.
export function quality(s) {
  const q = s?.gatekeeper ?? s?.quality ?? {};
  return {
    duplication: nOrNull(q.duplication_ceiling),
    testRatio: nOrNull(q.test_ratio_ceiling),
    complexity: nOrNull(q.complexity_baseline),
    deadCode: nOrNull(q.dead_code_baseline),
  };
}

export function normalize(s, limit = 10) {
  return {
    ref: str(s?.ref),
    commit: str(s?.commit ?? s?.sha),
    languages: languages(s?.languages),
    split: split(s),
    largest: files(s?.largest_files, limit),
    hotspots: files(s?.hotspots_14d ?? s?.hotspots, limit),
    quality: quality(s),
  };
}

// Bar segments in a 0..100 viewBox: [{cls, x, w, label}], zero-width parts dropped.
// Languages past the colour slots are merged into one "other" segment.
export function segments(parts) {
  const out = [];
  let x = 0;
  const shown = parts.filter((p) => p.pct > 0 && p.cls !== "o");
  const other = parts.filter((p) => p.pct > 0 && p.cls === "o").reduce((s, p) => s + p.pct, 0);
  if (other > 0) shown.push({ name: "other", pct: other, cls: "o" });
  for (const p of shown) {
    out.push({ cls: p.cls, x: Number(x.toFixed(3)), w: Number(p.pct.toFixed(3)), label: `${p.name} ${pct(p.pct)}` });
    x += p.pct;
  }
  return out;
}
