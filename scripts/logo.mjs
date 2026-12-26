// Keeps every copy of the logo in step with assets/logo/, and keeps replaced logo files out of the repo.
import fs from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";

const CATALOG = "apple/AnvilApp/Resources/Assets.xcassets";

// Each copy and the file it must equal byte for byte.
const COPIES = {
  "dist/@/icon-light.svg": "assets/logo/anvil-light.svg",
  "dist/@/icon-dark.svg": "assets/logo/anvil-dark.svg",
  [`${CATALOG}/AppIconLight.appiconset/light.png`]: `${CATALOG}/AppIcon.appiconset/light.png`,
  [`${CATALOG}/AppIconDark.appiconset/dark.png`]: `${CATALOG}/AppIcon.appiconset/dark.png`,
};

// The art each icon set shows in the light and dark appearance.
const ICON_SETS = {
  AppIcon: ["light.png", "dark.png"],
  AppIconLight: ["light.png", "light.png"],
  AppIconDark: ["dark.png", "dark.png"],
};

const WEB_ICONS = ["icon-180.png", "icon-192.png", "icon-512.png", "icon-dark.svg", "icon-light.svg", "icon-maskable-512.png"];
const RETIRED_NAME = /^(g1-.*|logo-proposals\..*|favicon.*\.(png|svg|ico)|AppIcon-1024\.png)$/;
const SKIP = new Set([".git", "target", "node_modules", ".build"]);

function names(dir) {
  return fs.existsSync(dir) ? fs.readdirSync(dir).sort() : [];
}

function* files(root, dir = "") {
  for (const e of fs.readdirSync(path.join(root, dir), { withFileTypes: true })) {
    const rel = path.posix.join(dir, e.name);
    if (e.isDirectory() && !SKIP.has(e.name)) yield* files(root, rel);
    else if (e.isFile()) yield rel;
  }
}

export function checkLogo(root) {
  const out = [];
  const read = (f) => (fs.existsSync(path.join(root, f)) ? fs.readFileSync(path.join(root, f)) : null);
  const only = (dir, want) => {
    const got = names(path.join(root, dir));
    if (got.join() !== want.join()) out.push(`${dir}: expected only ${want.join(", ")}; found ${got.join(", ") || "nothing"}`);
  };
  only("assets/logo", ["anvil-dark.svg", "anvil-light.svg"]);
  for (const [copy, master] of Object.entries(COPIES)) {
    const [a, b] = [read(copy), read(master)];
    if (!a || !b || !a.equals(b)) out.push(`${copy}: must be a copy of ${master}; run scripts/icons.sh`);
  }
  const web = names(path.join(root, "dist/@")).filter((f) => /\.(png|svg|ico)$/.test(f));
  if (web.join() !== WEB_ICONS.join()) out.push(`dist/@: expected icons ${WEB_ICONS.join(", ")}; found ${web.join(", ")}`);
  const html = String(read("dist/index.html"));
  for (const mode of ["light", "dark"]) {
    const tag = html.match(new RegExp(`<link [^>]*href="/@/icon-${mode}\\.svg"[^>]*>`))?.[0] ?? "";
    if (!tag.includes('rel="icon"') || !tag.includes(`media="(prefers-color-scheme: ${mode})"`)) {
      out.push(`dist/index.html: icon-${mode}.svg must be the tab icon for prefers-color-scheme: ${mode}`);
    }
  }
  for (const [set, [light, dark]] of Object.entries(ICON_SETS)) {
    const dir = `${CATALOG}/${set}.appiconset`;
    only(dir, [...new Set(["Contents.json", light, dark])].sort());
    const images = JSON.parse(read(`${dir}/Contents.json`) ?? "{}").images ?? [];
    const art = (mode) => images.find((i) => (i.appearances?.[0]?.value ?? "light") === mode)?.filename;
    if (art("light") !== light || art("dark") !== dark) out.push(`${dir}: must show ${light} in light and ${dark} in dark`);
  }
  const project = String(read("apple/AnvilApp/Anvil.xcodeproj/project.pbxproj"));
  const swift = String(read("apple/AnvilUI/Sources/AnvilUI/Store/AppIcon.swift"));
  const built = [...project.matchAll(/ASSETCATALOG_COMPILER_ALTERNATE_APPICON_NAMES = "([^"]*)"/g)].map((m) => m[1]);
  if (built.length !== 2 || built.some((v) => v !== "AppIconLight AppIconDark")) {
    out.push("Anvil.xcodeproj: Debug and Release must both build AppIconLight and AppIconDark");
  }
  for (const name of ["AppIconLight", "AppIconDark"]) {
    if (!swift.includes(`"${name}"`)) out.push(`AppIcon.swift: must offer ${name}`);
  }
  for (const f of files(root)) {
    if (RETIRED_NAME.test(path.basename(f))) out.push(`${f}: replaced logo file must be removed`);
  }
  return out;
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  const problems = checkLogo(process.cwd());
  for (const p of problems) console.error(`logo: ${p}`);
  if (problems.length) process.exit(1);
  console.log("logo OK");
}
