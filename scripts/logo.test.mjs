import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";
import { checkLogo } from "./logo.mjs";

const catalog = "apple/AnvilApp/Resources/Assets.xcassets";
const inputs = [
  "assets/logo",
  "dist",
  catalog,
  "apple/AnvilApp/Anvil.xcodeproj/project.pbxproj",
  "apple/AnvilUI/Sources/AnvilUI/Store/AppIcon.swift",
];

function drift(change) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "anvil-logo-"));
  try {
    for (const f of inputs) fs.cpSync(f, path.join(root, f), { recursive: true });
    assert.deepEqual(checkLogo(root), []);
    change((f) => path.join(root, f));
    return checkLogo(root).join("\n");
  } finally {
    fs.rmSync(root, { recursive: true });
  }
}

const edit = (file, from, to) => {
  const before = fs.readFileSync(file, "utf8");
  assert(before.includes(from));
  fs.writeFileSync(file, before.replace(from, to));
};

test("the repo holds only the new logo", () => assert.deepEqual(checkLogo("."), []));

test("an old logo file anywhere is found", () => {
  for (const name of ["docs/g1-icon.md", "dist/@/favicon-light.png", "assets/logo/anvil.svg", `${catalog}/AppIcon.appiconset/AppIcon-1024.png`]) {
    const found = drift((at) => {
      fs.mkdirSync(path.dirname(at(name)), { recursive: true });
      fs.writeFileSync(at(name), "old");
    });
    assert.match(found, new RegExp(path.basename(name).replaceAll(".", "\\.")));
  }
});

test("a copy that differs from the approved SVG is found", () => {
  assert.match(drift((at) => edit(at("dist/@/icon-dark.svg"), "#6b7587", "#000000")), /icon-dark\.svg: must be a copy/);
});

test("a tab icon that stops following the system is found", () => {
  assert.match(drift((at) => edit(at("dist/index.html"), ' media="(prefers-color-scheme: dark)"', "")), /prefers-color-scheme: dark/);
});

test("a fixed iPhone icon that would follow the phone is found", () => {
  const found = drift((at) => edit(at(`${catalog}/AppIconLight.appiconset/Contents.json`), '"value": "dark"', '"value": "tinted"'));
  assert.match(found, /AppIconLight\.appiconset: must show light\.png in light and light\.png in dark/);
});

test("an iPhone icon missing from one build is found", () => {
  const found = drift((at) => edit(at("apple/AnvilApp/Anvil.xcodeproj/project.pbxproj"), "AppIconLight AppIconDark", "AppIconLight"));
  assert.match(found, /Debug and Release/);
});

test("the gates run when only the logo or a document changes", () => {
  const gate = (name) => fs.readFileSync(`.gatekeeper/gates/${name}.toml`, "utf8");
  assert.match(gate("logo"), /^projects = \["crates\/\*"\]\npaths = \["\*\*"\]$/m);
  assert.match(gate("ui-checks"), /^paths = .*"assets\/\*\*"/m);
});
