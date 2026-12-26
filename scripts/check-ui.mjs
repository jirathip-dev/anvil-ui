// Static checks for dist/: CSP & index.html hygiene, generated WASM + wasm-bindgen glue integrity,
// zero hand-written JS SPA modules, PWA manifest/icons, and scheme token parity. Exits non-zero on any finding.

import fs from "node:fs";
import path from "node:path";
import { execFileSync } from "node:child_process";
import { pathToFileURL } from "node:url";
import { checkLogo } from "./logo.mjs";

const root = process.cwd();
const rel = (p) => path.relative(root, p).split(path.sep).join("/");
const problems = [];
const fail = (file, msg) => problems.push(`${file}: ${msg}`);

const TOKENS = [
  "--bg",
  "--card",
  "--edge",
  "--line",
  "--scrim",
  "--fg",
  "--mute",
  "--l",
  "--link",
  "--g",
  "--a",
  "--r",
  "--p",
  "--c",
  "--open",
  "--check",
  "--lift-a",
  "--lift-b",
  "--add-bg",
  "--add-em",
  "--del-bg",
  "--del-em",
  "--hl",
  "--kw",
  "--ty",
  "--st",
  "--nu",
  "--mc",
];

const RETIRED_JS_PATHS = [
  "dist/@/lib",
  "dist/@/api",
  "dist/@/store",
  "dist/@/views",
  "dist/@/app.js",
  "dist/@/app.bundle.js",
  "scripts/bundle-ui.mjs",
];

const WASM_GLUE_REL = "dist/@/anvil_web.js";
const WASM_BIN_REL = "dist/@/anvil_web_bg.wasm";

function walk(dir) {
  const out = [];
  for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, e.name);
    if (e.isDirectory()) out.push(...walk(p));
    else out.push(p);
  }
  return out;
}

// ---------- PWA: manifest, icons, index.html head ----------

// Width and height from a PNG's IHDR chunk, or null if buf isn't a PNG.
export function pngSize(buf) {
  const sig = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
  if (buf.length < 24 || sig.some((b, i) => buf[i] !== b) || buf.toString("latin1", 12, 16) !== "IHDR") return null;
  return { width: buf.readUInt32BE(16), height: buf.readUInt32BE(20) };
}

// Checks the installable-app wiring under root; returns ["file: problem", ...].
export function checkPwa(rootDir) {
  const out = [];
  const dist = path.join(rootDir, "dist");
  const file = (ref) => path.join(dist, ref);
  const html = fs.readFileSync(path.join(dist, "index.html"), "utf8");
  const tags = [...html.matchAll(/<(?:link|meta)\b[^>]*>/g)].map(([t]) =>
    Object.fromEntries([...t.matchAll(/([\w-]+)="([^"]*)"/g)].map(([, k, v]) => [k, v])),
  );
  const link = (relName) => tags.filter((t) => t.rel === relName);
  const meta = (name) => tags.find((t) => t.name === name)?.content;
  const mf = link("manifest")[0]?.href;
  if (!mf) out.push('dist/index.html: missing <link rel="manifest">');
  if (!link("icon").some((t) => t.href?.endsWith(".svg"))) out.push('dist/index.html: missing SVG <link rel="icon">');
  const touch = link("apple-touch-icon")[0]?.href;
  if (!touch) out.push('dist/index.html: missing <link rel="apple-touch-icon">');
  else if (fs.existsSync(file(touch))) {
    const s = pngSize(fs.readFileSync(file(touch)));
    if (!s || s.width !== 180 || s.height !== 180) out.push(`dist/index.html: apple-touch-icon ${touch} must be a 180x180 PNG`);
  }
  if (meta("apple-mobile-web-app-capable") !== "yes") out.push('dist/index.html: missing <meta name="apple-mobile-web-app-capable" content="yes">');
  if (!/^#[0-9a-fA-F]{3,8}$/.test(meta("theme-color") ?? "")) out.push('dist/index.html: missing <meta name="theme-color">');
  // black-translucent draws white status-bar text over the page; light schemes make it unreadable, and iOS fixes it at install.
  if (meta("apple-mobile-web-app-status-bar-style") !== "default") {
    out.push('dist/index.html: apple-mobile-web-app-status-bar-style must be "default" (light schemes)');
  }
  if (!mf || !fs.existsSync(file(mf))) return out;

  const where = `dist${mf}`;
  let m;
  try {
    m = JSON.parse(fs.readFileSync(file(mf), "utf8"));
  } catch (err) {
    return [...out, `${where}: invalid JSON (${err.message})`];
  }
  if (m.display !== "standalone") out.push(`${where}: display must be "standalone"`);
  if (m.start_url !== "/" || m.scope !== "/") out.push(`${where}: start_url and scope must be "/"`);
  if (!m.name || !m.short_name) out.push(`${where}: name and short_name are required`);
  for (const k of ["theme_color", "background_color"]) {
    if (!/^#[0-9a-fA-F]{3,8}$/.test(m[k] ?? "")) out.push(`${where}: ${k} must be a hex colour`);
  }
  const icons = [...(m.icons || []), ...(m.shortcuts || []).flatMap((s) => s.icons || [])];
  for (const s of m.shortcuts || []) {
    if (!s.name || typeof s.url !== "string" || !s.url.startsWith("/")) out.push(`${where}: shortcut needs a name and a same-origin url`);
  }
  for (const icon of icons) {
    const src = icon.src || "";
    if (!src.startsWith("/@/")) {
      out.push(`${where}: icon ${src} must live under /@/`);
      continue;
    }
    if (!fs.existsSync(file(src))) {
      out.push(`${where}: missing icon ${src}`);
      continue;
    }
    if (!src.endsWith(".png")) continue;
    const s = pngSize(fs.readFileSync(file(src)));
    if (!s) out.push(`${where}: ${src} is not a PNG`);
    else if (icon.sizes !== `${s.width}x${s.height}`) out.push(`${where}: ${src} is ${s.width}x${s.height}, manifest says ${icon.sizes}`);
  }
  const has = (n, purpose = "any") =>
    (m.icons || []).some((i) => i.sizes === `${n}x${n}` && i.type === "image/png" && (i.purpose || "any").split(" ").includes(purpose));
  if (!has(192) || !has(512)) out.push(`${where}: needs 192x192 and 512x512 PNG icons`);
  if (!has(512, "maskable")) out.push(`${where}: needs a 512x512 maskable PNG icon`);
  const anySrc = new Set((m.icons || []).filter((i) => (i.purpose || "any").split(" ").includes("any")).map((i) => i.src));
  for (const i of m.icons || []) {
    if ((i.purpose || "").split(" ").includes("maskable") && anySrc.has(i.src)) {
      out.push(`${where}: maskable icon ${i.src} is also an "any" icon; give it a padded render`);
    }
  }
  return out;
}

// ---------- schemes ----------

function checkSchemes(dist) {
  const dir = path.join(dist, "@/schemes");
  const variants = {};
  for (const f of fs.readdirSync(dir)) {
    const json = JSON.parse(fs.readFileSync(path.join(dir, f), "utf8"));
    const list = json.schemes ? Object.entries(json.schemes) : [["", json]];
    for (const [v, s] of list) {
      variants[`${f}${v ? `:${v}` : ""}`] = s;
      for (const t of TOKENS) {
        if (!/^#[0-9a-fA-F]{3,8}$/.test(s.tokens?.[t] ?? "")) fail(`dist/@/schemes/${f}`, `${v || "scheme"} missing colour ${t}`);
      }
    }
  }
  // app.css carries clean dark/light as first-paint fallback; they must match clean.json.
  const appCss = fs.readFileSync(path.join(dist, "@/app.css"), "utf8");
  const blocks = [...appCss.matchAll(/:root\{color-scheme:(dark|light);([^}]*)\}/g)];
  for (const [, mode, body] of blocks) {
    const want = variants[`clean.json:${mode}`]?.tokens || {};
    const got = Object.fromEntries(body.split(";").map((d) => d.split(":")));
    for (const t of TOKENS) {
      if (got[t] !== want[t]) fail("dist/@/app.css", `fallback ${mode} ${t} is ${got[t]}, clean.json has ${want[t]}`);
    }
  }
  if (blocks.length !== 2) fail("dist/@/app.css", "expected clean dark and light fallback token blocks");
}

// ---------- code typography ----------

function parseTopLevelCssRules(css) {
  const clean = css.replace(/\/\*[\s\S]*?\*\//g, "");
  const rules = [];
  let i = 0;
  let order = 0;
  while (i < clean.length) {
    while (i < clean.length && /\s/.test(clean[i])) i += 1;
    if (i >= clean.length) break;
    const open = clean.indexOf("{", i);
    if (open === -1) break;
    const header = clean.slice(i, open).trim();
    let depth = 1;
    let j = open + 1;
    while (j < clean.length && depth > 0) {
      if (clean[j] === "{") depth += 1;
      else if (clean[j] === "}") depth -= 1;
      j += 1;
    }
    const body = clean.slice(open + 1, j - 1);
    i = j;
    if (header.startsWith("@")) continue;
    const decls = body
      .split(";")
      .map((d) => {
        const idx = d.indexOf(":");
        return idx === -1 ? null : [d.slice(0, idx).trim().toLowerCase(), d.slice(idx + 1).trim()];
      })
      .filter(Boolean);
    for (const sel of header.split(",").map((s) => s.trim()).filter(Boolean)) {
      rules.push({ sel, decls, order: order++ });
    }
  }
  return rules;
}

function matchCompound(compound, el) {
  if (/[:[\]]/.test(compound)) return false;
  const parts = compound.split(".");
  const tag = parts[0];
  if (tag && tag !== "*" && tag.toLowerCase() !== el.tag) return false;
  const classes = parts.slice(1);
  return classes.every((c) => el.classes.includes(c));
}

function selectorMatches(sel, chain) {
  const tokens = sel.replace(/\s*>\s*/g, " > ").trim().split(/\s+/);
  let elIdx = chain.length - 1;
  let tokIdx = tokens.length - 1;
  if (!matchCompound(tokens[tokIdx], chain[elIdx])) return false;
  tokIdx -= 1;
  elIdx -= 1;
  while (tokIdx >= 0) {
    const direct = tokens[tokIdx] === ">";
    if (direct) tokIdx -= 1;
    if (tokIdx < 0 || elIdx < 0) return false;
    if (direct) {
      if (!matchCompound(tokens[tokIdx], chain[elIdx])) return false;
      elIdx -= 1;
    } else {
      while (elIdx >= 0 && !matchCompound(tokens[tokIdx], chain[elIdx])) elIdx -= 1;
      if (elIdx < 0) return false;
      elIdx -= 1;
    }
    tokIdx -= 1;
  }
  return true;
}

function selectorSpecificity(sel) {
  let ids = 0;
  let cls = 0;
  let tags = 0;
  for (const part of sel.replace(/\s*>\s*/g, " ").trim().split(/\s+/)) {
    if (!part || part === "*") continue;
    ids += (part.match(/#[\w-]+/g) || []).length;
    cls += (part.match(/\.[\w-]+/g) || []).length;
    const tag = part.split(/[.#]/)[0];
    if (tag && tag !== "*") tags += 1;
  }
  return [ids, cls, tags];
}

function compareWinner(a, b) {
  for (let k = 0; k < 4; k += 1) {
    if (a[k] !== b[k]) return a[k] - b[k];
  }
  return 0;
}

function resolveFontFamily(rules, chain) {
  let winner = null;
  for (const rule of rules) {
    if (!selectorMatches(rule.sel, chain)) continue;
    let declVal = null;
    for (const [prop, val] of rule.decls) {
      if (prop === "font-family" || prop === "font") declVal = val;
    }
    if (declVal === null) continue;
    const key = [...selectorSpecificity(rule.sel), rule.order];
    if (!winner || compareWinner(key, winner.key) >= 0) winner = { key, val: declVal };
  }
  if (!winner || /^inherit\b/i.test(winner.val)) {
    return chain.length > 1 ? resolveFontFamily(rules, chain.slice(0, -1)) : "";
  }
  return winner.val;
}

// Contrast is checked on palette colours, so text must be drawn at full strength. Only controls that are
// switched off, chart fills and the pulsing check icon may fade. 0 hides an element and 1 shows it.
const MAY_FADE = new Set(["button[disabled]", ".k-o", "@keyframes pulse 50%"]);

export function checkTextOpacity(css) {
  const flat = css
    .replace(/\/\*[\s\S]*?\*\//g, "")
    .replace(/(@keyframes\s+[\w-]+)\s*\{((?:[^{}]*\{[^{}]*\})*)[^{}]*\}/g, (_, name, steps) =>
      steps.replace(/([^{}]+)\{/g, (_step, at) => at.split(",").map((s) => `${name} ${s.trim()}`).join(",") + "{"),
    );
  const out = [];
  for (const [, header, body] of flat.matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
    for (const [, value] of body.matchAll(/(?:^|;)\s*opacity\s*:\s*([^;]+)/gi)) {
      if (/^(?:0|1|0%|100%)$/.test(value.trim())) continue;
      for (const sel of header.split(",").map((s) => s.trim().replace(/\s+/g, " "))) {
        if (!MAY_FADE.has(sel)) out.push(`dist/@/app.css: ${sel} fades its text with opacity:${value.trim()}; use a palette colour`);
      }
    }
  }
  return out;
}

export function checkCodeFonts(rootDir) {
  const appCss = fs.readFileSync(path.join(rootDir, "dist/@/app.css"), "utf8");
  const rules = parseTopLevelCssRules(appCss);
  const body = { tag: "body", classes: [] };
  const targets = [
    ["table.code", [body, { tag: "table", classes: ["code"] }]],
    ["table.code td", [body, { tag: "table", classes: ["code"] }, { tag: "td", classes: [] }]],
    ["table.diff", [body, { tag: "table", classes: ["diff"] }]],
    [".row.hit code", [body, { tag: "a", classes: ["row", "hit", "line"] }, { tag: "code", classes: [] }]],
    [".row.hit .ln", [body, { tag: "a", classes: ["row", "hit", "line"] }, { tag: "span", classes: ["ln"] }]],
    ["code", [body, { tag: "code", classes: [] }]],
    ["pre", [body, { tag: "pre", classes: [] }]],
    ["kbd", [body, { tag: "kbd", classes: [] }]],
    [".sha", [body, { tag: "span", classes: ["sha"] }]],
  ];
  const out = [];
  for (const [label, chain] of targets) {
    const resolved = resolveFontFamily(rules, chain);
    if (!/\bmonospace\b/i.test(resolved)) {
      out.push(`dist/@/app.css: ${label} must resolve to a monospace font (got "${resolved || "unset"}")`);
    }
  }
  return out;
}

// Web views and the shared client formatters must keep every short SHA out of body-font text so
// surfaces can render it inside a `.sha` element (monospace under the system-ui body font). Flag
// `short_sha` output (direct or via a `let` binding) flattened into a `format!` string, or borrowed
// (`&short_sha(..)`) into another string-building call such as `format_num_tail`.
function balancedArgs(src, open) {
  let depth = 0;
  for (let i = open; i < src.length; i++) {
    if (src[i] === "(") depth++;
    else if (src[i] === ")" && --depth === 0) return src.slice(open + 1, i);
  }
  return src.slice(open + 1);
}

export function checkShaMarkupSource(file, src) {
  const code = src.replace(/\/\/.*$/gm, "");
  const bound = [...code.matchAll(/let\s+(\w+)\s*=[^;]*\bshort_sha\b[^;]*;/g)].map((m) => m[1]);
  const out = [];
  for (const m of code.matchAll(/&\s*short_sha\s*\(/g)) {
    const line = code.slice(0, m.index).split("\n").length;
    out.push(`${file}:${line}: short SHA borrowed into a string-building call; expose it separately and render it in <span class="sha">`);
  }
  for (const m of code.matchAll(/\bformat!\s*\(/g)) {
    const args = balancedArgs(code, m.index + m[0].length - 1);
    const leaked = /\bshort_sha\b/.test(args)
      ? "short_sha"
      : bound.find((name) => new RegExp(`\\{${name}\\}|[,(]\\s*${name}\\b(?!\\s*\\.)`).test(args));
    if (leaked) {
      const line = code.slice(0, m.index).split("\n").length;
      out.push(`${file}:${line}: short SHA (${leaked}) inside format!; render it in <span class="sha"> instead`);
    }
  }
  return out;
}

// Shared client formatters whose output the surfaces render as body text (e.g. `describe_event`).
const SHA_FORMATTER_SOURCES = ["crates/anvil-client/src/fmt.rs"];

export function checkShaMarkup(rootDir) {
  const web = walk(path.join(rootDir, "crates/anvil-web/src")).filter((f) => f.endsWith(".rs"));
  const shared = SHA_FORMATTER_SOURCES.map((f) => path.join(rootDir, f));
  return [...web, ...shared].flatMap((f) =>
    checkShaMarkupSource(path.relative(rootDir, f), fs.readFileSync(f, "utf8")),
  );
}

// The Search action on the full Search page focuses the page's own query field instead of opening
// a redundant search sheet (issue #66). Keep `PAGE_SEARCH_INPUT` in `state.rs` in sync with the
// `data-search` attribute `SearchView` renders, or the focus silently misses.
export function checkPageSearchFocus(rootDir) {
  const stateRel = "crates/anvil-web/src/state.rs";
  const viewRel = "crates/anvil-web/src/views/search.rs";
  const state = fs.readFileSync(path.join(rootDir, stateRel), "utf8");
  const view = fs.readFileSync(path.join(rootDir, viewRel), "utf8");
  const m = state.match(/PAGE_SEARCH_INPUT:\s*&str\s*=\s*"main input\[data-search=\\"(\w+)\\"\]"/);
  if (!m) return [`${stateRel}: PAGE_SEARCH_INPUT must select "main input[data-search=\\"<kind>\\"]"`];
  if (!view.includes(`data-search="${m[1]}"`)) {
    return [`${viewRel}: SearchView must render data-search="${m[1]}" (targeted by PAGE_SEARCH_INPUT)`];
  }
  if (!/KeyAction::Search\s*=>\s*self\.trigger_search\(\)/.test(state)) {
    return [`${stateRel}: KeyAction::Search must route through trigger_search() so the Search page focuses its field`];
  }
  return [];
}

// iOS uses system type for ordinary titles and prose and reserves `.anvilMono` for technical data
// (issue #66). Flag `.anvilMono` applied directly to a title/summary/Markdown prose `Text`, or to
// the stack that directly contains one.
const IOS_PROSE_TEXT = /Text\((?:\w+\.)?(?:title|summary)\)|Text\(attributed\)/g;
// Views whose attributed text is source code (diff lines), which stays monospace.
const IOS_CODE_VIEWS = new Set(["DiffViewerView.swift"]);

function modifiersAfter(src, from) {
  const rest = src.slice(from);
  const m = rest.match(/^(?:\s*\n?\s*\.[^\n]*)*/);
  return m ? m[0] : "";
}

function enclosingBlockEnd(src, from) {
  let depth = 0;
  for (let i = from; i < src.length; i++) {
    if (src[i] === "{") depth++;
    else if (src[i] === "}" && --depth < 0) return i + 1;
  }
  return src.length;
}

export function checkIosProseFontsSource(file, src) {
  const code = src.replace(/\/\/.*$/gm, "");
  const out = [];
  for (const m of code.matchAll(IOS_PROSE_TEXT)) {
    const own = modifiersAfter(code, m.index + m[0].length);
    const container = modifiersAfter(code, enclosingBlockEnd(code, m.index + m[0].length));
    if (/\.anvilMono\(/.test(own) || /^\s*\.anvilMono\(/.test(container)) {
      const line = code.slice(0, m.index).split("\n").length;
      out.push(`${file}:${line}: ${m[0]} must use system type, not .anvilMono (reserve monospace for technical data)`);
    }
  }
  return out;
}

export function checkIosProseFonts(rootDir) {
  const dir = path.join(rootDir, "apple/AnvilUI/Sources");
  if (!fs.existsSync(dir)) return [];
  return walk(dir)
    .filter((f) => f.endsWith(".swift") && !IOS_CODE_VIEWS.has(path.basename(f)))
    .flatMap((f) => checkIosProseFontsSource(path.relative(rootDir, f), fs.readFileSync(f, "utf8")));
}

// ---------- run ----------

function main() {
  const dist = path.join(root, "dist");
  const html = fs.readFileSync(path.join(dist, "index.html"), "utf8");
  if (!html.includes("<title>anvil")) fail("dist/index.html", "must include <title>anvil");
  if (/<script(?![^>]*\bsrc=)[^>]*>/i.test(html)) fail("dist/index.html", "inline <script> (CSP default-src 'self')");
  if (/\son[a-z]+\s*=/i.test(html)) fail("dist/index.html", "inline event handler");
  if (/<style[\s>]/i.test(html) || /\sstyle\s*=/i.test(html)) fail("dist/index.html", "inline <style> or style= (CSP default-src 'self')");
  for (const [, ref] of html.matchAll(/(?:src|href)="([^"]+)"/g)) {
    if (/^(https?:)?\/\//.test(ref)) fail("dist/index.html", `external reference ${ref}`);
    else if (!fs.existsSync(path.join(dist, ref))) fail("dist/index.html", `missing ${ref}`);
    else if (!ref.startsWith("/@/")) fail("dist/index.html", `asset ${ref} must live under /@/`);
  }
  if (!html.includes('src="/@/anvil_web.js"')) {
    fail("dist/index.html", 'must load the generated wasm-bindgen module src="/@/anvil_web.js"');
  }
  for (const p of checkPwa(root)) problems.push(p);
  for (const p of checkLogo(root)) problems.push(p);

  if (fs.existsSync(path.join(root, "package.json"))) {
    const pkg = JSON.parse(fs.readFileSync(path.join(root, "package.json"), "utf8"));
    if (pkg.dependencies && Object.keys(pkg.dependencies).length) fail("package.json", "runtime dependencies are not allowed");
  }

  // Ensure all retired vanilla JS SPA modules are gone.
  for (const retired of RETIRED_JS_PATHS) {
    if (fs.existsSync(path.join(root, retired))) {
      fail(retired, "retired vanilla JS SPA artifact must not exist (replaced by crates/anvil-web WASM)");
    }
  }

  // Only the single generated wasm-bindgen glue file may exist as .js under dist/.
  const jsFiles = walk(dist).filter((f) => f.endsWith(".js"));
  for (const full of jsFiles) {
    const file = rel(full);
    if (file !== WASM_GLUE_REL) {
      fail(file, `unexpected JS file in dist/ (only generated ${WASM_GLUE_REL} is allowed)`);
      continue;
    }
    try {
      execFileSync(process.execPath, ["--check", full], { stdio: "pipe" });
    } catch (err) {
      fail(file, `syntax: ${String(err.stderr).trim().split("\n").slice(0, 3).join(" ")}`);
    }
  }
  if (!fs.existsSync(path.join(root, WASM_GLUE_REL))) {
    fail(WASM_GLUE_REL, "missing wasm-bindgen glue; run `./scripts/build-web.sh`");
  }

  // Verify the compiled WASM binary exists and starts with the \0asm magic header.
  const wasmPath = path.join(root, WASM_BIN_REL);
  if (!fs.existsSync(wasmPath)) {
    fail(WASM_BIN_REL, "missing compiled WASM binary; run `./scripts/build-web.sh`");
  } else {
    const hdr = fs.readFileSync(wasmPath).subarray(0, 4);
    const validMagic = hdr.length === 4 && hdr[0] === 0x00 && hdr[1] === 0x61 && hdr[2] === 0x73 && hdr[3] === 0x6d;
    if (!validMagic) fail(WASM_BIN_REL, "invalid WebAssembly magic header (expected \\0asm)");
  }

  checkSchemes(dist);
  for (const p of checkCodeFonts(root)) problems.push(p);
  for (const p of checkTextOpacity(fs.readFileSync(path.join(dist, "@/app.css"), "utf8"))) problems.push(p);
  for (const p of checkShaMarkup(root)) problems.push(p);
  for (const p of checkPageSearchFocus(root)) problems.push(p);
  for (const p of checkIosProseFonts(root)) problems.push(p);

  if (problems.length) {
    console.error(problems.map((p) => `check-ui: ${p}`).join("\n"));
    process.exit(1);
  }
  const wasmKb = Math.round(fs.statSync(wasmPath).size / 1024);
  console.log(`anvil-ui check-ui OK (wasm: ${wasmKb} KiB raw, zero hand-written JS)`);
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    main();
  } catch (err) {
    console.error(`check-ui: ${err.stack || err}`);
    process.exit(1);
  }
}
