// Static checks for dist/: CSP & index.html hygiene, generated WASM + wasm-bindgen glue integrity,
// zero hand-written JS SPA modules, PWA manifest/icons, and scheme token parity. Exits non-zero on any finding.

import fs from "node:fs";
import path from "node:path";
import { execFileSync } from "node:child_process";
import { pathToFileURL } from "node:url";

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
  if (!fs.existsSync(path.join(rootDir, "assets/logo/anvil.svg"))) out.push("assets/logo/anvil.svg: master logo missing");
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
