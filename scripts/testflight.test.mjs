import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const SCRIPT = fileURLToPath(new URL("archive-ios-testflight.sh", import.meta.url));
const LIMIT =
  "Anvil.xcodeproj: error: Choose a certificate to revoke. Your account has reached the maximum number of certificates. To create a new one, you must choose a certificate to revoke.";
const FAKES = {
  swift: `echo made >> "$FAKE/tokens"
echo "token-$(grep -c made "$FAKE/tokens")"
`,
  security: `case "$1" in
  create-keychain) : > "\${!#}" ;;
  delete-keychain) rm "$2" ;;
  find-certificate)
    [ -f "\${!#}" ]
    if [ "\${FAIL_LOOKUP:-}" = partial ]; then sed '/END CERTIFICATE/q' "$FAKE/made.pem"; fi
    if [ -n "\${FAIL_LOOKUP:-}" ]; then echo "security: lookup failed" >&2; exit 1; fi
    [ ! -f "$FAKE/archived" ] || cat "$FAKE/made.pem" ;;
  default-keychain | list-keychains) echo '"/login.keychain-db"' ;;
esac
`,
  xcodebuild: `step=archive
[ "$1" != -exportArchive ] || step=export
[ "$step" != archive ] || touch "$FAKE/archived"
if [ "$step" = "\${FAIL_STEP:-}" ]; then echo "\${FAIL_TEXT:-error: $step went wrong}"; exit 65; fi
`,
  curl: `url="" method=GET out=/dev/stdout token=""
while [ "$#" -gt 0 ]; do
  case "$1" in
    https://*) url=$1 ;;
    -X) method=$2; shift ;;
    -o) out=$2; shift ;;
    -H) case "$2" in *Bearer*) token=\${2##* } ;; esac; shift ;;
  esac
  shift
done
reply="$FAKE/reply.json"
case "$url" in
  */certificates*)
    echo "$method $token \${url##*/v1/}" >> "$FAKE/calls"
    if [ "$method $token" = "\${FAIL_CALL:-}" ]; then echo 'curl: (22) error: 500' >&2; exit 22; fi
    if [ "$method" = DELETE ]; then exit 0; fi
    reply="$FAKE/before.json"
    [ ! -f "$FAKE/archived" ] || reply="$FAKE/after.json" ;;
esac
cat "$reply" > "$out"
`,
};

const run = (cmd, args, options = {}) => spawnSync(cmd, args, { encoding: "utf8", ...options });
const cert = (id, certificateType, serialNumber) => ({
  id,
  type: "certificates",
  attributes: { certificateType, serialNumber },
});

function fixture(t) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "anvil-ui-testflight-"));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const write = (name, text, mode = 0o644) => fs.writeFileSync(path.join(root, name), text, { mode });
  const pem = (name, serial) => {
    const made = run("openssl", [
      "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout", path.join(root, "key.pem"),
      "-subj", `/CN=${name}`, "-set_serial", `0x${serial}`, "-days", "2",
    ]);
    assert.equal(made.status, 0, made.stderr);
    return made.stdout;
  };
  fs.mkdirSync(path.join(root, "bin"));
  fs.mkdirSync(path.join(root, "scripts"));
  fs.copyFileSync(SCRIPT, path.join(root, "scripts/archive.sh"));
  for (const [name, body] of Object.entries(FAKES)) {
    write(`bin/${name}`, `#!/usr/bin/env bash\nset -euo pipefail\n${body}`, 0o755);
  }
  const before = [cert("OLD", "DEVELOPMENT", "DEF34"), cert("DIST", "DISTRIBUTION", "FED56")];
  const after = [
    ...before,
    cert("MADE", "DEVELOPMENT", "abc12"),
    cert("NEWDIST", "DISTRIBUTION", "CDE78"),
    cert("OTHER", "DEVELOPMENT", "BCD90"),
  ];
  write("before.json", JSON.stringify({ data: before }));
  write("after.json", JSON.stringify({ data: after }));
  write(
    "made.pem",
    pem("Apple Development: Created via API (A1)", "0ABC12") +
      pem("Apple Development: Created via API (B2)", "0DEF34") +
      pem("Apple Distribution: Example (C3)", "0FED56") +
      pem("Apple Distribution: Example (D4)", "0CDE78"),
  );
  const app = { identifier: "com.example.app", bundleId: "com.example.app", seedId: "TEAM", version: "7" };
  write("reply.json", JSON.stringify({ data: [{ id: "app", attributes: app }] }));
  return (env = {}) => {
    for (const name of ["tokens", "calls", "archived"]) fs.rmSync(path.join(root, name), { force: true });
    const out = run("bash", [path.join(root, "scripts/archive.sh"), "--skip-ffi"], {
      cwd: root,
      env: {
        ...process.env,
        PATH: `${path.join(root, "bin")}:${process.env.PATH}`,
        FAKE: root,
        GITHUB_ACTIONS: "true",
        DEVELOPMENT_TEAM: "",
        PRODUCT_BUNDLE_IDENTIFIER: "com.example.app",
        ASC_KEY_ID: "k",
        ASC_ISSUER_ID: "i",
        ASC_KEY_P8: "-----BEGIN",
        TESTFLIGHT_UPLOAD: "true",
        ...env,
      },
    });
    const log = path.join(root, "calls");
    const calls = fs.existsSync(log) ? fs.readFileSync(log, "utf8").trim().split("\n") : [];
    return { ...out, calls, deleted: calls.filter((call) => call.startsWith("DELETE")) };
  };
}

const ready = ["openssl", "jq"].every((tool) => !run(tool, ["--version"]).error);
const testflightTest = (name, body) => test(name, { skip: ready ? false : "needs openssl and jq" }, body);

testflightTest("a TestFlight run revokes only the development certificate it made, also after a failure", (t) => {
  const go = fixture(t);
  for (const [env, status] of [[{}, 0], [{ FAIL_STEP: "archive" }, 65], [{ FAIL_STEP: "export" }, 65]]) {
    const out = go(env);
    assert.equal(out.status, status, out.stderr);
    assert.deepEqual(out.deleted, ["DELETE token-2 certificates/MADE"]);
    assert.match(out.stdout, /Revoked development certificate MADE/);
    assert.doesNotMatch(out.stderr, /warning:/);
  }
  const local = go({ GITHUB_ACTIONS: "" });
  assert.equal(local.status, 0, local.stderr);
  assert.deepEqual(local.calls, []);
});

testflightTest("a failed certificate list or revoke warns and keeps the exit code of the TestFlight run", (t) => {
  const go = fixture(t);
  for (const [call, deletes, warning] of [
    ["GET token-1", 0, /could not be read before the archive, so this run revokes none/],
    ["GET token-2", 0, /Could not look up the development certificate/],
    ["DELETE token-2", 1, /Could not revoke development certificate MADE/],
  ]) {
    for (const [step, status] of [["", 0], ["archive", 65]]) {
      const out = go({ FAIL_CALL: call, FAIL_STEP: step });
      assert.equal(out.status, status, out.stderr);
      assert.equal(out.deleted.length, deletes);
      assert.match(out.stderr, warning);
      if (step) assert.match(out.stdout, /archive went wrong/);
      else assert.match(out.stdout, /Uploaded Anvil \(8\) to TestFlight/);
    }
  }
});

testflightTest("a failed keychain lookup warns, revokes nothing and keeps the exit code of the TestFlight run", (t) => {
  const go = fixture(t);
  for (const lookup of ["empty", "partial"]) {
    for (const [step, status] of [["", 0], ["archive", 65]]) {
      const out = go({ FAIL_LOOKUP: lookup, FAIL_STEP: step });
      assert.equal(out.status, status, out.stderr);
      assert.deepEqual(out.deleted, []);
      assert.match(out.stderr, /warning: Could not look up the development certificate/);
      assert.doesNotMatch(out.stdout, /nothing to revoke/);
    }
  }
});

testflightTest("the certificate limit gets its own hint, not the API key one", (t) => {
  const go = fixture(t);
  const missing = 'Anvil.xcodeproj: error: No signing certificate "iOS Development" found';
  const limit = go({ FAIL_STEP: "archive", FAIL_TEXT: `${LIMIT}\n${missing}` });
  assert.equal(limit.status, 65, limit.stderr);
  assert.match(limit.stderr, /Revoke old development certificates marked "Created via API" at https:\/\/developer\.apple\.com/);
  assert.doesNotMatch(limit.stderr, /Admin role/);
  const key = go({ FAIL_STEP: "export", FAIL_TEXT: "error: exportArchive: Cloud signing permission error" });
  assert.match(key.stderr, /Admin role/);
  assert.doesNotMatch(key.stderr, /no room for another certificate/);
});

test("TestFlight builds with the newest released Xcode 27, never a prerelease behind a plain link", (t) => {
  const file = fileURLToPath(new URL("../.github/workflows/testflight.yml", import.meta.url));
  const workflow = fs.readFileSync(file, "utf8");
  assert.match(workflow, /^    runs-on: xcode-27$/m);
  const [, block] = workflow.match(/- name: Select Xcode\n        run: \|\n([\s\S]*?)\n      - name:/);
  const step = block.replace(/^ {10}/gm, "");
  const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "anvil-xcode-")));
  t.after(() => fs.rmSync(root, { recursive: true }));
  const pick = (apps) => {
    const dir = fs.mkdtempSync(path.join(root, "apps-"));
    const env = path.join(dir, "env");
    for (const [name, target] of apps) {
      if (target) fs.symlinkSync(target, path.join(dir, name));
      else fs.mkdirSync(path.join(dir, name, "Contents/Developer"), { recursive: true });
    }
    const script = `xcodebuild() { :; }\n${step.replaceAll("/Applications", dir)}`;
    const run = spawnSync("bash", ["-e", "-c", script], {
      encoding: "utf8",
      env: { ...process.env, GITHUB_ENV: env },
    });
    return run.status === 0
      ? fs.readFileSync(env, "utf8").trim().replace(`DEVELOPER_DIR=${dir}/`, "")
      : run.stdout;
  };
  const prerelease = [
    ["Xcode_27.3_Release_Candidate.app"],
    ["Xcode_27.3.app", "Xcode_27.3_Release_Candidate.app"],
  ];
  const released = [["Xcode_27.app"], ["Xcode_27.1.app"], ["Xcode.app", "Xcode_27.1.app"], ["Xcode_27.2.app"]];
  assert.equal(pick([...released, ...prerelease]), "Xcode_27.2.app/Contents/Developer");
  assert.match(pick(prerelease), /only prerelease Xcodes installed/);
  assert.match(pick([]), /no Xcode installed/);
  assert.match(pick([["Xcode.app", "Xcode_gone.app"]]), /no Xcode installed/);
});
