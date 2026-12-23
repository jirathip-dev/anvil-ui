import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const SCRIPT = fileURLToPath(new URL("release.sh", import.meta.url));
const CHANGELOG = `# Changelog

## [Unreleased]

- Not yet.

## [0.2.0] - 2026-01-02

### Added

- Second.

## [0.1.0]

- First.
`;
const FAKE_GH = `#!/bin/sh
case "$1" in
  api) cat published ;;
  *) printf '%s\\n' "$*" >> gh.log ;;
esac
`;

function fixture(t) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "anvil-ui-release-"));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  const git = (...args) =>
    execFileSync("git", ["-c", "user.name=t", "-c", "user.email=t@example.test", "-c", "commit.gpgsign=false", ...args], {
      cwd: dir,
      stdio: "pipe",
    });
  const write = (name, text, mode = 0o644) => fs.writeFileSync(path.join(dir, name), text, { mode });
  const commit = (version) => {
    write("Cargo.toml", `[workspace.package]\nversion = "${version}"\n\n[other]\nversion = "9.9.9"\n`);
    git("add", "Cargo.toml");
    git("commit", "-q", "-m", version);
  };
  const moveMain = () => git("update-ref", "refs/remotes/origin/main", "HEAD");
  const run = (...args) =>
    spawnSync("bash", [SCRIPT, ...args], {
      cwd: dir,
      encoding: "utf8",
      env: { ...process.env, PATH: `${dir}:${process.env.PATH}`, REPO: "o/r" },
    });
  const refused = (args, why) => {
    const r = run(...args);
    assert.notEqual(r.status, 0, `${args} should be refused`);
    assert.match(r.stderr, why);
  };
  write("CHANGELOG.md", CHANGELOG);
  write("gh", FAKE_GH, 0o755);
  git("init", "-q");
  commit("0.2.0");
  moveMain();
  return { dir, write, commit, moveMain, run, refused };
}

test("a milestone tag must be v0.x.y, on main, the crate version and in the changelog", (t) => {
  const fx = fixture(t);
  assert.equal(fx.run("check", "v0.2.0").status, 0);
  for (const bad of ["v1.0.0", "v0.2", "v0.02.0", "v0.2.0-", "vnext"]) fx.refused(["check", bad], /is not a v0\.x\.y tag/);
  fx.refused(["check", "v0.1.0"], /the crate version is 0\.2\.0/);
  fx.commit("0.3.0");
  fx.refused(["check", "v0.3.0"], /is not on main/);
  fx.moveMain();
  fx.refused(["check", "v0.3.0"], /no notes under '## \[0\.3\.0\]'/);
});

test("the notes are only that version's changelog section", (t) => {
  const fx = fixture(t);
  assert.equal(fx.run("notes", "v0.2.0").stdout, "### Added\n\n- Second.\n");
  assert.equal(fx.run("notes", "v0.1.0").stdout, "- First.\n");
  fx.write("CHANGELOG.md", "## [0.2.0]\n\n## [0.1.0]\n\n- First.\n");
  fx.refused(["notes", "v0.2.0"], /no notes/);
});

test("the newest milestone is Latest, and builds only until there is one", (t) => {
  const fx = fixture(t);
  const builds = "2026-01-02T00:00:00Z build-2222222\n2026-01-03T00:00:00Z build-3333333\n2026-01-01T00:00:00Z build-1111111\n";
  for (const [published, want] of [
    [builds, "build-3333333"],
    [`${builds}2025-01-02T00:00:00Z v0.9.0\n2025-01-01T00:00:00Z v0.10.0\n2026-02-01T00:00:00Z v1.0.0\n`, "v0.10.0"],
  ]) {
    fx.write("published", published);
    fx.write("gh.log", "");
    const r = fx.run("latest");
    assert.equal(r.status, 0, r.stderr);
    assert.equal(fs.readFileSync(path.join(fx.dir, "gh.log"), "utf8"), `release edit ${want} -R o/r --latest\n`);
  }
  fx.write("published", "");
  fx.refused(["latest"], /no stable release/);
});
