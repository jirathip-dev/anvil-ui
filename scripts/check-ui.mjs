// Static checks for dist/: syntax, asset references, import layers (.drover/arch.toml),
// PWA manifest and icons, zero-dependency imports, XSS sinks, DOM/network purity, schemes. Exits non-zero on any finding.

import fs from "node:fs";
import path from "node:path";
import { execFileSync } from "node:child_process";
import { pathToFileURL } from "node:url";
import { bundle, BUNDLE_REL } from "./bundle-ui.mjs";

const root = process.cwd();
const rel = (p) => path.relative(root, p).split(path.sep).join("/");
const problems = [];
const fail = (file, msg) => problems.push(`${file}: ${msg}`);

function walk(dir) {
  const out = [];
  for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, e.name);
    if (e.isDirectory()) out.push(...walk(p));
    else out.push(p);
  }
  return out;
}

// ---------- arch.toml (only the [[layer]] name/paths/may_use shape used here) ----------

export function parseArch(text) {
  const layers = [];
  let cur = null;
  for (const raw of text.split("\n")) {
    const line = raw.replace(/#.*$/, "").trim();
    if (!line) continue;
    if (line === "[[layer]]") {
      cur = { name: "", paths: [], may_use: [] };
      layers.push(cur);
      continue;
    }
    const m = /^(\w+)\s*=\s*(.+)$/.exec(line);
    if (!m || !cur) throw new Error(`arch.toml: can't parse "${raw}"`);
    const val = JSON.parse(m[2]);
    cur[m[1]] = val;
  }
  return layers;
}

const globRe = (g) => new RegExp(`^${g.replace(/[.+^${}()|[\]\\]/g, "\\$&").replace(/\*\*/g, "\u0000").replace(/\*/g, "[^/]*").replace(/\u0000/g, ".*")}$`);

export function layerOf(layers, file) {
  return layers.find((l) => l.paths.some((g) => globRe(g).test(file)))?.name ?? null;
}

// Static and dynamic import specifiers in a module.
export function imports(src) {
  const out = [];
  const re = /(?:^|[;\n])\s*(?:import|export)\s+(?:[^'"`;]*?\s+from\s+)?["']([^"']+)["']/g;
  let m;
  while ((m = re.exec(src)) !== null) out.push(m[1]);
  if (/\bimport\s*\(/.test(src)) out.push("import()");
  return out;
}

// ---------- source rules ----------

const SINKS = [/\.innerHTML\b/, /\.outerHTML\b/, /insertAdjacentHTML/, /document\.write/, /\beval\s*\(/, /new\s+Function\s*\(/, /set(?:Timeout|Interval)\s*\(\s*["'`]/];
const IMPURE = /\b(document|window|fetch|localStorage|sessionStorage|EventSource|XMLHttpRequest|navigator|setTimeout|setInterval|requestAnimationFrame)\b/;
const DOMISH = /\b(document|window|localStorage|sessionStorage)\b/;

// Strip comments, string and template contents roughly, so rules look at code.
export function codeOnly(src) {
  return src
    .replace(/\/\*[\s\S]*?\*\//g, "")
    .replace(/(^|[^:\\])\/\/.*$/gm, "$1")
    .replace(/"(?:[^"\\\n]|\\.)*"/g, '""')
    .replace(/'(?:[^'\\\n]|\\.)*'/g, "''");
}

export function checkSource(file, src) {
  const out = [];
  const code = codeOnly(src);
  if (!file.endsWith("views/dom.js")) {
    for (const re of SINKS) if (re.test(code)) out.push(`HTML/code sink ${re} outside views/dom.js`);
  } else if (/insertAdjacentHTML|outerHTML|document\.write|\beval\s*\(/.test(code)) out.push("dom.js may only use innerHTML");
  if (/\/lib\//.test(file) && IMPURE.test(code.replace(/`[^`]*`/g, "``"))) out.push(`lib must stay pure (found ${IMPURE.exec(code)[0]})`);
  if (/\/views\//.test(file) && !file.endsWith("views/dom.js") && DOMISH.test(code.replace(/`[^`]*`/g, "``"))) out.push("views render strings; DOM access only in views/dom.js or app.js");
  // Attribute values in templates must be quoted: =${x} lets x add attributes.
  // (Only in modules that build markup; elsewhere "=${" is a URL query string.)
  if (/\bhtml`/.test(src) && /=\$\{/.test(src)) out.push("unquoted attribute interpolation (=${...})");
  if (/<[a-z][^>]*\son[a-z]+\s*=/i.test(src)) out.push("inline on* event handler attribute");
  // CSP default-src 'self' blocks inline styles from markup; set styles through CSSOM instead.
  if (/<style[\s>]|<[a-z][^>]*\sstyle\s*=/i.test(src)) out.push("inline <style> or style= attribute (CSP default-src 'self')");
  if (/allow_main/.test(code) && !file.endsWith("lib/merge.js")) out.push("allow_main may only be built in lib/merge.js");
  if (/allow_main/.test(src) && file.endsWith("lib/merge.js") && (code.match(/allow_main: true/g) || []).length !== 1) out.push("merge.js must set allow_main in exactly one place");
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
export function checkPwa(root) {
  const out = [];
  const dist = path.join(root, "dist");
  const file = (ref) => path.join(dist, ref);
  if (!fs.existsSync(path.join(root, "assets/logo/anvil.svg"))) out.push("assets/logo/anvil.svg: master logo missing");
  const html = fs.readFileSync(path.join(dist, "index.html"), "utf8");
  const tags = [...html.matchAll(/<(?:link|meta)\b[^>]*>/g)].map(([t]) => Object.fromEntries([...t.matchAll(/([\w-]+)="([^"]*)"/g)].map(([, k, v]) => [k, v])));
  const link = (rel) => tags.filter((t) => t.rel === rel);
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
  if (meta("apple-mobile-web-app-status-bar-style") !== "default") out.push('dist/index.html: apple-mobile-web-app-status-bar-style must be "default" (light schemes)');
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
  for (const k of ["theme_color", "background_color"]) if (!/^#[0-9a-fA-F]{3,8}$/.test(m[k] ?? "")) out.push(`${where}: ${k} must be a hex colour`);
  const icons = [...(m.icons || []), ...(m.shortcuts || []).flatMap((s) => s.icons || [])];
  for (const s of m.shortcuts || []) if (!s.name || typeof s.url !== "string" || !s.url.startsWith("/")) out.push(`${where}: shortcut needs a name and a same-origin url`);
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
  const has = (n, purpose = "any") => (m.icons || []).some((i) => i.sizes === `${n}x${n}` && i.type === "image/png" && (i.purpose || "any").split(" ").includes(purpose));
  if (!has(192) || !has(512)) out.push(`${where}: needs 192x192 and 512x512 PNG icons`);
  if (!has(512, "maskable")) out.push(`${where}: needs a 512x512 maskable PNG icon`);
  // A maskable icon needs its own padded render: reusing a full-bleed "any" PNG lets the mask clip the art.
  const anySrc = new Set((m.icons || []).filter((i) => (i.purpose || "any").split(" ").includes("any")).map((i) => i.src));
  for (const i of m.icons || []) if ((i.purpose || "").split(" ").includes("maskable") && anySrc.has(i.src)) out.push(`${where}: maskable icon ${i.src} is also an "any" icon; give it a padded render`);
  return out;
}

// ---------- run ----------

async function main() {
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
  if (!html.includes('src="/@/app.bundle.js"')) fail("dist/index.html", 'must load the single bundle src="/@/app.bundle.js"');
  for (const p of checkPwa(root)) problems.push(p);
  if (fs.existsSync(path.join(root, "package.json"))) {
    const pkg = JSON.parse(fs.readFileSync(path.join(root, "package.json"), "utf8"));
    if (pkg.dependencies && Object.keys(pkg.dependencies).length) fail("package.json", "runtime dependencies are not allowed");
  }

  const layers = parseArch(fs.readFileSync(path.join(root, ".drover/arch.toml"), "utf8"));
  const files = walk(dist).filter((f) => f.endsWith(".js"));
  let sawBundle = false;
  for (const full of files) {
    const file = rel(full);
    try {
      execFileSync(process.execPath, ["--check", full], { stdio: "pipe" });
    } catch (err) {
      fail(file, `syntax: ${String(err.stderr).trim().split("\n").slice(0, 3).join(" ")}`);
      continue;
    }
    const src = fs.readFileSync(full, "utf8");
    if (file === BUNDLE_REL) {
      sawBundle = true;
      const specs = imports(src);
      if (specs.length) fail(file, `bundle must be self-contained (found imports: ${specs.join(", ")})`);
      let expected;
      try {
        expected = bundle(root);
      } catch (err) {
        fail(file, `bundle build failed: ${err.message}`);
        continue;
      }
      if (src !== expected) fail(file, "out of sync with source modules; run `node scripts/bundle-ui.mjs`");
      continue;
    }
    for (const p of checkSource(file, src)) fail(file, p);
    const from = layerOf(layers, file);
    if (!from) {
      fail(file, "not in any layer of .drover/arch.toml");
      continue;
    }
    const allowed = new Set([from, ...layers.find((l) => l.name === from).may_use]);
    for (const spec of imports(src)) {
      if (!/^\.\.?\/.+\.js$/.test(spec)) {
        fail(file, `import "${spec}": only relative .js modules (no packages, URLs or dynamic import)`);
        continue;
      }
      const target = rel(path.resolve(path.dirname(full), spec));
      if (!fs.existsSync(path.join(root, target))) fail(file, `import "${spec}" not found`);
      const to = layerOf(layers, target);
      if (!allowed.has(to)) fail(file, `layer ${from} may not import ${to} (${spec})`);
    }
  }
  if (!sawBundle) fail(BUNDLE_REL, "missing bundle; run `node scripts/bundle-ui.mjs`");

  await checkSchemes(dist);

  if (problems.length) {
    console.error(problems.map((p) => `check-ui: ${p}`).join("\n"));
    process.exit(1);
  }
  console.log(`anvil-ui check-ui OK (${files.length - 1} modules + bundle)`);
}

async function checkSchemes(dist) {
  const { TOKENS } = await import(pathToFileURL(path.join(dist, "@/lib/scheme.js")).href);
  const dir = path.join(dist, "@/schemes");
  const variants = {};
  for (const f of fs.readdirSync(dir)) {
    const json = JSON.parse(fs.readFileSync(path.join(dir, f), "utf8"));
    const list = json.schemes ? Object.entries(json.schemes) : [["", json]];
    for (const [v, s] of list) {
      variants[`${f}${v ? `:${v}` : ""}`] = s;
      for (const t of TOKENS) if (!/^#[0-9a-fA-F]{3,8}$/.test(s.tokens?.[t] ?? "")) fail(`dist/@/schemes/${f}`, `${v || "scheme"} missing colour ${t}`);
    }
  }
  // app.css carries clean dark/light as first-paint fallback; they must match clean.json.
  const appCss = fs.readFileSync(path.join(dist, "@/app.css"), "utf8");
  const blocks = [...appCss.matchAll(/:root\{color-scheme:(dark|light);([^}]*)\}/g)];
  for (const [, mode, body] of blocks) {
    const want = variants[`clean.json:${mode}`]?.tokens || {};
    const got = Object.fromEntries(body.split(";").map((d) => d.split(":")));
    for (const t of TOKENS) if (got[t] !== want[t]) fail("dist/@/app.css", `fallback ${mode} ${t} is ${got[t]}, clean.json has ${want[t]}`);
  }
  if (blocks.length !== 2) fail("dist/@/app.css", "expected clean dark and light fallback token blocks");
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  main().catch((err) => {
    console.error(`check-ui: ${err.stack || err}`);
    process.exit(1);
  });
}
