import fs from "node:fs";
import path from "node:path";
import { execFileSync } from "node:child_process";

const root = process.cwd();
const html = fs.readFileSync(path.join(root, "dist/index.html"), "utf8");
if (!html.includes("<title>anvil")) {
  throw new Error("dist/index.html must include <title>anvil");
}
for (const file of ["dist/app.js"]) {
  const full = path.join(root, file);
  if (!fs.existsSync(full)) throw new Error(`missing ${file}`);
  execFileSync(process.execPath, ["--check", full], { stdio: "inherit" });
}
console.log("anvil-ui check-ui OK");
