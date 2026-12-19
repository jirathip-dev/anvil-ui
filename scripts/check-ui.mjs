// Static checks for dist/: syntax, asset references, import layers (.drover/arch.toml),
// zero-dependency imports, XSS sinks, DOM/network purity, schemes. Exits non-zero on any finding.

import fs from "node:fs";
import path from "node:path";
import { execFileSync } from "node:child_process";
import { pathToFileURL } from "node:url";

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
  if (fs.existsSync(path.join(root, "package.json"))) {
    const pkg = JSON.parse(fs.readFileSync(path.join(root, "package.json"), "utf8"));
    if (pkg.dependencies && Object.keys(pkg.dependencies).length) fail("package.json", "runtime dependencies are not allowed");
  }

  const layers = parseArch(fs.readFileSync(path.join(root, ".drover/arch.toml"), "utf8"));
  const files = walk(dist).filter((f) => f.endsWith(".js"));
  for (const full of files) {
    const file = rel(full);
    try {
      execFileSync(process.execPath, ["--check", full], { stdio: "pipe" });
    } catch (err) {
      fail(file, `syntax: ${String(err.stderr).trim().split("\n").slice(0, 3).join(" ")}`);
      continue;
    }
    const src = fs.readFileSync(full, "utf8");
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

  await checkSchemes(dist);

  if (problems.length) {
    console.error(problems.map((p) => `check-ui: ${p}`).join("\n"));
    process.exit(1);
  }
  console.log(`anvil-ui check-ui OK (${files.length} modules)`);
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
