// Inline PR diff comments: which diff line a comment belongs to. Anvil anchors a comment to a
// line number on one side of the diff: "old" for removed lines, "new" for added and context.

export const SIDES = ["old", "new"];

export const isInline = (c) => Boolean(c && typeof c.file_path === "string" && c.file_path && Number.isInteger(c.line) && c.line > 0 && SIDES.includes(c.side));

export const lineKey = (path, side, line) => `${side}:${line}:${path}`;

// The anchor a parsed diff line (lib/diff.js) takes, or null for "\ No newline" markers.
export function anchorOf(path, ln) {
  if (!ln || (ln.t !== "+" && ln.t !== "-" && ln.t !== " ")) return null;
  return ln.t === "-" ? { file_path: path, side: "old", line: ln.o } : { file_path: path, side: "new", line: ln.n };
}

// Inline comments grouped by lineKey, oldest first.
export function byLine(comments) {
  const out = new Map();
  for (const c of comments || []) {
    if (!isInline(c)) continue;
    const k = lineKey(c.file_path, c.side, c.line);
    if (!out.has(k)) out.set(k, []);
    out.get(k).push(c);
  }
  for (const list of out.values()) list.sort((a, b) => (a.created_at ?? 0) - (b.created_at ?? 0) || (a.id ?? 0) - (b.id ?? 0));
  return out;
}

// Draft key for the composer under one line.
export const draftKey = (repo, n, a) => `lc:${repo}#${n}:${lineKey(a.file_path, a.side, a.line)}`;
