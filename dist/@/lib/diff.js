// Unified diff (git diff output) -> files, hunks and numbered lines. Text is never interpreted,
// only split; views escape it when rendering.

// git C-quotes unusual paths: "caf\303\251" is UTF-8 bytes in octal, plus \n \t \" \\ and friends.
const C_ESC = { a: 7, b: 8, t: 9, n: 10, v: 11, f: 12, r: 13 };
const UTF8 = new TextDecoder();
const ENC = new TextEncoder();
function unquote(s) {
  if (!(s.length >= 2 && s.startsWith('"') && s.endsWith('"'))) return s;
  const bytes = [];
  const body = s.slice(1, -1);
  for (let i = 0; i < body.length; i++) {
    const c = body[i];
    if (c !== "\\" || i === body.length - 1) {
      bytes.push(...ENC.encode(c));
      continue;
    }
    const n = body[++i];
    const oct = /^[0-7]{3}/.exec(body.slice(i));
    if (oct) {
      bytes.push(parseInt(oct[0], 8) & 255);
      i += 2;
    } else bytes.push(C_ESC[n] ?? n.charCodeAt(0));
  }
  return UTF8.decode(new Uint8Array(bytes));
}

// "diff --git" rest -> [oldPath, newPath, prefixed]. prefixed is true for a/ b/ (git's default),
// false for --no-prefix (both halves equal, no a/ b/), null when it can't tell.
function gitPaths(rest) {
  // Both sides match (the common case, works with spaces): split in the middle.
  const half = (rest.length - 1) / 2;
  if (Number.isInteger(half) && rest[half] === " ") {
    const a = unquote(rest.slice(0, half));
    const b = unquote(rest.slice(half + 1));
    if (a.startsWith("a/") && b.startsWith("b/") && a.slice(2) === b.slice(2)) return [a.slice(2), b.slice(2), true];
    if (a === b) return [a, b, false];
  }
  const m = /^("?a\/.*?"?) ("?b\/.*"?)$/.exec(rest);
  if (m) return [unquote(m[1]).slice(2), unquote(m[2]).slice(2), true];
  return [rest, rest, null];
}

// "--- a/x" / "+++ b/x" path. Only that side's own prefix is stripped, and not at all when the
// header says the diff has no prefixes, so a real top-level "a/" or "b/" directory survives.
const stripSide = (p, side, prefixed) => {
  // A literal tab starts git's trailer; quoted paths never contain one (it is escaped as \t).
  const s = unquote(p.replace(/\t.*$/, ""));
  if (s === "/dev/null") return null;
  return prefixed !== false && s.startsWith(`${side}/`) ? s.slice(2) : s;
};

function newFile(oldPath, newPath) {
  return { oldPath, newPath, path: newPath, status: "modified", binary: false, oldMode: null, newMode: null, hunks: [], add: 0, del: 0 };
}

const HUNK = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@ ?(.*)$/;

export function parseDiff(text) {
  const files = [];
  let f = null;
  let h = null;
  let prefixed = null; // of the current file's "diff --git" header, null without one
  let o = 0;
  let n = 0;
  let leftOld = 0;
  let leftNew = 0;
  const lines = String(text ?? "").split("\n");
  if (lines.length && lines[lines.length - 1] === "") lines.pop();
  for (const raw of lines) {
    const line = raw.endsWith("\r") ? raw.slice(0, -1) : raw;
    const inHunk = h && (leftOld > 0 || leftNew > 0);
    if (inHunk) {
      const c = line[0];
      if (c === "+" ) {
        h.lines.push({ t: "+", text: line.slice(1), o: null, n: n++ });
        f.add++;
        leftNew--;
        continue;
      }
      if (c === "-") {
        h.lines.push({ t: "-", text: line.slice(1), o: o++, n: null });
        f.del++;
        leftOld--;
        continue;
      }
      if (c === " " || line === "") {
        h.lines.push({ t: " ", text: line.slice(1), o: o++, n: n++ });
        leftOld--;
        leftNew--;
        continue;
      }
      if (c === "\\") {
        h.lines.push({ t: "\\", text: line.slice(1).trim(), o: null, n: null });
        continue;
      }
      // Anything else means the hunk header lied about its length; fall through to headers.
    }
    if (h && line.startsWith("\\")) {
      h.lines.push({ t: "\\", text: line.slice(1).trim(), o: null, n: null });
      continue;
    }
    if (line.startsWith("diff --git ")) {
      const [a, b, pre] = gitPaths(line.slice(11));
      f = newFile(a, b);
      prefixed = pre;
      files.push(f);
      h = null;
      continue;
    }
    if (!f) {
      if (line.startsWith("--- ")) {
        f = newFile(null, null);
        files.push(f);
        prefixed = null;
      } else continue;
    }
    const hm = HUNK.exec(line);
    if (hm) {
      o = Number(hm[1]);
      n = Number(hm[3]);
      leftOld = hm[2] === undefined ? 1 : Number(hm[2]);
      leftNew = hm[4] === undefined ? 1 : Number(hm[4]);
      h = { header: line, oldStart: o, newStart: n, section: hm[5], lines: [] };
      f.hunks.push(h);
      continue;
    }
    if (line.startsWith("--- ")) {
      if (h) {
        f = newFile(null, null);
        files.push(f);
        h = null;
        prefixed = null;
      }
      f.oldPath = stripSide(line.slice(4), "a", prefixed);
      if (f.oldPath === null) f.status = "added";
    } else if (line.startsWith("+++ ")) {
      f.newPath = stripSide(line.slice(4), "b", prefixed);
      if (f.newPath === null) f.status = "deleted";
    } else if (line.startsWith("new file mode ")) {
      f.status = "added";
      f.newMode = line.slice(14);
    } else if (line.startsWith("deleted file mode ")) {
      f.status = "deleted";
      f.oldMode = line.slice(18);
    } else if (line.startsWith("old mode ")) f.oldMode = line.slice(9);
    else if (line.startsWith("new mode ")) f.newMode = line.slice(9);
    else if (line.startsWith("rename from ")) {
      f.oldPath = unquote(line.slice(12));
      f.status = "renamed";
    } else if (line.startsWith("rename to ")) {
      f.newPath = unquote(line.slice(10));
      f.status = "renamed";
    } else if (line.startsWith("copy from ")) {
      f.oldPath = unquote(line.slice(10));
      f.status = "copied";
    } else if (line.startsWith("copy to ")) {
      f.newPath = unquote(line.slice(8));
      f.status = "copied";
    } else if (line.startsWith("Binary files ") || line === "GIT binary patch") f.binary = true;
  }
  for (const file of files) {
    file.path = file.newPath ?? file.oldPath ?? "";
    if (file.status === "modified" && !file.hunks.length && file.oldMode && file.newMode && file.oldMode !== file.newMode) file.status = "mode";
    for (const hunk of file.hunks) markRuns(hunk.lines, (dels, adds) => pairEmphasis(dels, adds));
  }
  return files;
}

// Calls fn(dels, adds) for each run of "-" lines followed by a run of "+" lines.
function markRuns(lines, fn) {
  let i = 0;
  while (i < lines.length) {
    if (lines[i].t !== "-") {
      i++;
      continue;
    }
    const dels = [];
    while (i < lines.length && lines[i].t === "-") dels.push(lines[i++]);
    while (i < lines.length && lines[i].t === "\\") i++;
    const adds = [];
    while (i < lines.length && lines[i].t === "+") adds.push(lines[i++]);
    if (adds.length) fn(dels, adds);
  }
}

// Mark the changed middle of each paired line as [start, end) offsets, unless almost all of it changed.
export function emphasis(a, b) {
  let p = 0;
  const max = Math.min(a.length, b.length);
  while (p < max && a[p] === b[p]) p++;
  let s = 0;
  while (s < max - p && a[a.length - 1 - s] === b[b.length - 1 - s]) s++;
  const ea = [p, a.length - s];
  const eb = [p, b.length - s];
  const changed = Math.max(ea[1] - ea[0], eb[1] - eb[0]);
  if (p + s === 0 || changed > 0.7 * Math.max(a.length, b.length)) return [null, null];
  return [ea[1] > ea[0] ? ea : null, eb[1] > eb[0] ? eb : null];
}

function pairEmphasis(dels, adds) {
  const k = Math.min(dels.length, adds.length);
  for (let i = 0; i < k; i++) [dels[i].em, adds[i].em] = emphasis(dels[i].text, adds[i].text);
}

// Split view rows: [{ l, r }] where l/r are lines or null. Context lines appear on both sides.
export function splitRows(hunk) {
  const rows = [];
  const lines = hunk.lines;
  let i = 0;
  while (i < lines.length) {
    const ln = lines[i];
    if (ln.t === " ") {
      rows.push({ l: ln, r: ln });
      i++;
    } else if (ln.t === "\\") {
      rows.push({ meta: ln.text });
      i++;
    } else {
      const dels = [];
      const adds = [];
      const metas = [];
      while (i < lines.length && lines[i].t === "-") dels.push(lines[i++]);
      // "\ No newline at end of file" after the old side's last line: shown after the pairs.
      while (i < lines.length && lines[i].t === "\\") metas.push(lines[i++]);
      while (i < lines.length && lines[i].t === "+") adds.push(lines[i++]);
      for (let k = 0; k < Math.max(dels.length, adds.length); k++) rows.push({ l: dels[k] ?? null, r: adds[k] ?? null });
      for (const m of metas) rows.push({ meta: m.text });
    }
  }
  return rows;
}

export const lineCount = (file) => file.hunks.reduce((s, h) => s + h.lines.length, 0);

export function totals(files) {
  return files.reduce((t, f) => ({ add: t.add + f.add, del: t.del + f.del }), { add: 0, del: 0 });
}
