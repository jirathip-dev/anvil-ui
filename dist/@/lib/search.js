// Code & file search results (anvil `GET /repos/{r}/search`, `GET /search`): normalise the
// response, group line matches by file, and split text into plain/hit parts for highlighting.
// The response is `{files, matches:[{path, line, text}]}`; cross-repo results carry `repo` on
// each item (or come as `{results:[{repo, files, matches}]}`). Files may be paths or objects.

const str = (v) => (typeof v === "string" ? v : "");
const lineNo = (v) => {
  const n = Number(v);
  return Number.isInteger(n) && n > 0 ? n : null;
};

// data: server JSON. repo: the repo searched (null for cross-repo). refOf(repo): default ref.
export function normalize(data, { repo = null, refOf = () => "" } = {}) {
  const files = [];
  const matches = [];
  const groups = Array.isArray(data?.results) ? data.results : [data];
  for (const g of groups) {
    if (!g || typeof g !== "object") continue;
    const gRepo = str(g.repo) || repo;
    const gRef = str(g.ref);
    const place = (it) => {
      const r = str(it?.repo) || gRepo;
      return r ? { repo: r, ref: str(it?.ref) || gRef || refOf(r) || "HEAD" } : null;
    };
    for (const f of Array.isArray(g.files) ? g.files : []) {
      const path = typeof f === "string" ? f : str(f?.path);
      const at = place(typeof f === "string" ? {} : f);
      if (path && at) files.push({ ...at, path });
    }
    for (const m of Array.isArray(g.matches) ? g.matches : []) {
      const path = str(m?.path);
      const line = lineNo(m?.line);
      const at = place(m);
      if (path && line && at) matches.push({ ...at, path, line, text: str(m.text) });
    }
  }
  return { files, matches };
}

// Line matches grouped by file, in first-seen order: [{repo, ref, path, lines:[{line, text}]}].
export function byFile(matches) {
  const out = new Map();
  for (const m of matches) {
    const k = `${m.repo}\u0000${m.ref}\u0000${m.path}`;
    if (!out.has(k)) out.set(k, { repo: m.repo, ref: m.ref, path: m.path, lines: [] });
    out.get(k).lines.push({ line: m.line, text: m.text });
  }
  return [...out.values()];
}

// Split text around case-insensitive occurrences of q: [[part, isHit], ...]. Lengths are kept,
// so joining the parts gives the text back.
export function segments(text, q) {
  const s = String(text ?? "");
  const needle = String(q ?? "").trim().toLowerCase();
  if (!needle) return [[s, false]];
  const lower = s.toLowerCase();
  // toLowerCase can change length for some characters; then offsets don't line up, so don't mark.
  if (lower.length !== s.length) return [[s, false]];
  const out = [];
  let i = 0;
  for (let j = lower.indexOf(needle); j !== -1; j = lower.indexOf(needle, i)) {
    if (j > i) out.push([s.slice(i, j), false]);
    out.push([s.slice(j, j + needle.length), true]);
    i = j + needle.length;
  }
  if (i < s.length || out.length === 0) out.push([s.slice(i), false]);
  return out;
}
