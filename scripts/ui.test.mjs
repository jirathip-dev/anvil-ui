// Unit tests for anvil-ui. Run: node --test scripts/ui.test.mjs
import test from "node:test";
import assert from "node:assert/strict";
import http from "node:http";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import vm from "node:vm";
import zlib from "node:zlib";
import { pathToFileURL } from "node:url";

import { esc, html, join, isSafe } from "../dist/@/lib/html.js";
import { md, safeUrl } from "../dist/@/lib/md.js";
import { match, href, encPath, SECTION, hashId, needsCaps } from "../dist/@/lib/route.js";
import { step, initial, HELP, GO } from "../dist/@/lib/keys.js";
import { isProtected, mergeBody, isMergeBody } from "../dist/@/lib/merge.js";
import { parseDiff, splitRows, emphasis, totals } from "../dist/@/lib/diff.js";
import { classify, summary, sorted } from "../dist/@/lib/checks.js";
import { ago, shortSha, size } from "../dist/@/lib/fmt.js";
import { TOKENS, CHOICES, source, pick, decls, next } from "../dist/@/lib/scheme.js";
import { createClient, ApiError } from "../dist/@/api/client.js";
import { createAnvil } from "../dist/@/api/anvil.js";
import { createCaps, detect, detectStats, BASE } from "../dist/@/api/caps.js";
import { slots, pct, languages, split, normalize as statsNormalize, segments as statsSegments, SLOTS } from "../dist/@/lib/stats.js";
import { strip } from "../dist/@/views/stats.js";
import { createAnchor } from "../dist/@/lib/anchor.js";
import { normalize, byFile, segments } from "../dist/@/lib/search.js";
import { isInline, anchorOf, byLine, lineKey, draftKey } from "../dist/@/lib/comments.js";
import { createCache } from "../dist/@/store/cache.js";
import { createLive } from "../dist/@/store/live.js";
import { createPrefs, SCHEMA } from "../dist/@/store/prefs.js";
import { createDrafts } from "../dist/@/store/drafts.js";
import { VIEWS } from "../dist/@/views/index.js";
import { shell } from "../dist/@/views/shell.js";
import { mergeSheet } from "../dist/@/views/pr.js";
import { promoteSheet, promoteButton } from "../dist/@/views/promote.js";
import { settingKeys } from "../dist/@/views/settings.js";
import { PROMOTE, promotionPair, openPromotion, promotionPr } from "../dist/@/lib/promote.js";
import { parseList, showList, leakHits } from "../dist/@/lib/settings.js";
import { promote } from "../dist/@/api/promote.js";
import { resolver } from "../dist/@/views/code.js";
import { searchSheet, searchKey, SHEET_FILES, SHEET_LINES } from "../dist/@/views/search.js";
import { mount } from "../dist/@/views/dom.js";
import { parseLabels } from "../dist/@/views/issue.js";
import { cachedDefaultBranch, repoBranches, repoDefaultBranch, repoRef } from "../dist/@/views/parts.js";
import { createServer, assetPath, isBackend, isOriginForm, proxyTarget } from "./serve.mjs";
import { checkSource, imports, parseArch, layerOf, checkPwa, pngSize } from "./check-ui.mjs";
import { bundle, scanModule, BUNDLE_REL } from "./bundle-ui.mjs";

// ---------- helpers ----------

const XSS = [
  "<script>alert(1)</script>",
  "<img src=x onerror=alert(1)>",
  '"><svg onload=alert(1)>',
  "'><iframe src=javascript:alert(1)>",
  "javascript:alert(1)",
  "&#106;avascript:alert(1)",
  "`${alert(1)}`",
  "<a href=\"javascript:alert(1)\">x</a>",
  " <style>*{}</style>",
];
const H = XSS.join(" ");

const TAGS = new Set("mark a b br code del div em h1 h2 h3 h4 h5 h6 hr input kbd li main nav ol option p pre section select span strong table tbody td th thead tr ul blockquote button colgroup col header aside textarea label h1 i svg rect title".split(" "));
const ATTR = /^(data-[a-z-]+|aria-[a-z-]+|href|rel|class|id|title|value|placeholder|role|type|colspan|start|disabled|checked|selected|hidden|tabindex|autocomplete|autocapitalize|autocorrect|spellcheck|min|step|viewBox|preserveAspectRatio|x|width|height)$/;
const unent = (s) => s.replace(/&quot;/g, '"').replace(/&#39;/g, "'").replace(/&#96;/g, "`").replace(/&lt;/g, "<").replace(/&gt;/g, ">").replace(/&amp;/g, "&");

// Every tag and attribute in the markup is on the allowlist and every href is safe.
function assertInert(markup) {
  const s = String(markup);
  for (const m of s.matchAll(/<\/?([a-zA-Z][a-zA-Z0-9]*)([^>]*)>/g)) {
    const [whole, tag, attrs] = m;
    assert.ok(TAGS.has(tag.toLowerCase()), `unexpected tag <${tag}> in ${whole}`);
    const rest = attrs.replace(/\s([a-zA-Z][\w:-]*)="([^"]*)"/g, (_, name, val) => {
      assert.match(name, ATTR, `unexpected attribute ${name} in ${whole}`);
      if (name === "href") {
        const u = unent(val);
        assert.ok(!/^\s*(javascript|data|vbscript)\s*:/i.test(u), `unsafe href ${u}`);
        assert.ok(u.startsWith("/") || u.startsWith("#") || safeUrl(u) === u, `href ${u} not safe`);
      }
      return "";
    });
    assert.match(rest.replace(/\s([a-zA-Z][\w-]*)(?=\s|\/?$)/g, (_, n) => (assert.match(n, ATTR, `bare attr ${n}`), "")), /^\s*\/?$/, `junk in tag ${whole}`);
  }
}

// ---------- lib/html ----------

test("esc escapes the five HTML specials and backtick", () => {
  assert.equal(esc(`<a href="x" onclick='y'>&\``), "&lt;a href=&quot;x&quot; onclick=&#39;y&#39;&gt;&amp;&#96;");
  assert.equal(esc(null), "");
  assert.equal(esc(0), "0");
});

test("html`` escapes values, nests Safe, flattens arrays, drops null/false", () => {
  const inner = html`<b>${"<i>"}</b>`;
  const out = html`<p title="${'"x'}">${inner}${["<", html`<br>`]}${null}${false}${undefined}</p>`;
  assert.equal(out.html, '<p title="&quot;x"><b>&lt;i&gt;</b>&lt;<br></p>');
  assert.ok(isSafe(out));
});

test("Safe values can't be forged from plain objects", () => {
  const fake = { html: "<script>x</script>", toString: () => "<script>x</script>" };
  assert.equal(isSafe(fake), false);
  assert.equal(html`${fake}`.html, "&lt;script&gt;x&lt;/script&gt;");
  assert.equal(join(["<", html`<i>`], "<").html, "&lt;&lt;<i>");
});

// ---------- lib/md ----------

test("safeUrl allows http(s), mailto and relative only", () => {
  for (const ok of ["https://x.io/a?b#c", "http://x", "mailto:a@b.c", "/a/b", "a/b.md", "#L1", "../x", "?q=1"]) assert.equal(safeUrl(ok), ok, ok);
  for (const bad of ["javascript:alert(1)", "JAVASCRIPT:x", "data:text/html,x", "vbscript:x", "//evil.com", "java\tscript:x", " javascript:x", "\\\\evil", "&#106;avascript:x", "x:y", "", "file:///etc"])
    assert.equal(safeUrl(bad), null, bad);
});

test("md: a pipe line before a plain rule is a paragraph and a rule, not a table", () => {
  assert.equal(md("a | b\n---").html, "<p>a | b</p><hr>");
  assert.doesNotMatch(md("a | b\n| --- |").html, /<table/, "delimiter cells must match the header");
  assert.match(md("| a |\n|---|\n| 1 |").html, /<th>a<\/th>/, "a one-column table still works");
});

test("md renders the supported subset", () => {
  const out = md(
    "# Title\n\nSome **bold** _em_ ~~del~~ `code` and [link](https://x.io).\n\n- a\n- [x] done\n- [ ] todo\n\n1. one\n2. two\n\n> quote\n\n```js\nlet a = 1 < 2;\n```\n\n| a | b |\n|---|---|\n| 1 | `|` |\n\n---\nFixes #12 at abc1234f",
    { repo: "r", commits: true },
  ).html;
  for (const want of [
    "<h1>Title</h1>",
    "<strong>bold</strong>",
    "<em>em</em>",
    "<del>del</del>",
    "<code>code</code>",
    '<a href="https://x.io" rel="noopener noreferrer">link</a>',
    "<ul><li>a</li>",
    '<li class="task"><input type="checkbox" disabled checked> done</li>',
    '<li class="task"><input type="checkbox" disabled> todo</li>',
    "<ol><li>one</li><li>two</li></ol>",
    "<blockquote><p>quote</p></blockquote>",
    '<pre><code data-lang="js">let a = 1 &lt; 2;</code></pre>',
    "<th>a</th>",
    "<hr>",
    '<a href="/r/issues/12">#12</a>',
    '<a class="sha" href="/r/commit/abc1234f">abc1234</a>',
  ])
    assert.ok(out.includes(want), `missing ${want} in\n${out}`);
  assertInert(out);
});

test("md keeps raw HTML and unsafe links inert, in every construct", () => {
  const constructs = [
    (x) => x,
    (x) => `# ${x}`,
    (x) => `- ${x}`,
    (x) => `> ${x}`,
    (x) => `**${x}**`,
    (x) => `[${x}](https://ok)`,
    (x) => `[ok](${x})`,
    (x) => `\`${x}\``,
    (x) => `\`\`\`${x}\n${x}\n\`\`\``,
    (x) => `| ${x} |\n|---|\n| ${x} |`,
    (x) => `<${x}>`,
  ];
  for (const x of XSS) for (const c of constructs) assertInert(md(c(x), { repo: "r", commits: true }));
  assert.ok(!md("[x](javascript:alert(1))").html.includes("href"));
  assert.ok(!md("[x](//evil.com)").html.includes("href"));
  assert.ok(md("<b>hi</b>").html.includes("&lt;b&gt;hi&lt;/b&gt;"));
});

test("md survives deep nesting and odd input", () => {
  assertInert(md("> ".repeat(50) + "x"));
  assertInert(md("- ".repeat(50) + "x"));
  assertInert(md("*".repeat(500) + "x" + "_".repeat(500)));
  assert.equal(md("").html, "");
  assert.equal(md(null).html, "");
});

test("md rel() rewrites relative links and its output is re-checked", () => {
  const rel = resolver("r", "main", "docs");
  assert.ok(md("[d](design.md#x)", { rel }).html.includes('href="/r/blob/main/docs/design.md#x"'));
  assert.ok(md("[up](../README.md)", { rel }).html.includes('href="/r/blob/main/README.md"'));
  const dirRel = resolver("r", "main", "", new Set(["docs"]));
  assert.ok(md("[d](docs)", { rel: dirRel }).html.includes('href="/r/tree/main/docs"'), "known directory");
  assert.ok(md("[d](src/)", { rel: dirRel }).html.includes('href="/r/tree/main/src"'), "trailing slash");
  assert.ok(md("[d](docs/x.md)", { rel: dirRel }).html.includes('href="/r/blob/main/docs/x.md"'));
  assert.ok(!md("[x](y)", { rel: () => "javascript:alert(1)" }).html.includes("href"));
});

test("README links are URLs: percent-escapes are decoded once, not encoded twice", () => {
  const rel = resolver("r", "main", "docs");
  assert.equal(rel("my%20guide.md"), "/r/blob/main/docs/my%20guide.md");
  assert.equal(rel("caf%C3%A9.md#x"), "/r/blob/main/docs/caf%C3%A9.md#x");
  assert.equal(rel("café.md"), "/r/blob/main/docs/caf%C3%A9.md", "raw non-ASCII encoded once");
  assert.equal(rel("100%.md"), "/r/blob/main/docs/100%25.md", "a bad escape is kept as written");
  for (const u of ["my%20guide.md", "caf%C3%A9.md"]) {
    const m = match(rel(u));
    assert.equal(m.view, "blob");
    assert.equal(m.params.rest, `main/docs/${decodeURIComponent(u)}`, "round-trips to the real file name");
  }
});

// ---------- lib/anchor ----------

test("anchor: a deep link scrolls once its element appears, then never again", () => {
  const a = createAnchor();
  const seen = [];
  let dom = {};
  const find = (id) => (seen.push(id), dom[id] || null);
  a.set("L42");
  assert.equal(a.take(find), null, "first render: data not loaded yet");
  assert.equal(a.pending(), "L42", "still waiting");
  dom = { L42: "el" };
  assert.equal(a.take(find), "el", "data arrived: scroll now");
  assert.equal(a.take(find), null, "a later render (live tick) doesn't scroll again");
  assert.deepEqual(seen, ["L42", "L42"]);
  a.set("f3");
  a.cancel();
  dom = { f3: "el" };
  assert.equal(a.take(find), null, "the user scrolled first: leave the page alone");
  a.set(null);
  assert.equal(a.pending(), null);
});

// ---------- lib/route ----------

test("hashId decodes fragments and ignores malformed ones", () => {
  assert.equal(hashId("#c-12"), "c-12");
  assert.equal(hashId("#a%20b"), "a b");
  assert.equal(hashId("#%E0%A4%A"), null);
  assert.equal(hashId("#"), null);
});

test("route table matches every view", () => {
  const cases = [
    ["/", "", "repos", {}],
    ["/", "?view=events", "events", {}],
    ["/anvil", "", "repo", { repo: "anvil" }],
    ["/anvil/pulls", "", "prs", { repo: "anvil", all: false }],
    ["/anvil/pulls", "?state=all", "prs", { repo: "anvil", all: true }],
    ["/anvil/pulls/3", "", "pr", { repo: "anvil", n: 3, tab: "conversation" }],
    ["/anvil/pulls/3/files", "", "pr", { repo: "anvil", n: 3, tab: "files" }],
    ["/anvil/pulls/3/checks", "", "pr", { repo: "anvil", n: 3, tab: "checks" }],
    ["/anvil/issues", "?q=bug", "issues", { repo: "anvil", all: false, q: "bug" }],
    ["/anvil/issues/new", "", "issuenew", { repo: "anvil" }],
    ["/anvil/issues/7", "", "issue", { repo: "anvil", n: 7 }],
    ["/anvil/branches", "", "branches", { repo: "anvil" }],
    ["/anvil/search", "?q=fn%20main", "search", { repo: "anvil", q: "fn main" }],
    ["/anvil/search", "", "search", { repo: "anvil", q: "" }],
    ["/", "?view=search&q=todo", "search", { q: "todo" }],
    ["/anvil/tree", "", "tree", { repo: "anvil", rest: "" }],
    ["/anvil/tree/drover/issue-1/src/a%20b.rs", "", "tree", { repo: "anvil", rest: "drover/issue-1/src/a b.rs" }],
    ["/anvil/blob/main/README.md", "", "blob", { repo: "anvil", rest: "main/README.md" }],
    ["/anvil/commits/main", "?skip=50", "commits", { repo: "anvil", ref: "main", skip: 50 }],
    ["/anvil/commit/abc1234", "", "commit", { repo: "anvil", sha: "abc1234" }],
    ["/anvil/compare/main...staging", "", "compare", { repo: "anvil", spec: "main...staging", base: "main", head: "staging", threeDot: true }],
    ["/anvil/compare/main..drover/x", "", "compare", { repo: "anvil", spec: "main..drover/x", base: "main", head: "drover/x", threeDot: false }],
    ["/anvil/stats", "", "stats", { repo: "anvil", ref: "" }],
    ["/anvil/stats/drover/issue-8", "", "stats", { repo: "anvil", ref: "drover/issue-8" }],
    ["/anvil/settings", "", "settings", { repo: "anvil" }],
  ];
  for (const [p, q, view, params] of cases) assert.deepEqual(match(p, q), { view, params }, p + q);
});

test("route rejects bad input", () => {
  for (const p of ["/anvil/pulls/0", "/anvil/pulls/x", "/anvil/pulls/3/nope", "/anvil/issues/1/2", "/api/x", "/git/x", "/mcp", "/.hidden", "/a..b", "/anvil/nope", "/anvil/commit/zzz", "/anvil/compare/main", "/%E0%A4%A", "/anvil/blob/main", "/anvil/search/x", "/anvil/settings/x"])
    assert.equal(match(p).view, "notfound", p);
});

test("href builders round-trip through match", () => {
  const r = "my.repo";
  const rt = (u) => {
    const url = new URL(u, "http://x");
    return match(url.pathname, url.search);
  };
  assert.deepEqual(rt(href.pr(r, 4, "files")).params, { repo: r, n: 4, tab: "files" });
  assert.deepEqual(rt(href.pr(r, 4)).params, { repo: r, n: 4, tab: "conversation" });
  assert.deepEqual(rt(href.issues(r, true, "a b")).params, { repo: r, all: true, q: "a b" });
  assert.equal(rt(href.tree(r, "drover/issue-1", "src/x y.rs")).params.rest, "drover/issue-1/src/x y.rs");
  assert.equal(rt(href.blob(r, "main", "a/#b?.md")).params.rest, "main/a/#b?.md");
  assert.deepEqual(rt(href.commits(r, "feat/x", 100)).params, { repo: r, ref: "feat/x", skip: 100 });
  assert.equal(rt(href.compare(r, "main", "drover/x")).params.head, "drover/x");
  assert.equal(rt(href.stats(r, "drover/x y")).params.ref, "drover/x y");
  assert.equal(href.stats(r), "/my.repo/stats");
  assert.deepEqual(rt(href.settings(r)), { view: "settings", params: { repo: r } });
  assert.equal(href.events(), "/?view=events");
  assert.deepEqual(rt(href.search(r, "a&b #c")).params, { repo: r, q: "a&b #c" });
  assert.deepEqual(rt(href.search("", "x/y?")), { view: "search", params: { q: "x/y?" } });
  assert.equal(href.search("", ""), "/?view=search");
  assert.equal(href.search(r), "/my.repo/search");
  assert.equal(encPath("/a b/c/"), "a%20b/c");
});

// ---------- lib/keys ----------

const key = (k, extra = {}) => ({ key: k, ctrl: false, meta: false, alt: false, typing: false, t: 1000, ...extra });
const run = (...evs) => {
  let s = initial();
  const acts = [];
  for (const e of evs) {
    const r = step(s, e);
    s = r.state;
    acts.push(r.action);
  }
  return acts;
};

test("g sequences go to sections; timeout resets", () => {
  for (const [k, to] of Object.entries(GO)) assert.deepEqual(run(key("g"), key(k, { t: 1500 }))[1], { type: "go", to });
  assert.deepEqual(run(key("g"), key("p", { t: 5000 }))[1], { type: "file", dir: -1 });
});

test("keys are ignored while typing or with modifiers, except Esc and Ctrl/Cmd+Enter", () => {
  assert.equal(run(key("j", { typing: true }))[0], null);
  assert.equal(run(key("j", { meta: true }))[0], null);
  assert.deepEqual(run(key("Escape", { typing: true }))[0], { type: "escape" });
  assert.deepEqual(run(key("Enter", { typing: true, meta: true }))[0], { type: "submit" });
  assert.deepEqual(run(key("Enter", { typing: true, ctrl: true }))[0], { type: "submit" });
  assert.equal(run(key("Enter", { typing: true }))[0], null);
});

test("search opens from / and Cmd/Ctrl+K, never while typing; f is filter", () => {
  assert.deepEqual(run(key("/"))[0], { type: "search" });
  assert.deepEqual(run(key("k", { meta: true }))[0], { type: "search" });
  assert.deepEqual(run(key("K", { ctrl: true }))[0], { type: "search" });
  assert.deepEqual(run(key("f"))[0], { type: "filter" });
  assert.deepEqual(run(key("k"))[0], { type: "prev" });
  for (const ev of [key("/", { typing: true }), key("k", { meta: true, typing: true }), key("k", { ctrl: true, typing: true }), key("k", { meta: true, alt: true })])
    assert.equal(run(ev)[0], null, JSON.stringify(ev));
  // A pending g is dropped by Cmd+K rather than turned into a go.
  assert.deepEqual(run(key("g"), key("k", { meta: true }), key("p")), [null, { type: "search" }, { type: "file", dir: -1 }]);
  assert.ok(HELP.some(([k]) => k.includes("/") && k.includes("k")));
});

test("no key merges: m only opens the sheet", () => {
  assert.deepEqual(run(key("m"))[0], { type: "open-merge-sheet" });
  const all = [];
  for (const k of "abcdefghijklmnopqrstuvwxyz0123456789?/".split("")) {
    all.push(...run(key(k)), ...run(key("g"), key(k)), ...run(key("Enter", { meta: true })));
  }
  assert.ok(all.every((a) => !a || !/merge/.test(a.type) || a.type === "open-merge-sheet"));
  assert.ok(HELP.length > 10);
});

// ---------- lib/merge ----------

test("isProtected mirrors anvil merge_pr exactly", () => {
  assert.equal(isProtected("main"), true);
  assert.equal(isProtected("master"), true);
  for (const b of ["staging", "Main", "main2", " main", "drover/main", ""]) assert.equal(isProtected(b), false, b);
});

test("mergeBody sends allow_main only when the protected name is typed exactly", () => {
  assert.deepEqual({ ...mergeBody({ base: "staging", actor: "me" }) }, { actor: "me" });
  assert.deepEqual({ ...mergeBody({ base: "staging", typed: "staging" }) }, {});
  for (const typed of ["", "mai", "Main", "main ", " main", "master"]) assert.equal(mergeBody({ base: "main", typed }), null, typed);
  assert.deepEqual({ ...mergeBody({ base: "main", typed: "main", actor: "me" }) }, { allow_main: true, actor: "me" });
  assert.deepEqual({ ...mergeBody({ base: "master", typed: "master" }) }, { allow_main: true });
  const b = mergeBody({ base: "main", typed: "main" });
  assert.ok(Object.isFrozen(b) && isMergeBody(b));
  assert.equal(isMergeBody({ allow_main: true }), false);
});

// ---------- api ----------

function stubFetch(responses = {}) {
  const calls = [];
  const f = async (url, init) => {
    calls.push({ url, method: init.method, body: init.body === undefined ? undefined : JSON.parse(init.body), headers: init.headers });
    const r = typeof responses === "function" ? responses(url, init) : responses[url] ?? { status: 200, body: "[]" };
    if (r instanceof Error) throw r;
    return { ok: r.status < 400, status: r.status, statusText: r.statusText || "", text: async () => r.body };
  };
  return { f, calls };
}

test("api functions hit the right method, path and body", async () => {
  const { f, calls } = stubFetch(() => ({ status: 200, body: "{}" }));
  const a = createAnvil(createClient(f), { actor: () => "me" });
  await a.repos();
  await a.issues("r", true);
  await a.issues("r", false);
  await a.issue("r", 2);
  await a.createIssue("r", { title: "t", body: "b", labels: ["x"] });
  await a.updateIssue("r", 2, { state: "closed", nope: 1 });
  await a.comments("r", 2);
  await a.comment("r", 2, "hi");
  await a.prs("r", true);
  await a.pr("r", 3);
  await a.prDiff("r", 3);
  await a.prComments("r", 3);
  await a.prComment("r", 3, { body: "why?", file_path: "src/a b.rs", line: 7, side: "old", extra: 1 });
  await a.checks("r", "abc");
  await a.events("r", 50);
  await a.events("", 10);
  await a.branches("r");
  await a.tree("r", "drover/x/src/a b");
  await a.blob("r", "main/x.md");
  await a.commits("r", "feat/x", 50, 50);
  await a.commit("r", "abc");
  await a.compare("r", "main", "drover/x");
  await a.stats("r", "drover/x");
  await a.merge("r", 3, mergeBody({ base: "main", typed: "main", actor: "me" }));
  await a.search("r", "fn main()&x=1");
  await a.search("", "todo");
  await a.createPr("r", { head_branch: "staging", base_branch: "main", title: "t" });
  await a.protection("r");
  await a.setProtection("r", { protected_branches: ["main"], require_checks: [], extra: 1 });
  await a.mirror("r", { remote_url: "u", branch: "main", leak_check: false });
  const got = calls.map((c) => [c.method, c.url, c.body]);
  assert.deepEqual(got, [
    ["GET", "/api/v1/repos", undefined],
    ["GET", "/api/v1/repos/r/issues?open=true", undefined],
    ["GET", "/api/v1/repos/r/issues?open=false", undefined],
    ["GET", "/api/v1/repos/r/issues/2", undefined],
    ["POST", "/api/v1/repos/r/issues", { title: "t", body: "b", labels: ["x"], actor: "me" }],
    ["PATCH", "/api/v1/repos/r/issues/2", { actor: "me", state: "closed" }],
    ["GET", "/api/v1/repos/r/issues/2/comments", undefined],
    ["POST", "/api/v1/repos/r/issues/2/comments", { body: "hi", author: "me" }],
    ["GET", "/api/v1/repos/r/prs?open=true", undefined],
    ["GET", "/api/v1/repos/r/prs/3", undefined],
    ["GET", "/api/v1/repos/r/prs/3/diff", undefined],
    ["GET", "/api/v1/repos/r/prs/3/comments", undefined],
    ["POST", "/api/v1/repos/r/prs/3/comments", { body: "why?", file_path: "src/a b.rs", line: 7, side: "old", author: "me" }],
    ["GET", "/api/v1/repos/r/checks/abc", undefined],
    ["GET", "/api/v1/events?limit=50&repo=r", undefined],
    ["GET", "/api/v1/events?limit=10", undefined],
    ["GET", "/api/v1/repos/r/branches", undefined],
    ["GET", "/api/v1/repos/r/tree/drover/x/src/a%20b", undefined],
    ["GET", "/api/v1/repos/r/blob/main/x.md", undefined],
    ["GET", "/api/v1/repos/r/commits/feat/x?limit=50&skip=50", undefined],
    ["GET", "/api/v1/repos/r/commit/abc", undefined],
    ["GET", "/api/v1/repos/r/compare/main...drover/x", undefined],
    ["GET", "/api/v1/repos/r/stats/drover/x", undefined],
    ["POST", "/api/v1/repos/r/prs/3/merge", { allow_main: true, actor: "me" }],
    ["GET", "/api/v1/repos/r/search?q=fn+main%28%29%26x%3D1", undefined],
    ["GET", "/api/v1/search?q=todo", undefined],
    ["POST", "/api/v1/repos/r/prs", { head_branch: "staging", base_branch: "main", title: "t", body: "", actor: "me" }],
    ["GET", "/api/v1/repos/r/protection", undefined],
    ["PATCH", "/api/v1/repos/r/protection", { protected_branches: ["main"], require_checks: [], actor: "me" }],
    ["POST", "/api/v1/repos/r/mirror", { remote_url: "u", branch: "main", leak_check: true, actor: "me" }],
  ]);
  assert.equal(calls[4].headers["Content-Type"], "application/json");
});

test("merge refuses a hand-built body and never calls the server", async () => {
  const { f, calls } = stubFetch();
  const a = createAnvil(createClient(f));
  await assert.rejects(a.merge("r", 1, { allow_main: true }), TypeError);
  await assert.rejects(a.merge("r", 1, Object.freeze({ allow_main: true })), TypeError);
  await assert.rejects(a.merge("r", 1, null), TypeError);
  assert.equal(calls.length, 0);
  await a.merge("r", 1, mergeBody({ base: "staging" }));
  assert.deepEqual(calls[0].body, {});
});

test("client errors carry the status and the server's message verbatim", async () => {
  const req = createClient(
    stubFetch({
      "/api/v1/a": { status: 400, body: '{"error":"refusing to merge PR #1 directly into `main` without allow_main"}' },
      "/api/v1/b": { status: 404, body: "" },
      "/api/v1/c": { status: 200, body: "<html>" },
      "/api/v1/d": new TypeError("fetch failed"),
    }).f,
  );
  await assert.rejects(req("GET", "/a"), (e) => e instanceof ApiError && e.status === 400 && e.message.includes("without allow_main"));
  await assert.rejects(req("GET", "/b"), (e) => e.status === 404);
  await assert.rejects(req("GET", "/c"), (e) => e.message.includes("not json"));
  await assert.rejects(req("GET", "/d"), (e) => e.status === 0);
  const dropped = createClient(async () => ({ ok: true, status: 200, text: () => Promise.reject(new TypeError("terminated")) }));
  await assert.rejects(dropped("GET", "/x"), (e) => e instanceof ApiError && e.status === 0, "connection dropped mid-body");
});

test("caps: health features win, else browse is probed via /branches", async () => {
  const api = (health, branches) => ({ health: async () => health, branches: async () => branches() });
  assert.ok((await detect(api({ features: ["browse"] }, () => []), [])).has("browse"));
  assert.ok((await detect(api({ ok: true }, () => []), [{ name: "r" }])).has("browse"));
  const no = await detect({ ...api({ ok: true }, () => Promise.reject(new ApiError(404, "404"))), prs: async () => [] }, [{ name: "r" }]);
  assert.equal(no.has("browse"), false);
  assert.ok(no.has("prs"));
  const flaky = await detect(api({ ok: true }, () => Promise.reject(new ApiError(0, "network error"))), [{ name: "r" }]);
  assert.equal(flaky.has("browse"), false, "no answer is no evidence of browse");
  const broken = await detect(api({ ok: true }, () => Promise.reject(new ApiError(500, "git failed"))), [{ name: "r" }]);
  assert.ok(broken.has("browse"), "a 500 still comes from the browse route");
  // A 404 from a repo that is gone too (its /prs 404s) says nothing about the route: try the next.
  const calls = [];
  const gone = {
    health: async () => ({ ok: true }),
    branches: async (r) => {
      calls.push(`b:${r}`);
      if (r === "gone") throw new ApiError(404, "repo not found");
      return [];
    },
    prs: async (r) => {
      calls.push(`p:${r}`);
      if (r === "gone") throw new ApiError(404, "repo not found");
      return [];
    },
  };
  assert.ok((await detect(gone, [{ name: "gone" }, { name: "ok" }])).has("browse"), "first repo missing doesn't hide browse");
  assert.deepEqual(calls, ["b:gone", "p:gone", "b:ok"]);
  const noRoute = { ...gone, branches: async () => Promise.reject(new ApiError(404, "not found")) };
  assert.equal((await detect(noRoute, [{ name: "ok" }])).has("browse"), false, "404 on a repo that exists: no browse route");
  assert.equal((await detect(api({ ok: true }, () => []), [])).has("browse"), false);
  assert.deepEqual(createCaps().list(), BASE);
});

// ---------- lib/diff ----------

const DIFF = [
  "diff --git a/src/a b.rs b/src/a b.rs",
  "index 1..2 100644",
  "--- a/src/a b.rs",
  "+++ b/src/a b.rs",
  "@@ -1,4 +1,5 @@ fn main() {",
  " keep",
  "-let x = 1;",
  "+let x = 2;",
  "+new line",
  "--- not a header",
  " tail",
  "\\ No newline at end of file",
  "diff --git a/old.txt b/new.txt",
  "similarity index 90%",
  "rename from old.txt",
  "rename to new.txt",
  "diff --git a/img.png b/img.png",
  "new file mode 100644",
  "Binary files /dev/null and b/img.png differ",
  "diff --git a/gone.txt b/gone.txt",
  "deleted file mode 100644",
  "--- a/gone.txt",
  "+++ /dev/null",
  "@@ -1 +0,0 @@",
  "-bye\r",
  "diff --git a/run.sh b/run.sh",
  "old mode 100644",
  "new mode 100755",
  "",
].join("\n");

test("parseDiff keeps a real a/ or b/ directory in --no-prefix diffs", () => {
  const noPrefix = parseDiff("diff --git a/x.txt a/x.txt\nindex 1..2 100644\n--- a/x.txt\n+++ a/x.txt\n@@ -1 +1 @@\n-1\n+2\n");
  assert.deepEqual([noPrefix[0].oldPath, noPrefix[0].newPath, noPrefix[0].path], ["a/x.txt", "a/x.txt", "a/x.txt"]);
  const prefixed = parseDiff("diff --git a/b/x b/b/x\n--- a/b/x\n+++ b/b/x\n@@ -1 +1 @@\n-1\n+2\n");
  assert.equal(prefixed[0].path, "b/x", "only the side's own prefix is stripped");
  const plain = parseDiff("--- a/x\n+++ b/x\n@@ -1 +1 @@\n-1\n+2\n");
  assert.equal(plain[0].path, "x", "plain unified diffs still drop a/ b/");
  const quoted = parseDiff('diff --git "a/caf\\303\\251 \\"q\\".txt" "b/caf\\303\\251 \\"q\\".txt"\n--- "a/caf\\303\\251 \\"q\\".txt"\n+++ "b/caf\\303\\251 \\"q\\".txt"\n@@ -1 +1 @@\n-1\n+2\n');
  assert.deepEqual([quoted[0].oldPath, quoted[0].path], ['café "q".txt', 'café "q".txt'], "git octal escapes decode as UTF-8");
});

test("parseDiff handles content, rename, binary, delete, mode, CRLF and '---' content lines", () => {
  const files = parseDiff(DIFF);
  assert.deepEqual(
    files.map((f) => [f.path, f.status, f.add, f.del, f.binary]),
    [
      ["src/a b.rs", "modified", 2, 2, false],
      ["new.txt", "renamed", 0, 0, false],
      ["img.png", "added", 0, 0, true],
      ["gone.txt", "deleted", 0, 1, false],
      ["run.sh", "mode", 0, 0, false],
    ],
  );
  const h = files[0].hunks[0];
  assert.equal(h.section, "fn main() {");
  assert.deepEqual(
    h.lines.map((l) => [l.t, l.o, l.n, l.text]),
    [
      [" ", 1, 1, "keep"],
      ["-", 2, null, "let x = 1;"],
      ["+", null, 2, "let x = 2;"],
      ["+", null, 3, "new line"],
      ["-", 3, null, "-- not a header"],
      [" ", 4, 4, "tail"],
      ["\\", null, null, "No newline at end of file"],
    ],
  );
  assert.deepEqual(h.lines[1].em, [8, 9]);
  assert.deepEqual(h.lines[2].em, [8, 9]);
  assert.equal(files[3].hunks[0].lines[0].text, "bye");
  assert.equal(files[0].oldPath, "src/a b.rs");
  assert.equal(files[1].oldPath, "old.txt");
  assert.deepEqual(totals(files), { add: 2, del: 3 });
  assert.deepEqual(parseDiff(""), []);
  assert.deepEqual(parseDiff(null), []);
});

test("parseDiff decodes C-quoted rename and copy paths", () => {
  const d = ['diff --git "a/caf\\303\\251.md" "b/th\\303\\251.md"', "similarity index 100%", 'rename from "caf\\303\\251.md"', 'rename to "th\\303\\251.md"', 'diff --git a/x "b/x \\"q\\""', 'copy from x', 'copy to "x \\"q\\""', ""].join("\n");
  const [ren, cp] = parseDiff(d);
  assert.deepEqual([ren.oldPath, ren.newPath, ren.status], ["café.md", "thé.md", "renamed"]);
  assert.deepEqual([cp.oldPath, cp.newPath, cp.status], ["x", 'x "q"', "copied"]);
});

test("splitRows keeps the no-newline marker after a run of deletions", () => {
  const [f] = parseDiff("diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1 +1 @@\n-old\n\\ No newline at end of file\n+new\n");
  const rows = splitRows(f.hunks[0]);
  assert.deepEqual(rows.map((r) => (r.meta !== undefined ? r.meta : [r.l?.text ?? null, r.r?.text ?? null])), [["old", "new"], "No newline at end of file"]);
});

test("splitRows pairs deletions with additions and keeps context on both sides", () => {
  const rows = splitRows(parseDiff(DIFF)[0].hunks[0]);
  assert.deepEqual(
    rows.map((r) => (r.meta !== undefined ? ["meta"] : [r.l?.text ?? null, r.r?.text ?? null])),
    [["keep", "keep"], ["let x = 1;", "let x = 2;"], [null, "new line"], ["-- not a header", null], ["tail", "tail"], ["meta"]],
  );
});

test("emphasis marks the changed middle, skips near-total rewrites", () => {
  assert.deepEqual(emphasis("abcXdef", "abcYYdef"), [[3, 4], [3, 5]]);
  assert.deepEqual(emphasis("abc", "xyz"), [null, null]);
  assert.deepEqual(emphasis("abc", "abcd"), [null, [3, 4]]);
});

// ---------- lib/checks, fmt, scheme ----------

test("check states map to ok/warn/bad/other", () => {
  for (const s of ["success", "pass", "PASSED", "ok"]) assert.equal(classify(s), "ok", s);
  for (const s of ["pending", "queued", "running", "in_progress"]) assert.equal(classify(s), "warn", s);
  for (const s of ["fail", "failure", "error", "cancelled"]) assert.equal(classify(s), "bad", s);
  for (const s of ["skipped", "", null, "weird"]) assert.equal(classify(s), "other", String(s));
  const runs = [{ name: "b", state: "pass" }, { name: "a", state: "fail" }, { name: "c", state: "running" }, { name: "d", state: "?" }];
  assert.deepEqual(summary(runs), { ok: 1, warn: 1, bad: 1, other: 1, total: 4 });
  assert.deepEqual(sorted(runs).map((r) => r.name), ["a", "c", "d", "b"]);
});

test("fmt", () => {
  const now = 1_800_000_000;
  assert.deepEqual([30, 90, 7200, 86400 * 3, 86400 * 60, 86400 * 800].map((d) => ago(now - d, now)), ["now", "1m", "2h", "3d", "2mo", "2y"]);
  assert.equal(ago(0, now), "");
  assert.equal(shortSha("abcdef0123"), "abcdef0");
  assert.equal(size(2048), "2.0 KB");
});

test("scheme: every shipped file has every token; auto follows the OS", () => {
  const dir = new URL("../dist/@/schemes/", import.meta.url);
  const load = (n) => JSON.parse(fs.readFileSync(new URL(`${n}.json`, dir), "utf8"));
  for (const c of CHOICES) {
    for (const dark of [true, false]) {
      const [file, variant] = source(c, dark);
      const s = pick(load(file), variant);
      assert.ok(s, `${c} ${dark}`);
      for (const t of TOKENS) assert.match(s.tokens[t], /^#[0-9a-f]{3,8}$/i, `${c} ${t}`);
    }
  }
  assert.equal(pick(load("clean"), source("auto", true)[1]).colorScheme, "dark");
  assert.equal(pick(load("clean"), source("auto", false)[1]).colorScheme, "light");
  assert.deepEqual(source("bogus", true), ["clean", "dark"]);
  assert.equal(next("paper"), "auto");
});

test("scheme decls drop anything that isn't a known token with a colour value", () => {
  const out = decls({ colorScheme: "dark", tokens: { "--bg": "#000", "--fg": "red;}body{display:none", "--evil": "#fff" } });
  assert.deepEqual(out, [["color-scheme", "dark"], ["--bg", "#000"]]);
});

// ---------- store ----------

const flush = () => new Promise((r) => setImmediate(r));

// Manual timers for the cache's retry backoff: run() fires everything due so far.
function fakeTimers() {
  let id = 0;
  const due = new Map();
  return {
    delays: [],
    setTimeout(fn, ms) {
      this.delays.push(ms);
      due.set(++id, fn);
      return id;
    },
    clearTimeout(t) {
      due.delete(t);
    },
    run() {
      const fns = [...due.values()];
      due.clear();
      for (const fn of fns) fn();
    },
    pending: () => due.size,
  };
}

test("cache: serves stale data, dedupes in-flight, refetches only on-screen keys on tick", async () => {
  let n = 0;
  const changes = [];
  const c = createCache({ onChange: (k) => changes.push(k) });
  const load = () => Promise.resolve(++n);
  c.begin();
  assert.equal(c.read("a", load).loading, true);
  c.read("a", load);
  c.end();
  await flush();
  assert.equal(n, 1);
  assert.deepEqual(changes, ["a"]);
  c.begin();
  assert.equal(c.read("a", load).data, 1);
  c.read("b", load);
  c.read("d@sha", load, { immutable: true });
  c.end();
  await flush();
  assert.equal(n, 3);
  c.begin();
  c.read("a", load);
  c.end();
  c.tick();
  await flush();
  assert.equal(n, 4, "only a (on screen) refetched");
  assert.equal(c.peek("a"), 4);
  c.begin();
  assert.equal(c.read("b", load).data, 2, "stale b served immediately");
  assert.equal(c.read("d@sha", load, { immutable: true }).loading, false, "immutable not refetched");
  c.end();
  await flush();
  assert.equal(n, 5);
});

test("cache: a tick or invalidate during a request refetches instead of keeping the old answer", async () => {
  for (const bump of [(c) => c.tick(), (c) => c.invalidate("a")]) {
    const resolvers = [];
    const c = createCache();
    const load = () => new Promise((r) => resolvers.push(r));
    c.begin();
    c.read("a", load);
    c.end();
    bump(c); // the write lands while the first request is still in flight
    assert.equal(resolvers.length, 1, "no duplicate request while in flight");
    resolvers[0]("old");
    await flush();
    assert.equal(resolvers.length, 2, "refetched because the entry changed in flight");
    c.begin();
    const r = c.read("a", load);
    c.end();
    assert.equal(r.data, "old", "old data shown meanwhile");
    assert.equal(r.loading, true);
    resolvers[1]("new");
    await flush();
    c.begin();
    assert.equal(c.read("a", load).data, "new");
    c.end();
    assert.equal(resolvers.length, 2, "settles once the answer is current");
  }
});

test("cache: aborts requests no render wants, keeps errors without losing data", async () => {
  const c = createCache({ timers: fakeTimers() });
  let aborted = false;
  c.begin();
  c.read("slow", (signal) => new Promise((_, rej) => signal.addEventListener("abort", () => ((aborted = true), rej(Object.assign(new Error("x"), { name: "AbortError" }))))));
  c.end();
  c.begin();
  c.end();
  assert.ok(aborted);
  let fail = false;
  c.begin();
  c.read("k", () => (fail ? Promise.reject(new Error("boom")) : Promise.resolve("v")));
  c.end();
  await flush();
  fail = true;
  c.invalidate("k");
  await flush();
  c.begin();
  const e = c.read("k", () => Promise.reject(new Error("boom")));
  c.end();
  assert.equal(e.data, "v");
  assert.equal(e.error.message, "boom");
});

test("cache: a failed fetch retries with backoff on screen, and on the next read off screen", async () => {
  const timers = fakeTimers();
  const c = createCache({ timers, retryMs: 100, retryMaxMs: 300 });
  let calls = 0;
  let ok = false;
  const load = () => (++calls, ok ? Promise.resolve("v") : Promise.reject(new Error("down")));
  c.begin();
  c.read("k", load);
  c.end();
  await flush();
  c.begin();
  assert.equal(c.read("k", load).error.message, "down");
  c.end();
  assert.equal(calls, 1, "a re-render alone doesn't hammer the server");
  timers.run();
  await flush();
  timers.run();
  await flush();
  assert.equal(calls, 3);
  assert.deepEqual(timers.delays, [100, 200, 300], "backoff doubles up to the cap");
  ok = true;
  timers.run();
  await flush();
  c.begin();
  const r = c.read("k", load);
  c.end();
  assert.equal(r.data, "v");
  assert.equal(r.error, null, "the error clears once a retry succeeds");
  assert.equal(timers.pending(), 0, "no retry after success");

  // Off screen: the timer only marks it stale; the next read refetches.
  ok = false;
  calls = 0;
  c.begin();
  c.read("x", load);
  c.end();
  await flush();
  c.begin();
  c.end();
  timers.run();
  await flush();
  assert.equal(calls, 1, "no fetch for a key nobody shows");
  ok = true;
  c.begin();
  assert.equal(c.read("x", load).loading, true);
  c.end();
  await flush();
  assert.equal(calls, 2);
  assert.equal(c.peek("x"), "v");
});

test("cache: LRU evicts beyond the cap but never on-screen keys", async () => {
  const c = createCache({ cap: 3 });
  for (const k of ["a", "b", "c", "d", "e"]) {
    c.begin();
    c.read(k, async () => k);
    c.end();
    await flush();
  }
  assert.equal(c.size(), 3);
  assert.deepEqual(c.keys(), ["c", "d", "e"]);
});

class FakeES {
  static last = null;
  constructor(url) {
    this.url = url;
    this.readyState = 0;
    this.h = {};
    this.closed = false;
    FakeES.last = this;
  }
  addEventListener(t, f) {
    (this.h[t] ||= []).push(f);
  }
  emit(t, ev = {}) {
    for (const f of this.h[t] || []) f(ev);
  }
  close() {
    this.closed = true;
    this.readyState = 2;
  }
}

test("live: init/tick updates, retry while reconnecting, backoff when closed", () => {
  const states = [];
  const updates = [];
  const timers = [];
  const live = createLive({
    EventSourceImpl: FakeES,
    onUpdate: (k) => updates.push(k),
    onState: (s) => states.push(s),
    timers: { set: (f, ms) => (timers.push([f, ms]), timers.length), clear: () => {} },
  });
  live.start();
  const es = FakeES.last;
  assert.equal(es.url, "/api/v1/stream");
  es.emit("open");
  es.emit("update", { data: "init" });
  es.emit("update", { data: "tick" });
  assert.deepEqual(updates, ["init", "tick"]);
  es.readyState = 0;
  es.emit("error");
  es.readyState = 2;
  es.emit("error");
  assert.deepEqual(states, ["retry", "live", "retry", "down"]);
  assert.equal(timers[0][1], 1000);
  timers[0][0]();
  FakeES.last.readyState = 2;
  FakeES.last.emit("error");
  assert.equal(timers[1][1], 2000);
  live.stop();
  assert.equal(live.state(), "off");
});

function memStorage(init = {}) {
  const m = new Map(Object.entries(init));
  return { getItem: (k) => (m.has(k) ? m.get(k) : null), setItem: (k, v) => m.set(k, String(v)), removeItem: (k) => m.delete(k), m };
}

test("prefs: defaults, corrupt values fall back, invalid sets refused, no allow_main", () => {
  const p = createPrefs(memStorage({ "anvil.scheme": '"paper"', "anvil.collapse": "nope", "anvil.diff": "{bad json" }));
  assert.equal(p.get("scheme"), "paper");
  assert.equal(p.get("collapse"), 400);
  assert.equal(p.get("diff"), "unified");
  assert.equal(p.set("collapse", 5), false);
  assert.equal(p.set("collapse", 1000), true);
  assert.equal(p.get("collapse"), 1000);
  assert.equal(p.set("actor", "<script>"), false);
  assert.equal(p.get("searchDelay"), 200);
  assert.equal(p.set("searchDelay", -1), false);
  assert.throws(() => p.set("allow_main", true));
  assert.ok(!Object.keys(SCHEMA).some((k) => /main|merge/.test(k)));
  const broken = createPrefs({ getItem: () => { throw new Error("denied"); }, setItem: () => { throw new Error("denied"); } });
  assert.equal(broken.get("scheme"), "auto");
  assert.equal(broken.set("scheme", "paper"), false);
});

test("drafts persist, and fall back to memory when storage fails", () => {
  const s = memStorage();
  const d = createDrafts(s);
  d.set("c:r#1", "hello");
  assert.equal(createDrafts(s).get("c:r#1"), "hello");
  assert.equal(d.has("c:r#1"), true);
  d.set("c:r#1", "");
  assert.equal(d.has("c:r#1"), true, "an emptied field is still a draft");
  d.clear("c:r#1");
  assert.equal(d.get("c:r#1"), "");
  assert.equal(d.has("c:r#1"), false);
  assert.equal(createDrafts(s).has("c:r#1"), false);
  const dead = createDrafts({ getItem: () => { throw new Error(); }, setItem: () => { throw new Error(); }, removeItem: () => {} });
  dead.set("k", "v");
  assert.equal(dead.get("k"), "v");
  // Storage that reads fine but stops accepting writes (quota): the newer text must win.
  const full = memStorage();
  const fd = createDrafts(full);
  fd.set("k", "old");
  full.setItem = () => { throw new Error("QuotaExceededError"); };
  full.removeItem = () => { throw new Error("nope"); };
  fd.set("k", "newer");
  assert.equal(fd.get("k"), "newer");
  fd.clear("k");
  assert.equal(fd.get("k"), "", "a cleared draft doesn't come back from stale storage");
});

// ---------- views ----------

const NOW = 1_800_000_000;
const SHA = "a".repeat(40);

function ctxFor(route, data = {}, opts = {}) {
  const repos = data.repos;
  return {
    route,
    ui: { open: new Map(), mdMode: {}, sheet: null, typed: "", busy: null, err: null, q: "", search: { text: "", q: "" }, ...opts.ui },
    target: opts.target ?? null,
    prefs: { ...Object.fromEntries(Object.entries(SCHEMA).map(([k, v]) => [k, v.def])), ...opts.prefs },
    caps: createCaps([...BASE, ...(opts.browse ? ["browse"] : []), ...(opts.stats ? ["stats"] : []), ...(opts.protection ? ["protection"] : [])]),
    drafts: createDrafts(memStorage(opts.drafts || {})),
    now: NOW,
    wide: opts.wide ?? false,
    live: "live",
    repos,
    reposEntry: { has: Boolean(repos), data: repos },
    read: [],
    data(k) {
      this.read.push(k);
      return k in data ? { has: true, data: data[k], error: null, loading: false } : { has: false, data: undefined, error: null, loading: true };
    },
    peek: (k) => data[k],
  };
}

const evilRepo = { name: "r", path: H, default_branch: "main", branches: ["main", "staging", H], open_issues: 2, open_prs: 1 };
const evilIssue = { repo: "r", number: 1, title: H, body: H, state: "open", labels: [H], created_at: NOW - 60, updated_at: NOW, closed_at: null };
const evilPr = (base = "main") => ({ repo: "r", number: 2, issue: 1, head_branch: H, base_branch: base, title: H, body: H, head_sha: SHA, state: "open", labels: [H], merge_sha: null, created_at: NOW - 99, updated_at: NOW, merged_at: null });
const evilComment = { id: 1, repo: "r", number: 1, author: H, body: H, created_at: NOW };
const evilCheck = { repo: "r", sha: SHA, name: H, state: H, summary: H, updated_at: NOW };
const evilEvents = ["issue.opened", "issue.updated", "issue.commented", "pr.opened", "pr.synchronize", "pr.merged", "check.updated", "repo.mirrored", H].map((kind, i) => ({
  seq: i,
  ts: NOW - i,
  repo: i === 0 ? H : "r",
  kind,
  actor: H,
  data: { number: 2, title: H, state: H, head: H, base: H, sha: SHA, name: H, merge_sha: H, branch: H, remote: H },
}));
const evilDiff = { diff: `diff --git a/${H} b/${H}\n--- a/${H}\n+++ b/${H}\n@@ -1 +1 @@ ${H}\n-${H}\n+${H}x\n` };
const evilLine = (id, side, line, extra = {}) => ({ ...evilComment, id, number: 2, file_path: H, line, side, ...extra });
const evilPrComments = [evilComment, evilLine(2, "old", 1), evilLine(3, "new", 1), evilLine(4, "new", 99), { ...evilLine(5, "new", 1), side: H }];
const browse = {
  branches: [{ name: H, sha: SHA, default: false, ahead: 1, behind: 2, summary: H, author: H, timestamp: NOW }, { name: "main", sha: SHA, default: true, ahead: 0, behind: 0, summary: "s", author: "a", timestamp: NOW }],
  tree: { ref: "main", commit: SHA, path: "", sha: SHA, entries: [{ name: H, path: H, kind: "tree", mode: "040000", size: null, sha: SHA }, { name: H, path: `x/${H}`, kind: "blob", mode: "100644", size: 10, sha: SHA }, { name: H, path: H, kind: "commit", mode: "160000", size: null, sha: SHA }], readme: { name: "README.md", path: "README.md", content: H } },
  blob: { ref: "main", commit: SHA, path: `x/${H}.rs`, name: `${H}.rs`, sha: SHA, size: 10, binary: false, too_large: false, lines: 2, content: `${H}\n${H}` },
  commit: { sha: SHA, short_sha: H, parents: [SHA], author_name: H, author_email: H, author_time: NOW, committer_name: H, committer_email: H, committer_time: NOW, summary: H, body: H, files: [], stats: {}, diff: evilDiff.diff, diff_truncated: true },
};
browse.log = { ref: "main", commit: SHA, commits: [browse.commit], has_more: true };
browse.compare = { base: "main", head: "staging", base_sha: SHA, head_sha: SHA, merge_base: SHA, three_dot: true, ahead_by: 1, behind_by: 0, commits: [browse.commit], files: [], stats: {}, diff: evilDiff.diff, diff_truncated: false };

const DATA = {
  repos: [evilRepo],
  "events::200": evilEvents,
  "events::100": evilEvents,
  "events:r:200": evilEvents,
  "prs:r:true": [evilPr()],
  "prs:r:false": [evilPr()],
  [`checks:r:${SHA}`]: [evilCheck, { ...evilCheck, state: "fail" }],
  "issues:r:true": [evilIssue],
  "issue:r:1": evilIssue,
  "comments:r:1": [evilComment],
  "pr:r:2": evilPr(),
  [`diff:r:2@${SHA}`]: evilDiff,
  "prcomments:r:2": evilPrComments,
  "branches:r": browse.branches,
  "tree:r:main": browse.tree,
  "blob:r:main/x.rs": browse.blob,
  "commits:r:main:0": browse.log,
  [`commit:r:${SHA}`]: browse.commit,
  "compare:r:main...staging": browse.compare,
  "stats:r:main": {
    ref: "main",
    commit: SHA,
    languages: [{ name: H, loc: 50, bytes: 900, files: 2 }, { name: "Rust", loc: 900, bytes: 9000, files: 12 }, ...["a", "b", "c", "d", "e", "f"].map((n) => ({ name: n, loc: 1, files: 1 }))],
    prod_loc: 700,
    test_loc: 300,
    docs_loc: 40,
    config_loc: 10,
    total_loc: 1050,
    largest_files: [{ path: `src/${H}.rs`, language: H, loc: 400, prod_loc: 300, test_loc: 100 }],
    hotspots_14d: [{ path: H, commits: 7 }],
    gatekeeper: { duplication_ceiling: 0, test_ratio_ceiling: 1, complexity_baseline: H, dead_code_baseline: 4 },
  },
  "search:r:x": { files: [`x/${H}.rs`, { path: H }], matches: [{ path: `x/${H}.rs`, line: 2, text: H }, { path: H, line: 1, text: `x${H}x` }] },
  "protection:r": { repo: "r", protected_branches: ["main", H], require_checks: [H], owner_token_set: false, updated_at: NOW - 60 },
  "search::x": { files: [{ repo: "r", path: H }], matches: [{ repo: "r", ref: H, path: H, line: 3, text: H }] },
};

const ROUTES = [
  "/",
  "/?view=events",
  "/r/pulls",
  "/r/pulls/2",
  "/r/pulls/2/files",
  "/r/pulls/2/checks",
  "/r/issues",
  "/r/issues/1",
  "/r/issues/new",
  "/r/branches",
  "/r/tree",
  "/r/blob/main/x.rs",
  "/r/commits",
  `/r/commit/${SHA}`,
  "/r/compare/main...staging",
  "/r/stats",
  "/r/search?q=x",
  "/?view=search&q=x",
  "/r/settings",
  "/r/nope",
];

test("every route view has a renderer", () => {
  for (const v of [...Object.keys(SECTION), "repo", "notfound"]) assert.equal(typeof VIEWS[v], "function", v);
});

test("every view renders hostile data inert, phone and desktop, with and without browse", () => {
  for (const p of ROUTES) {
    const u = new URL(p, "http://x");
    const route = match(u.pathname, u.search);
    for (const opts of [{}, { stats: true }, { browse: true, stats: true, wide: true, prefs: { diff: "split" } }, { browse: true, ui: { sheet: "merge", typed: "main" } }, { browse: true, protection: true, ui: { sheet: "promote", typed: "main", promote: { step: "done", pr: 2, sha: H }, err: { act: "mirror-push", message: `potential secret leak detected: ${H}; ${H}` }, done: { act: "mirror-push", branch: H, sha: H } } }, { ui: { sheet: "settings" } }, { ui: { sheet: "help" } }, { browse: true, ui: { sheet: "search", search: { text: H, q: "x" } } }, { browse: true, target: "L2" }, { wide: true, prefs: { diff: "split" }, ui: { line: { file_path: H, side: "new", line: 1 }, err: { act: "line-comment", message: H } }, drafts: { [`anvil.draft.${draftKey("r", 2, { file_path: H, side: "new", line: 1 })}`]: H } }, { ui: { line: { file_path: H, side: "old", line: 1 } } }, { target: "c3" }]) {
      const ctx = ctxFor(route, DATA, opts);
      const page = VIEWS[route.view](ctx);
      assert.ok(isSafe(page.body), `${p} body is html\`\``);
      const out = shell(ctx, page);
      assertInert(out.html);
      assert.ok(!out.html.includes("<script"), p);
    }
  }
});

test("views show loading and empty states", () => {
  const ctx = ctxFor(match("/r/pulls"), {});
  assert.ok(VIEWS.prs(ctx).body.html.includes('aria-busy="true"'));
  const empty = ctxFor(match("/r/issues"), { "issues:r:true": [] });
  assert.ok(VIEWS.issues(empty).body.html.includes("no open issues"));
  assert.ok(VIEWS.tree(ctxFor(match("/r/tree"), DATA)).body.html.includes("not available on this server"));
});

test("browse tabs appear only when the server supports them", () => {
  const route = match("/r/pulls");
  const without = shell(ctxFor(route, DATA), VIEWS.prs(ctxFor(route, DATA))).html;
  const withB = shell(ctxFor(route, DATA, { browse: true }), VIEWS.prs(ctxFor(route, DATA, { browse: true }))).html;
  assert.ok(!without.includes(">code<") && !without.includes(">commits<"));
  assert.ok(withB.includes(">code<") && withB.includes(">commits<"));
});

test("merge sheet: protected base needs the typed name; others don't show the input", () => {
  const runs = [{ name: "c", state: "fail", summary: "", updated_at: NOW }];
  const prot = (typed) => mergeSheet(evilPr("main"), runs, { typed, busy: null, err: null }).html;
  assert.match(prot(""), /data-ui="typed"/);
  assert.match(prot(""), /<button[^>]*data-act="merge-confirm"[^>]* disabled/);
  assert.match(prot("mai"), /<button[^>]*data-act="merge-confirm"[^>]* disabled/);
  assert.doesNotMatch(prot("main"), /<button[^>]*data-act="merge-confirm"[^>]* disabled/);
  assert.match(prot(""), /merge into main/);
  const open = mergeSheet(evilPr("staging"), [], { typed: "", busy: null, err: null }).html;
  assert.doesNotMatch(open, /data-ui="typed"/);
  assert.doesNotMatch(open, /<button[^>]*data-act="merge-confirm"[^>]* disabled/);
  assert.match(prot(""), /✕ c/, "failing checks listed");
});

test("PR files tab collapses large files and uses split only on wide screens", () => {
  const route = match("/r/pulls/2/files");
  const big = { diff: `diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1,0 +1,30 @@\n${Array.from({ length: 30 }, (_, i) => `+${i}`).join("\n")}\n` };
  const data = { ...DATA, [`diff:r:2@${SHA}`]: big };
  assert.match(VIEWS.pr(ctxFor(route, data, { prefs: { collapse: 20 } })).body.html, /show 30 lines/);
  assert.match(VIEWS.pr(ctxFor(route, data, { prefs: { collapse: 20 }, ui: { open: new Map([["x", true]]) } })).body.html, /table class="diff u"/);
  assert.match(VIEWS.pr(ctxFor(route, data, { wide: true, prefs: { diff: "split" } })).body.html, /table class="diff s"/);
  assert.match(VIEWS.pr(ctxFor(route, data, { wide: false, prefs: { diff: "split" } })).body.html, /table class="diff u"/);
});

test("PR diff is fetched only on the files tab; other tabs use a cached count", () => {
  const key = `diff:r:2@${SHA}`;
  const one = { diff: "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1 +1 @@\n-1\n+2\n" };
  const { [key]: _, ...noDiff } = DATA;
  for (const tab of ["", "/checks"]) {
    const ctx = ctxFor(match(`/r/pulls/2${tab}`), noDiff);
    const out = VIEWS.pr(ctx).body.html;
    assert.ok(!ctx.read.includes(key), `no diff fetch on ${tab || "conversation"}`);
    assert.match(out, />files</);
    assert.match(VIEWS.pr(ctxFor(match(`/r/pulls/2${tab}`), { ...DATA, [key]: one })).body.html, />files 1</, "count from cache");
  }
  const files = ctxFor(match("/r/pulls/2/files"), noDiff);
  VIEWS.pr(files);
  assert.ok(files.read.includes(key));
});

// Just enough DOM for mount(): flat start-tag parsing, and selectors of the form tag[a="v"]...
function fakeDom() {
  const unent = (v) => v.replace(/&(quot|amp|lt|gt|#39|#96);/g, (_, e) => ({ quot: '"', amp: "&", lt: "<", gt: ">", "#39": "'", "#96": "`" })[e]);
  const doc = { activeElement: null, defaultView: { scrollY: 0, scrollTo() {}, CSS: { escape: (v) => v.replace(/["\\]/g, "\\$&") } } };
  let els = [];
  const make = (tag, attrs, text) => {
    const el = {
      tagName: tag.toUpperCase(),
      attrs,
      type: attrs.get("type"),
      value: tag === "textarea" ? text : attrs.get("value") ?? "",
      defaultValue: tag === "textarea" ? text : attrs.get("value") ?? "",
      selectionStart: 0,
      selectionEnd: 0,
      getAttribute: (n) => attrs.get(n) ?? null,
      hasAttribute: (n) => attrs.has(n),
      focus() {
        doc.activeElement = el;
      },
      setSelectionRange(a, b) {
        el.selectionStart = a;
        el.selectionEnd = b;
      },
    };
    return el;
  };
  const root = {
    ownerDocument: doc,
    contains: (el) => els.includes(el),
    set innerHTML(h) {
      doc.activeElement = null;
      els = [...h.matchAll(/<(\w+)([^>]*)>(?:([^<]*)<\/textarea>)?/g)].map(([, tag, a, text]) => {
        const attrs = new Map([...a.matchAll(/([\w-]+)(?:="([^"]*)")?/g)].map(([, n, v]) => [n, unent(v ?? "")]));
        return make(tag, attrs, unent(text ?? ""));
      });
    },
    querySelectorAll(sel) {
      const tag = sel.match(/^\w*/)[0].toUpperCase();
      const want = [...sel.matchAll(/\[([\w-]+)="((?:\\.|[^"\\])*)"\]/g)].map(([, n, v]) => [n, v.replace(/\\(.)/g, "$1")]);
      return els.filter((el) => (!tag || el.tagName === tag) && want.every(([n, v]) => el.attrs.get(n) === v));
    },
    els: () => els,
  };
  return { root, doc };
}

test("mount keeps focus on any element, plus uncommitted text and selection", () => {
  const { root, doc } = fakeDom();
  const page = (n, pref = "bob") => html`<a class="row" data-row href="/r/pulls/${n}">x</a><a class="row" data-row href="/r/pulls/9">y</a><div class="row" data-row tabindex="-1">c</div><div class="row" data-row tabindex="-1">d</div>
<select class="ref" data-nav aria-label="branch"><option>main</option></select><button type="button" data-act="sheet" data-arg="settings">s</button>
<input class="num wide" type="text" data-pref="actor" value="${pref}"><textarea data-draft="k" data-key="ta:k" data-composer>${"\nhi"}</textarea>`;
  const at = (sel, i = 0) => root.querySelectorAll(sel)[i];
  mount(root, page(1));
  for (const [sel, i] of [['a[href="/r/pulls/9"]', 0], ["div[data-row]", 1], ["select", 0], ["button", 0], ['[data-key="ta:k"]', 0]]) {
    at(sel, i).focus();
    mount(root, page(1));
    assert.equal(doc.activeElement, at(sel, i), `${sel} #${i} refocused`);
  }
  const input = at('input[data-pref="actor"]');
  input.focus();
  input.value = "bobby";
  input.setSelectionRange(2, 4);
  mount(root, page(1));
  const again = at('input[data-pref="actor"]');
  assert.notEqual(again, input, "really re-rendered");
  assert.equal(doc.activeElement, again);
  assert.equal(again.value, "bobby", "uncommitted text kept");
  assert.deepEqual([again.selectionStart, again.selectionEnd], [2, 4]);
  at('[data-key="ta:k"]').focus();
  mount(root, page(1));
  assert.equal(doc.activeElement.value, "\nhi", "leading newline survives");
  at('a[href="/r/pulls/9"]').focus();
  mount(root, page(2));
  assert.equal(doc.activeElement, at('a[href="/r/pulls/9"]'), "found by href even when rows change");
  assert.throws(() => mount(root, { html: "<b>" }), TypeError);
});

test("mount: a sent comment's cleared draft is not put back from the old textarea", () => {
  const { root, doc } = fakeDom();
  const page = (text) => html`<textarea data-draft="k" data-key="ta:k" data-composer>${text}</textarea><button type="button" data-act="comment" data-submit>c</button>`;
  const ta = () => root.querySelectorAll('[data-key="ta:k"]')[0];
  mount(root, page(""));
  ta().focus();
  ta().value = "hello"; // typed; the draft store has it too
  mount(root, page("hello")); // write() renders "busy" with the draft still there
  assert.equal(ta().value, "hello");
  assert.equal(doc.activeElement, ta());
  mount(root, page("")); // sent: draft cleared, view renders an empty box
  assert.equal(ta().value, "", "sent text doesn't come back for a second Cmd+Enter");
  assert.equal(doc.activeElement, ta(), "focus stays in the composer");
});

test("comment buttons are disabled while a write is in flight, so a second click or Cmd+Enter does nothing", () => {
  const off = (out, act) => [...out.matchAll(new RegExp(`<button[^>]*data-act="${act}"[^>]*>`, "g"))].map((m) => / disabled[ >]/.test(m[0]));
  for (const busy of ["comment", "issue-state"]) {
    const pr = VIEWS.pr(ctxFor(match("/r/pulls/2"), DATA, { ui: { busy } })).body.html;
    if (busy === "comment") assert.deepEqual(off(pr, "comment"), [true], "PR composer button");
    const issue = VIEWS.issue(ctxFor(match("/r/issues/1"), DATA, { ui: { busy } })).body.html;
    assert.deepEqual(off(issue, "comment"), [true, true], `issue composer buttons while ${busy}`);
    assert.deepEqual(off(issue, "issue-state"), [true], `issue close/reopen while ${busy}`);
  }
  const idle = VIEWS.pr(ctxFor(match("/r/pulls/2"), DATA)).body.html;
  assert.deepEqual(off(idle, "comment"), [false]);
  assert.deepEqual(off(VIEWS.issue(ctxFor(match("/r/issues/1"), DATA)).body.html, "issue-state"), [false]);
});

test("files named like Object.prototype members collapse like any other", () => {
  const route = match("/r/pulls/2/files");
  const body = Array.from({ length: 30 }, (_, i) => `+${i}`).join("\n");
  const diff = { diff: ["constructor", "toString", "__proto__"].map((n) => `diff --git a/${n} b/${n}\n--- a/${n}\n+++ b/${n}\n@@ -1,0 +1,30 @@\n${body}\n`).join("") };
  const out = VIEWS.pr(ctxFor(route, { ...DATA, [`diff:r:2@${SHA}`]: diff }, { prefs: { collapse: 20 } })).body.html;
  assert.equal(out.match(/show 30 lines/g)?.length, 3);
});

test("branches: no compare link when no branch is flagged default", () => {
  const data = { ...DATA, "branches:r": DATA["branches:r"].map((b) => ({ ...b, default: false })) };
  const out = VIEWS.branches(ctxFor(match("/r/branches"), data, { browse: true })).body.html;
  assert.match(out, /href="\/r\/commits\//, "rows rendered");
  assert.ok(!out.includes("undefined"), out);
  assert.ok(!out.includes("/compare/"));
});

test("composer keeps the draft text and previews it as markdown", () => {
  const route = match("/r/issues/1");
  const drafts = { "anvil.draft.c:r#1": "**hi** <b>" };
  assert.ok(VIEWS.issue(ctxFor(route, DATA, { drafts })).body.html.includes("**hi** &lt;b&gt;</textarea>"));
  const nl = VIEWS.issue(ctxFor(route, DATA, { drafts: { "anvil.draft.c:r#1": "\nindented" } })).body.html;
  assert.ok(nl.includes(">\n\nindented</textarea>"), "the parser drops one newline after <textarea>, so a leading one survives");
  const prev = VIEWS.issue(ctxFor(route, DATA, { drafts, ui: { mdMode: { "c:r#1": "preview" } } })).body.html;
  assert.ok(prev.includes("<strong>hi</strong> &lt;b&gt;"));
});

test("parseLabels trims, drops empties and duplicates", () => {
  assert.deepEqual(parseLabels(" a, b,,a ,"), ["a", "b"]);
  assert.deepEqual(parseLabels(""), []);
});

// ---------- check-ui rules ----------

test("check-ui flags sinks, impurity, unquoted attributes and stray allow_main", () => {
  assert.ok(checkSource("dist/@/views/x.js", "el.innerHTML = s").some((p) => p.includes("sink")));
  assert.deepEqual(checkSource("dist/@/views/dom.js", "root.innerHTML = safe.html"), []);
  assert.ok(checkSource("dist/@/lib/x.js", "fetch('/x')").some((p) => p.includes("pure")));
  assert.ok(checkSource("dist/@/views/x.js", "document.body").some((p) => p.includes("DOM")));
  assert.ok(checkSource("dist/@/views/x.js", "html`<a href=${u}>`").some((p) => p.includes("unquoted")));
  assert.ok(checkSource("dist/@/views/x.js", "const x = '<b onclick=\"y\">'").some((p) => p.includes("on*")));
  assert.ok(checkSource("dist/@/views/x.js", 'html`<b style="color:red">`').some((p) => p.includes("CSP")));
  assert.ok(checkSource("dist/@/app.js", "x = '<style>a{}</style>'").some((p) => p.includes("CSP")));
  assert.deepEqual(checkSource("dist/@/app.js", 'document.documentElement.style.setProperty("--bg", v)'), []);
  assert.ok(checkSource("dist/@/views/x.js", "send({ allow_main: true })").some((p) => p.includes("allow_main")));
  assert.ok(checkSource("dist/@/app.js", "setTimeout('alert(1)', 1)").some((p) => p.includes("sink")));
  assert.deepEqual(checkSource("dist/@/lib/x.js", "// document and fetch in a comment\nconst s = 'window';"), []);
});

test("check-ui import parsing and layers", () => {
  assert.deepEqual(imports('import { a } from "./a.js";\nimport "./b.js";\nexport { c } from "../c.js";\nconst x = await import("y");'), ["./a.js", "./b.js", "../c.js", "import()"]);
  const layers = parseArch('[[layer]]\nname = "lib" # c\npaths = ["dist/@/lib/**"]\nmay_use = []\n');
  assert.equal(layerOf(layers, "dist/@/lib/a/b.js"), "lib");
  assert.equal(layerOf(layers, "dist/@/app.js"), null);
});

// ---------- dev server ----------

test("serve: asset paths can't escape the root; backend paths are reserved", () => {
  assert.equal(assetPath("/srv", "/@/app.js"), path.join("/srv", "@/app.js"));
  for (const bad of ["/../etc/passwd", "/a/%2e%2e/%2e%2e/x", "/a%5cb", "/%00", "/%zz", "/c:x"]) assert.equal(assetPath("/srv", bad), null, bad);
  for (const p of ["/api", "/api/v1/x", "/git/x.git/info/refs", "/mcp"]) assert.ok(isBackend(p), p);
  for (const p of ["/", "/apix", "/r/pulls/3", "/gitlab/tree/main"]) assert.ok(!isBackend(p), p);
});

const listen = (srv) => new Promise((r) => srv.listen(0, "127.0.0.1", () => r(`http://127.0.0.1:${srv.address().port}`)));
const get = (url, headers = {}) =>
  new Promise((resolve, reject) => {
    http.get(url, { headers }, (res) => {
      let body = "";
      res.on("data", (c) => {
        body += c;
        if (res.headers["content-type"]?.startsWith("text/event-stream") && body.includes("\n\n")) {
          res.destroy();
          resolve({ status: res.statusCode, type: res.headers["content-type"], body });
        }
      });
      res.on("end", () => resolve({ status: res.statusCode, type: res.headers["content-type"], body }));
    }).on("error", reject);
  });

test("serve: SPA fallback, MIME types, 404 for missing assets, API and SSE proxied", async () => {
  const dist = fs.mkdtempSync(path.join(os.tmpdir(), "aui-"));
  fs.mkdirSync(path.join(dist, "@"));
  fs.writeFileSync(path.join(dist, "index.html"), "<title>anvil</title>");
  fs.writeFileSync(path.join(dist, "@", "app.js"), "export {}");
  fs.writeFileSync(path.join(dist, "@", "manifest.webmanifest"), "{}");
  const upstream = http.createServer((req, res) => {
    if (req.url === "/api/v1/stream") {
      res.writeHead(200, { "content-type": "text/event-stream" });
      res.write("event: update\ndata: init\n\n");
      return;
    }
    res.writeHead(req.url === "/api/v1/missing" ? 404 : 200, { "content-type": "application/json" });
    res.end(JSON.stringify({ url: req.url, method: req.method }));
  });
  const up = await listen(upstream);
  const srv = createServer({ dist, upstream: up });
  const base = await listen(srv);
  try {
    const deep = await get(`${base}/anvil/pulls/3/files`);
    assert.equal(deep.status, 200);
    assert.match(deep.type, /text\/html/);
    assert.equal(deep.body, "<title>anvil</title>");
    const js = await get(`${base}/@/app.js`);
    assert.match(js.type, /text\/javascript/);
    assert.equal((await get(`${base}/@/manifest.webmanifest`)).type, "application/manifest+json");
    assert.equal((await get(`${base}/@/nope.js`)).status, 404);
    // The URL normalises to /etc/passwd, a client route: index.html, never a file outside dist.
    assert.equal((await get(`${base}/@/../../etc/passwd`)).body, "<title>anvil</title>");
    assert.equal((await get(`${base}/@/a%5c..%5cindex.html`)).status, 404);
    const api = await get(`${base}/api/v1/repos?x=1`);
    assert.deepEqual(JSON.parse(api.body), { url: "/api/v1/repos?x=1", method: "GET" });
    assert.equal((await get(`${base}/api/v1/missing`)).status, 404, "backend 404 is not turned into index.html");
    const sse = await get(`${base}/api/v1/stream`);
    assert.match(sse.body, /data: init/);
  } finally {
    srv.close();
    upstream.closeAllConnections();
    upstream.close();
    fs.rmSync(dist, { recursive: true });
  }
});

test("serve: the proxy can't be pointed at another host", async () => {
  assert.ok(isOriginForm("/api/v1/repos?x=1"));
  for (const bad of ["//evil/api/x", "/\\evil/api/x", "http://evil/api/x", "evil/api", "*", ""]) assert.ok(!isOriginForm(bad), bad);
  assert.equal(proxyTarget("http://127.0.0.1:7781/ignored", "/api/v1/x?y=1").href, "http://127.0.0.1:7781/api/v1/x?y=1");
  assert.equal(proxyTarget("http://127.0.0.1:7781", "/api/a/..//evil/x").host, "127.0.0.1:7781");

  let evilHits = 0;
  const evil = http.createServer((req, res) => (evilHits++, res.end("evil")));
  const evilUrl = await listen(evil);
  const upstream = http.createServer((req, res) => res.end(JSON.stringify({ url: req.url })));
  const up = await listen(upstream);
  const srv = createServer({ dist: os.tmpdir(), upstream: up });
  const base = new URL(await listen(srv));
  const raw = (reqPath) =>
    new Promise((resolve, reject) => {
      const r = http.request({ host: base.hostname, port: base.port, path: reqPath }, (res) => {
        let body = "";
        res.on("data", (c) => (body += c));
        res.on("end", () => resolve({ status: res.statusCode, body }));
      });
      r.on("error", reject);
      r.end();
    });
  try {
    const evilHost = new URL(evilUrl).host;
    for (const p of [`//${evilHost}/api/v1/x`, `/\\${evilHost}/api/v1/x`, `http://${evilHost}/api/v1/x`]) {
      assert.equal((await raw(p)).status, 400, p);
    }
    assert.equal(evilHits, 0, "the other host was never contacted");
    assert.deepEqual(JSON.parse((await raw("/api/v1/x?y=1")).body), { url: "/api/v1/x?y=1" });
  } finally {
    srv.close();
    upstream.close();
    evil.close();
  }
});

test("serve: upstream down is a 502 with a JSON error", async () => {
  const srv = createServer({ dist: os.tmpdir(), upstream: "http://127.0.0.1:1" });
  const base = await listen(srv);
  try {
    const r = await get(`${base}/api/v1/repos`);
    assert.equal(r.status, 502);
    assert.match(JSON.parse(r.body).error, /anvil unreachable/);
  } finally {
    srv.close();
  }
});

// ---------- stats ----------

test("stats: languages normalise from a list or a map, largest first, each in its own colour slot", () => {
  const fromList = languages([{ name: "JavaScript", loc: 30, files: 3 }, { language: "Rust", lines: 70 }, { name: "", loc: 5 }, { name: "Empty", loc: 0 }]);
  assert.deepEqual(fromList.map((l) => [l.name, l.loc, Math.round(l.pct), l.cls]), [["Rust", 70, 70, "a"], ["JavaScript", 30, 30, "g"]]);
  const fromMap = languages({ CSS: { loc: 10, files: 1 }, Shell: 30 });
  assert.deepEqual(fromMap.map((l) => [l.name, l.loc, l.files]), [["Shell", 30, 0], ["CSS", 10, 1]]);
  assert.deepEqual(languages(null), []);
  assert.deepEqual(languages("junk"), []);
  // Preferred slot taken: the next free one; all taken: shared "o".
  const s = slots(["Rust", "rust", "x", "y", "z", "w", "v", "u"]);
  assert.equal(new Set(s.slice(0, SLOTS.length)).size, SLOTS.length);
  assert.deepEqual(s.slice(0, 2), ["a", "link"]);
  assert.deepEqual(s.slice(SLOTS.length), ["o", "o"]);
});

test("stats: test % is test / (prod + test) from the counts; the server value only without counts", () => {
  const sp = split({ prod_loc: 600, test_loc: 200, docs_loc: 150, config_loc: 50, test_pct: 99 });
  assert.equal(sp.testPct, 25);
  assert.equal(sp.total, 1000);
  assert.deepEqual(sp.parts.map((p) => [p.name, p.pct]), [["prod", 60], ["test", 20], ["docs", 15], ["config", 5]]);
  assert.equal(split({ test_pct: 12.5 }).testPct, 12.5);
  assert.equal(split({}).testPct, null);
  assert.equal(split({ prod_loc: -5, test_loc: "x" }).prod, 0);
});

test("stats: pct, segments and missing fields", () => {
  assert.deepEqual([0, 0.05, 3.24, 3, 62.4, 100, NaN].map(pct), ["0%", "<0.1%", "3.2%", "3%", "62%", "100%", "0%"]);
  const segs = statsSegments([{ name: "a", pct: 50, cls: "a" }, { name: "b", pct: 0, cls: "g" }, { name: "c", pct: 30, cls: "o" }, { name: "d", pct: 20, cls: "o" }]);
  assert.deepEqual(segs.map((x) => [x.cls, x.x, x.w]), [["a", 0, 50], ["o", 50, 50]]);
  assert.equal(segs[1].label, "other 50%");
  const n = statsNormalize({});
  assert.deepEqual(n.quality, { duplication: null, testRatio: null, complexity: null, deadCode: null }, "absent baselines stay null, not 0");
  assert.deepEqual([n.languages, n.largest, n.hotspots], [[], [], []]);
  const many = statsNormalize({ largest_files: Array.from({ length: 15 }, (_, i) => ({ path: `f${i}`, lines: i })), hotspots: [{ path: "h", changes: 3 }, { path: "" }] });
  assert.equal(many.largest.length, 10);
  assert.equal(many.largest[3].loc, 3);
  assert.deepEqual(many.hotspots.map((h) => [h.path, h.changes]), [["h", 3]]);
  assert.equal(statsNormalize({ gatekeeper: { duplication_ceiling: 0, test_ratio_ceiling: "1.00" } }).quality.testRatio, 1);
});

test("caps: stats is probed per repo, a 404 tries the next repo, a listed server isn't probed", async () => {
  const calls = [];
  const api = (byRepo) => ({
    stats: async (r, ref) => {
      calls.push(`${r}@${ref}`);
      const v = byRepo[r];
      if (v instanceof Error) throw v;
      return v;
    },
    prs: async () => [],
  });
  const repos = [{ name: "empty", default_branch: "main" }, { name: "full", default_branch: "staging" }];
  assert.equal(await detectStats(api({ empty: new ApiError(404, "no commits"), full: { languages: [] } }), repos, createCaps()), true);
  assert.deepEqual(calls, ["empty@main", "full@staging"]);
  const all404 = api({ empty: new ApiError(404, "nope"), full: new ApiError(404, "nope") });
  assert.equal(await detectStats(all404, repos, createCaps()), false);
  assert.equal(await detectStats(api({ empty: new ApiError(500, "boom") }), repos, createCaps()), true, "a 500 is still the route");
  assert.equal(await detectStats(api({ empty: new ApiError(0, "down") }), repos, createCaps()), false, "no answer is no evidence");
  assert.equal(await detectStats(api({}), [], createCaps()), false);
  calls.length = 0;
  const listed = await detect({ health: async () => ({ features: ["browse"] }) }, repos);
  assert.equal(await detectStats(api({ empty: {} }), repos, listed), false);
  assert.equal(await detectStats(api({ empty: {} }), repos, listed.with("stats")), true);
  assert.deepEqual(calls, [], "health listed the features: no probe");
  assert.ok(createCaps().with("stats").has("stats"));
});

test("stats tab, strip and page appear only when the server has stats", () => {
  const route = match("/r/pulls");
  const off = shell(ctxFor(route, DATA), VIEWS.prs(ctxFor(route, DATA))).html;
  assert.ok(!off.includes(">stats<") && !off.includes('class="strip"'));
  const ctx = ctxFor(route, DATA, { stats: true });
  const on = shell(ctx, VIEWS.prs(ctx)).html;
  assert.ok(on.includes(">stats<"));
  assert.match(on, /<a class="strip" href="\/r\/stats">/);
  assert.match(on, /prod 70% \/ test 30%/);
  assert.ok(ctx.read.includes("stats:r:main"), "strip reads the default branch's stats");
  assert.match(VIEWS.stats(ctxFor(match("/r/stats"), DATA)).body.html, /stats not available on this server/);
  // No strip on the stats page itself, nor while loading or when there are no languages.
  const sctx = ctxFor(match("/r/stats"), DATA, { stats: true });
  assert.ok(!shell(sctx, VIEWS.stats(sctx)).html.includes('class="strip"'));
  assert.equal(strip(ctxFor(route, { repos: DATA.repos }, { stats: true })).html, "");
  assert.equal(strip(ctxFor(route, { repos: DATA.repos, "stats:r:main": { languages: [] } }, { stats: true })).html, "");
  assert.equal(strip(ctxFor(match("/"), DATA, { stats: true })).html, "");
});

test("stats page: language table, split, quality cards, files link to blobs on the ref", () => {
  const data = { ...DATA, "stats:r:staging": { ...DATA["stats:r:main"], ref: "staging", gatekeeper: { duplication_ceiling: 0, test_ratio_ceiling: 1.5 } } };
  const out = VIEWS.stats(ctxFor(match("/r/stats/staging"), data, { stats: true, browse: true })).body.html;
  assert.match(out, /<option value="\/r\/stats\/staging" selected>\* staging<\/option>/);
  assert.match(out, /<td><i class="sd k-a"><\/i>Rust<\/td><td>94%<\/td><td>900<\/td><td>12<\/td>/);
  assert.match(out, /<rect class="k-o" /, "languages past the colour slots share 'other'");
  assert.match(out, /lines <span class="fg">1,050<\/span>/);
  assert.match(out, /test 30% of code/);
  assert.match(out, /duplication ceiling<\/div><b class="">0<\/b>/, "a 0 ceiling is shown, not dropped");
  assert.match(out, /test ratio ceiling<\/div><b class="">1.50<\/b>/);
  const one = VIEWS.stats(ctxFor(match("/r/stats"), DATA, { stats: true })).body.html;
  assert.match(one, /test ratio ceiling<\/div><b class="">1.00<\/b>/, "ratios keep two decimals like the ratchet file");
  assert.match(out, /complexity baseline<\/div><b class="">—<\/b>/);
  assert.match(out, /failing 1\/2/, "checks for the stats commit");
  assert.ok(out.includes(`href="${esc(href.blob("r", "staging", `src/${H}.rs`))}"`), "largest file opens the blob on the same ref");
  assert.match(out, /7 commits/);
  const noBrowse = VIEWS.stats(ctxFor(match("/r/stats"), DATA, { stats: true })).body.html;
  assert.ok(!noBrowse.includes("/blob/"), "no blob links without git browse");
  assert.match(VIEWS.stats(ctxFor(match("/r/stats"), { repos: DATA.repos }, { stats: true })).body.html, /aria-busy="true"/);
  assert.match(VIEWS.stats(ctxFor(match("/r/stats"), { repos: DATA.repos, "stats:r:main": {} }, { stats: true })).body.html, /no source files/);
});

// ---------- search ----------

test("search normalize: paths or objects, per-item repo/ref, default ref, bad rows dropped", () => {
  const refOf = (r) => ({ r: "main", s: "trunk" })[r] || "";
  const one = normalize(
    { files: ["a.rs", { path: "b/c.rs", ref: "dev" }, "", 3, null], matches: [{ path: "a.rs", line: 4, text: "x" }, { path: "a.rs", line: 0 }, { path: "", line: 1 }, { line: 2 }, { path: "q", line: "7" }] },
    { repo: "r", refOf },
  );
  assert.deepEqual(one.files, [
    { repo: "r", ref: "main", path: "a.rs" },
    { repo: "r", ref: "dev", path: "b/c.rs" },
  ]);
  assert.deepEqual(one.matches, [
    { repo: "r", ref: "main", path: "a.rs", line: 4, text: "x" },
    { repo: "r", ref: "main", path: "q", line: 7, text: "" },
  ]);
  // Cross-repo: items without a repo can't be linked, so they're dropped.
  const all = normalize({ files: ["orphan", { repo: "s", path: "x" }], matches: [{ repo: "r", path: "y", line: 1, text: "t" }, { path: "z", line: 1 }] }, { refOf });
  assert.deepEqual(all, { files: [{ repo: "s", ref: "trunk", path: "x" }], matches: [{ repo: "r", ref: "main", path: "y", line: 1, text: "t" }] });
  const grouped = normalize({ results: [{ repo: "s", ref: "v1", files: ["f"], matches: [{ path: "f", line: 2, text: "" }] }, null] }, { refOf });
  assert.deepEqual(grouped.files, [{ repo: "s", ref: "v1", path: "f" }]);
  assert.equal(grouped.matches[0].ref, "v1");
  assert.deepEqual(normalize({ ref: "dev", files: ["f"] }, { repo: "r" }).files, [{ repo: "r", ref: "dev", path: "f" }]);
  assert.deepEqual(normalize(null), { files: [], matches: [] });
  assert.deepEqual(normalize({ files: ["f"] }, { repo: "r" }).files[0].ref, "HEAD");
});

test("search byFile groups lines in first-seen order", () => {
  const m = (path, line, repo = "r") => ({ repo, ref: "main", path, line, text: "" });
  const g = byFile([m("a", 1), m("b", 5), m("a", 9), m("a", 2, "s")]);
  assert.deepEqual(g.map((x) => [x.repo, x.path, x.lines.map((l) => l.line)]), [["r", "a", [1, 9]], ["r", "b", [5]], ["s", "a", [2]]]);
});

test("search segments mark every case-insensitive hit and keep the text", () => {
  assert.deepEqual(segments("Foo foo bar", "foo"), [["Foo", true], [" ", false], ["foo", true], [" bar", false]]);
  assert.deepEqual(segments("abc", ""), [["abc", false]]);
  assert.deepEqual(segments("abc", "  "), [["abc", false]]);
  assert.deepEqual(segments("", "x"), [["", false]]);
  assert.deepEqual(segments("aaa", "aa"), [["aa", true], ["a", false]]);
  assert.deepEqual(segments(" x ", " x "), [[" ", false], ["x", true], [" ", false]]);
  for (const [t, q] of [[H, "script"], ["İstanbul", "i"], ["x".repeat(50), "xx"]]) assert.equal(segments(t, q).map(([s]) => s).join(""), t);
});

test("search results link to the blob line, highlight the query and stay inert", () => {
  const data = { ...DATA, "search:r:fn": { files: ["src/a b.rs"], matches: [{ path: "src/a b.rs", line: 12, text: "pub fn main() <b>" }] } };
  const ctx = ctxFor(match("/r/search", "?q=fn"), data, { browse: true });
  const out = VIEWS.search(ctx).body.html;
  assertInert(out);
  assert.ok(out.includes('href="/r/blob/main/src/a%20b.rs#L12"'), out);
  assert.ok(out.includes('href="/r/blob/main/src/a%20b.rs"'));
  assert.ok(out.includes('<span class="ln">12</span>'));
  assert.ok(out.includes("pub <mark>fn</mark> main() &lt;b&gt;"));
  assert.deepEqual(ctx.read, ["search:r:fn", "repos"]);
  // Cross-repo results name the repo and link into it.
  const g = ctxFor(match("/", "?view=search&q=x"), DATA, { browse: true });
  const gout = VIEWS.search(g).body.html;
  assert.deepEqual(g.read, ["search::x", "repos"]);
  assert.ok(gout.includes('href="/r/blob/'));
  assert.ok(gout.includes('<span class="m">r / </span>'));
  // Without cached repos or branches, search fetches only the search query and links via HEAD.
  const cold = ctxFor(match("/r/search", "?q=fn"), { "search:r:fn": data["search:r:fn"] }, { browse: true });
  const coldOut = VIEWS.search(cold).body.html;
  assert.deepEqual(cold.read, ["search:r:fn"]);
  assert.ok(coldOut.includes('href="/r/blob/HEAD/src/a%20b.rs"'));
});

test("search page: empty query fetches nothing; 404, errors, loading, no matches and no browse", () => {
  const ctx = ctxFor(match("/r/search", "?q=%20%20"), {}, { browse: true });
  VIEWS.search(ctx);
  assert.deepEqual(ctx.read, []);
  const at = (entry) => {
    const c = ctxFor(match("/r/search", "?q=x"), {}, { browse: true });
    c.data = () => entry;
    return VIEWS.search(c).body.html;
  };
  assert.ok(at({ has: false, error: Object.assign(new Error("nope"), { status: 404 }) }).includes("search not available on this server"));
  assert.ok(at({ has: false, error: Object.assign(new Error("<b>boom</b>"), { status: 500 }) }).includes("&lt;b&gt;boom"));
  assert.ok(at({ has: false, error: null }).includes('aria-busy="true"'));
  assert.ok(at({ has: true, data: { files: [], matches: [] } }).includes("no matches"));
  assert.ok(VIEWS.search(ctxFor(match("/r/search", "?q=x"), DATA)).body.html.includes("not available on this server"));
  assert.equal(searchKey("r", " x "), "search:r:x");
});

test("search modal: caps rows, offers all results, scoped to the repo or all repos", () => {
  const files = Array.from({ length: SHEET_FILES + 3 }, (_, i) => `f${i}.rs`);
  const matches = Array.from({ length: SHEET_LINES + 5 }, (_, i) => ({ path: `m${i % 3}.rs`, line: i + 1, text: "x" }));
  const ctx = ctxFor(match("/r/pulls"), { ...DATA, "search:r:x": { files, matches } }, { browse: true, ui: { sheet: "search", search: { text: "x ", q: "x " } } });
  const out = shell(ctx, VIEWS.prs(ctx)).html;
  assertInert(out);
  assert.ok(out.includes('class="sheet find"'));
  assert.equal((out.match(/data-hit href="\/r\/blob\/main\/f/g) || []).length, SHEET_FILES);
  assert.equal((out.match(/#L\d+"/g) || []).length, SHEET_LINES);
  assert.ok(out.includes(`all ${files.length + matches.length} results`));
  assert.ok(out.includes('href="/r/search?q=x"'));
  assert.ok(out.includes('placeholder="search r"'));
  assert.ok(out.includes('data-search="sheet"') && out.includes('value="x "'));
  const home = ctxFor(match("/"), DATA, { browse: true, ui: { sheet: "search", search: { text: "", q: "" } } });
  const hout = searchSheet(home).html;
  assert.ok(hout.includes('placeholder="search all repos"'));
  assert.deepEqual(home.read, [], "an empty modal fetches nothing");
});

test("header search button and modal only with browse; blob highlights the #L line", () => {
  const route = match("/r/pulls");
  const withB = shell(ctxFor(route, DATA, { browse: true }), VIEWS.prs(ctxFor(route, DATA, { browse: true }))).html;
  const without = shell(ctxFor(route, DATA, { ui: { sheet: "search" } }), VIEWS.prs(ctxFor(route, DATA))).html;
  assert.match(withB, /data-act="search-open"[^>]*aria-label="search"/);
  assert.ok(!without.includes("search-open") && !without.includes("sheet find"));
  const blob = (target) => VIEWS.blob(ctxFor(match("/r/blob/main/x.rs"), DATA, { browse: true, target })).body.html;
  assert.ok(blob("L2").includes('<tr id="L2" class="hl">'));
  assert.ok(!blob("L2").includes('<tr id="L1" class="hl">'));
  assert.ok(!blob(null).includes('class="hl"'));
});

// ---------- inline PR diff comments ----------

test("comments lib: inline anchors, line keys and grouping", () => {
  assert.ok(isInline({ file_path: "a", line: 1, side: "new" }));
  for (const bad of [{}, { file_path: "", line: 1, side: "new" }, { file_path: "a", line: 0, side: "new" }, { file_path: "a", line: 1.5, side: "old" }, { file_path: "a", line: 1, side: "left" }, null])
    assert.ok(!isInline(bad), JSON.stringify(bad));
  const [f] = parseDiff("diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -3,2 +3,2 @@\n ctx\n-old\n+new\n\\ No newline at end of file\n");
  const [ctx, del, add, nl] = f.hunks[0].lines;
  assert.deepEqual(anchorOf("x", ctx), { file_path: "x", side: "new", line: 3 }, "context anchors to the new side");
  assert.deepEqual(anchorOf("x", del), { file_path: "x", side: "old", line: 4 });
  assert.deepEqual(anchorOf("x", add), { file_path: "x", side: "new", line: 4 });
  assert.equal(anchorOf("x", nl), null);
  const g = byLine([
    { id: 2, file_path: "x", side: "new", line: 4, created_at: 5 },
    { id: 1, file_path: "x", side: "new", line: 4, created_at: 5 },
    { id: 3, file_path: "x", side: "old", line: 4, created_at: 1 },
    { id: 4, body: "general" },
  ]);
  assert.deepEqual([...g.keys()], [lineKey("x", "new", 4), lineKey("x", "old", 4)]);
  assert.deepEqual(g.get(lineKey("x", "new", 4)).map((c) => c.id), [1, 2], "oldest first, id breaks ties");
  assert.notEqual(lineKey("a:1", "new", 2), lineKey("a", "new", 12), "keys can't collide across paths");
});

const LC_DIFF = { diff: "diff --git a/src/x.rs b/src/x.rs\n--- a/src/x.rs\n+++ b/src/x.rs\n@@ -1,3 +1,3 @@\n keep\n-gone\n+here\n tail\n" };
const lcData = (comments) => ({ ...DATA, [`diff:r:2@${SHA}`]: LC_DIFF, "prcomments:r:2": comments });
const lc = (id, side, line, body = `body ${id}`) => ({ id, repo: "r", number: 2, author: "ann", body, created_at: NOW - id, file_path: "src/x.rs", line, side });
// Rows of the diff table in order, each as its text with tags dropped.
const rowsOf = (out) => [...out.matchAll(/<tr[^>]*>([\s\S]*?)<\/tr>/g)].map((m) => m[0]);

test("files tab: '+' on every diff line with its side and number, unified and split", () => {
  const route = match("/r/pulls/2/files");
  const plusOf = (out) => [...out.matchAll(/data-act="line-comment" data-path="([^"]*)" data-side="(\w+)" data-line="(\d+)"/g)].map((m) => `${m[1]} ${m[2]} ${m[3]}`);
  const uni = VIEWS.pr(ctxFor(route, lcData([]))).body.html;
  assert.deepEqual(plusOf(uni), ["src/x.rs new 1", "src/x.rs old 2", "src/x.rs new 2", "src/x.rs new 3"]);
  const spl = VIEWS.pr(ctxFor(route, lcData([]), { wide: true, prefs: { diff: "split" } })).body.html;
  assert.match(spl, /table class="diff s"/);
  assert.deepEqual(plusOf(spl), ["src/x.rs new 1", "src/x.rs old 2", "src/x.rs new 2", "src/x.rs new 3"], "context lines get one '+', on the right");
  // Commit and compare diffs aren't PRs: no '+'.
  const commit = VIEWS.commit(ctxFor(match(`/r/commit/${SHA}`), DATA, { browse: true })).body.html;
  assert.ok(!commit.includes("line-comment"));
});

test("files tab: comments sit under their exact line, on the right side, in both layouts", () => {
  const route = match("/r/pulls/2/files");
  const data = lcData([lc(1, "old", 2, "on gone"), lc(2, "new", 2, "on here"), lc(3, "new", 3, "on tail"), lc(4, "new", 50, "moved on"), { ...lc(5, "new", 1), file_path: undefined, body: "general" }]);
  const uni = rowsOf(VIEWS.pr(ctxFor(route, data)).body.html);
  const at = (rows, text) => rows.findIndex((r) => r.includes(text));
  assert.equal(at(uni, "on gone"), at(uni, ">gone<") + 1, "old-side comment right under the removed line");
  assert.equal(at(uni, "on here"), at(uni, ">here<") + 1);
  assert.equal(at(uni, "on tail"), at(uni, ">tail<") + 1);
  const page = VIEWS.pr(ctxFor(route, data)).body.html;
  assert.ok(!page.includes("general"), "general comments stay off the diff");
  assert.match(page, /class="fmeta lcs"[\s\S]*on new line 50[\s\S]*moved on/, "a comment on a line no longer in the diff is kept under the file");
  assert.match(page, /4 comments/);
  assert.match(page, /id="c2"/);
  const spl = rowsOf(VIEWS.pr(ctxFor(route, data, { wide: true, prefs: { diff: "split" } })).body.html);
  const pair = at(spl, ">gone<");
  assert.equal(pair, at(spl, ">here<"), "gone/here share a split row");
  assert.equal(at(spl, "on gone"), pair + 1);
  assert.equal(at(spl, "on here"), pair + 2);
  assert.equal(spl.filter((r) => r.includes("on tail")).length, 1, "a context line's comment shows once in split");
});

test("files tab: '+' opens one composer under that line; send carries the anchor; busy disables it", () => {
  const route = match("/r/pulls/2/files");
  const line = { file_path: "src/x.rs", side: "old", line: 2 };
  const dk = draftKey("r", 2, line);
  const out = VIEWS.pr(ctxFor(route, lcData([]), { ui: { line }, drafts: { [`anvil.draft.${dk}`]: "draft <b>" } })).body.html;
  const rows = rowsOf(out);
  const i = rows.findIndex((r) => r.includes("data-composer"));
  assert.ok(rows[i - 1].includes(">gone<"), "composer right under the line");
  assert.equal(out.match(/data-composer/g).length, 1);
  assert.ok(out.includes("draft &lt;b&gt;</textarea>"));
  assert.match(out, /data-act="line-send" data-path="src\/x.rs" data-side="old" data-line="2" data-dk="lc:r#2:old:2:src\/x.rs" data-submit/);
  assert.match(out, /data-act="line-cancel"/);
  const busy = VIEWS.pr(ctxFor(route, lcData([]), { ui: { line, busy: "line-comment" } })).body.html;
  assert.match(busy, /<button[^>]*data-act="line-send"[^>]* disabled/);
  const err = VIEWS.pr(ctxFor(route, lcData([]), { ui: { line, err: { act: "line-comment", message: "comment body is empty" } } })).body.html;
  assert.match(err, /role="alert">comment body is empty</);
});

test("files tab: no '+' while comments load or on a server without the route; other errors show", () => {
  const route = match("/r/pulls/2/files");
  const withEntry = (entry) => {
    const ctx = ctxFor(route, { ...DATA, [`diff:r:2@${SHA}`]: LC_DIFF });
    const base = ctx.data.bind(ctx);
    ctx.data = (k, ...rest) => (k === "prcomments:r:2" ? entry : base(k, ...rest));
    return VIEWS.pr(ctx).body.html;
  };
  const loading = withEntry({ has: false, data: undefined, error: null, loading: true });
  assert.ok(!loading.includes("line-comment") && loading.includes(">here<"), "diff shows, '+' waits");
  const old = withEntry({ has: false, data: undefined, error: new ApiError(404, "not found"), loading: false });
  assert.ok(!old.includes("line-comment") && !old.includes('role="alert"'), "older anvil: just the diff");
  const down = withEntry({ has: false, data: undefined, error: new ApiError(500, "db <locked>"), loading: false });
  assert.match(down, /role="alert">db &lt;locked&gt;</);
});

test("conversation tab lists inline comments, linking to their line; a deep link opens the file", () => {
  const data = lcData([lc(7, "old", 2, "**why** gone")]);
  const conv = VIEWS.pr(ctxFor(match("/r/pulls/2"), data)).body.html;
  assert.match(conv, /<a href="\/r\/pulls\/2\/files#c7">src\/x.rs:2<\/a> <span class="m">\(old\)<\/span>/);
  assert.ok(conv.includes("<strong>why</strong> gone"));
  const route = match("/r/pulls/2/files");
  assert.match(VIEWS.pr(ctxFor(route, data, { prefs: { collapse: 1 } })).body.html, /show 4 lines/);
  const deep = VIEWS.pr(ctxFor(route, data, { prefs: { collapse: 1 }, target: "c7" })).body.html;
  assert.match(deep, /id="c7"/, "the targeted comment's file is opened");
  assert.ok(!VIEWS.pr(ctxFor(match("/r/pulls/2/checks"), data)).body.html.includes("why"), "checks tab doesn't fetch comments");
});

test("split toggle shows only on wide screens, follows the pref and is stored", () => {
  const route = match("/r/pulls/2/files");
  const toggles = (out) => [...out.matchAll(/<button[^>]*data-pref="diff" data-val="(\w+)"[^>]*class="(\w*)"/g)].map((m) => `${m[1]}:${m[2]}`);
  assert.deepEqual(toggles(VIEWS.pr(ctxFor(route, lcData([]))).body.html), [], "phone: no toggle");
  assert.deepEqual(toggles(VIEWS.pr(ctxFor(route, lcData([]), { wide: true })).body.html), ["unified:on", "split:"]);
  assert.deepEqual(toggles(VIEWS.pr(ctxFor(route, lcData([]), { wide: true, prefs: { diff: "split" } })).body.html), ["unified:", "split:on"]);
  assert.deepEqual(toggles(VIEWS.commit(ctxFor(match(`/r/commit/${SHA}`), DATA, { browse: true, wide: true })).body.html), ["unified:on", "split:"]);
  const store = memStorage();
  assert.ok(createPrefs(store).set("diff", "split"));
  assert.equal(createPrefs(store).get("diff"), "split", "survives a reload");
  assert.ok(!createPrefs(store).set("diff", "sideways"));
});

// ---------- promote staging -> main ----------

const promoPr = (n, extra = {}) => ({ ...evilPr("main"), number: n, head_branch: "staging", base_branch: "main", ...extra });

test("promote pair: only staging into a protected base; reuses the oldest open PR", () => {
  assert.deepEqual(promotionPair("main", "staging"), { from: "staging", to: "main" });
  assert.deepEqual(promotionPair("master", "staging"), { from: "staging", to: "master" });
  for (const [b, h] of [["staging", "main"], ["main", "drover/x"], ["release", "staging"], ["main", "main"]]) assert.equal(promotionPair(b, h), null, `${b}...${h}`);
  const prs = [promoPr(9), promoPr(4), promoPr(3, { state: "merged" }), promoPr(2, { base_branch: "master" }), promoPr(1, { head_branch: "drover/x" })];
  assert.equal(openPromotion(prs, PROMOTE).number, 4);
  assert.equal(openPromotion([], PROMOTE), null);
  assert.equal(openPromotion(undefined, PROMOTE), null);
});

test("promotion PR lists its commits, capped, and has a fixed title", () => {
  const commits = Array.from({ length: 52 }, (_, i) => ({ sha: `${i}`.padStart(40, "c"), summary: `s${i}` }));
  const p = promotionPr(commits);
  assert.equal(p.head_branch, "staging");
  assert.equal(p.base_branch, "main");
  assert.equal(p.title, "release: promote staging to main");
  assert.match(p.body, /^Promotes 52 commits:/);
  assert.match(p.body, /- ccccccc s0\n/);
  assert.match(p.body, /- … and 2 more$/);
  assert.equal(p.body.split("\n").filter((l) => l.startsWith("- ")).length, 51);
  assert.equal(promotionPr([]).body, "");
  assert.match(promotionPr([{ sha: SHA, summary: "x" }]).body, /^Promotes 1 commit:/);
});

function promoApi({ open = [], mergeErr = null } = {}) {
  const calls = [];
  return {
    calls,
    prs: async (repo, o) => {
      calls.push(["prs", repo, o]);
      return open;
    },
    createPr: async (repo, body) => {
      calls.push(["createPr", repo, body]);
      return { ...promoPr(11), ...body };
    },
    merge: async (repo, n, body) => {
      calls.push(["merge", repo, n, body]);
      if (mergeErr) throw mergeErr;
      return { ...promoPr(n), state: "merged", merge_sha: "f".repeat(40) };
    },
  };
}

test("promote opens a PR when none is open, merges it with allow_main and reports each step", async () => {
  const api = promoApi();
  const steps = [];
  const merge = mergeBody({ base: "main", typed: "main", actor: "me" });
  const res = await promote(api, "r", { merge, commits: [{ sha: SHA, summary: "x" }], onStep: (s) => steps.push(s) });
  assert.equal(res.merge_sha, "f".repeat(40));
  assert.deepEqual(api.calls.map((c) => c[0]), ["prs", "createPr", "merge"]);
  assert.equal(api.calls[0][2], true, "asks for open PRs only");
  assert.equal(api.calls[1][2].base_branch, "main");
  assert.deepEqual({ ...api.calls[2][3] }, { allow_main: true, actor: "me" });
  assert.deepEqual(steps.map((s) => s.step), ["find", "open", "merge", "done"]);
  assert.equal(steps[3].pr, 11);
  assert.equal(steps[3].sha, "f".repeat(40));
});

test("promote reuses an open PR, refuses a PR with the wrong branches, and surfaces merge errors", async () => {
  const merge = mergeBody({ base: "main", typed: "main" });
  const reuse = promoApi({ open: [promoPr(5)] });
  await promote(reuse, "r", { merge });
  assert.deepEqual(reuse.calls.map((c) => c[0]), ["prs", "merge"]);
  assert.equal(reuse.calls[1][2], 5);
  // A create that comes back with another base never gets the allow_main body.
  const odd = promoApi();
  odd.createPr = async () => promoPr(6, { base_branch: "staging" });
  await assert.rejects(promote(odd, "r", { merge }), /not staging → main/);
  assert.ok(!odd.calls.some((c) => c[0] === "merge"));
  const fail = promoApi({ open: [promoPr(5)], mergeErr: new ApiError(400, "refusing to merge PR r #5: required checks not passing") });
  const steps = [];
  await assert.rejects(promote(fail, "r", { merge, onStep: (s) => steps.push(s.step) }), /required checks not passing/);
  assert.deepEqual(steps, ["find", "merge"]);
});

test("compare offers promote only for main...staging with commits ahead", () => {
  const pair = promotionPair("main", "staging");
  assert.match(promoteButton(pair, { ahead_by: 3 }).html, /data-arg="promote"/);
  assert.equal(promoteButton(pair, { ahead_by: 0 }).html, "");
  assert.equal(promoteButton(null, { ahead_by: 3 }).html, "");
  const page = (spec, ahead, sheet) => {
    const [base, head] = spec.split("...");
    const ctx = ctxFor(match(`/r/compare/${spec}`), { ...DATA, [`compare:r:${spec}`]: { ...browse.compare, base, head, ahead_by: ahead } }, { browse: true, ui: { sheet } });
    return VIEWS.compare(ctx);
  };
  assert.match(page("main...staging", 1).body.html, /promote staging → main…/);
  assert.doesNotMatch(page("main...staging", 0).body.html, /data-arg="promote"/);
  assert.doesNotMatch(page("staging...main", 1).body.html, /data-arg="promote"/);
  assert.doesNotMatch(page("main...drover/x", 1).body.html, /data-arg="promote"/);
  assert.equal(page("main...staging", 1).sheet, undefined);
  assert.match(page("main...staging", 1, "promote").sheet.html, /data-act="promote-confirm"/);
  assert.equal(page("main...drover/x", 1, "promote").sheet, undefined);
});

test("promote sheet: typing main enables it; shows the PR it reuses, progress, errors and the result", () => {
  const pair = PROMOTE;
  const cmp = { ...browse.compare, ahead_by: 2 };
  const ui = (extra = {}) => ({ typed: "", busy: null, err: null, promote: null, ...extra });
  const sh = (o = {}) => promoteSheet({ repo: "r", pair, cmp, pr: null, runs: [], ...o }).html;
  const disabled = /<button[^>]*data-act="promote-confirm"[^>]* disabled/;
  assert.match(sh({ ui: ui() }), /data-ui="typed"/);
  assert.match(sh({ ui: ui() }), disabled);
  assert.match(sh({ ui: ui({ typed: "mai" }) }), disabled);
  assert.match(sh({ ui: ui({ typed: "Main" }) }), disabled);
  assert.doesNotMatch(sh({ ui: ui({ typed: "main" }) }), disabled);
  assert.match(sh({ ui: ui({ typed: "main", busy: "promote" }) }), disabled, "no second click while running");
  assert.match(sh({ ui: ui() }), /data-base="main"/);
  assert.match(sh({ ui: ui() }), /opens a promotion PR/);
  assert.match(sh({ ui: ui(), pr: promoPr(5) }), /merges open <a href="\/r\/pulls\/5">#5<\/a>/);
  assert.match(sh({ ui: ui(), runs: [{ name: "drover/checks", state: "fail" }] }), /✕ drover\/checks/);
  assert.match(sh({ ui: ui({ busy: "promote", promote: { step: "merge", pr: 5 } }) }), /merging <a href="\/r\/pulls\/5">#5<\/a>…/);
  assert.match(sh({ ui: ui({ err: { act: "promote", message: "head moved" } }) }), /role="alert">head moved/);
  // Merge failed after the PR was opened: name the PR left open, not "merging…".
  const left = sh({ ui: ui({ promote: { step: "merge", pr: 5 }, err: { act: "promote", message: "checks failing" } }) });
  assert.match(left, /<a href="\/r\/pulls\/5">#5<\/a> still open/);
  assert.doesNotMatch(left, /merging/);
  assert.match(left, /role="alert">checks failing/);
  const done = sh({ ui: ui({ promote: { step: "done", pr: 5, sha: "e".repeat(40) } }) });
  assert.match(done, /✓ merged <a href="\/r\/pulls\/5">#5<\/a> as <span class="sha">eeeeeee<\/span>/);
  assert.doesNotMatch(done, /promote-confirm|data-ui="typed"|opens a promotion PR/);
});

test("check-ui still allows allow_main only in lib/merge.js", () => {
  for (const f of ["dist/@/api/promote.js", "dist/@/lib/promote.js", "dist/@/views/promote.js"]) {
    assert.doesNotMatch(fs.readFileSync(f, "utf8"), /allow_main\s*:/, f);
  }
});

// ---------- repo settings ----------

test("settings lists: commas or whitespace, no empties or duplicates; leak refusals parsed", () => {
  assert.deepEqual(parseList(" main, release/*\nstaging,,main "), ["main", "release/*", "staging"]);
  assert.deepEqual(parseList(""), []);
  assert.equal(showList(["a", "b"]), "a, b");
  assert.deepEqual(leakHits("mirror push refused — potential secret leak detected: TOKEN in refs/heads/main:a.txt; KEY in refs/heads/main:b"), ["TOKEN in refs/heads/main:a.txt", "KEY in refs/heads/main:b"]);
  assert.equal(leakHits("git push origin main failed: denied"), null);
  assert.equal(leakHits(undefined), null);
});

test("settings tab is on every repo page; protection shows only when the server has it", () => {
  const route = match("/r/settings");
  const nav = shell(ctxFor(route, DATA), VIEWS.settings(ctxFor(route, DATA))).html;
  assert.match(nav, /aria-current="page"><span class="t">settings</);
  const without = VIEWS.settings(ctxFor(route, DATA)).body.html;
  assert.match(without, /branch protection.*not available on this server/s);
  assert.match(without, /data-act="mirror-push"/);
  const ctx = ctxFor(route, DATA, { protection: true });
  const withP = VIEWS.settings(ctx).body.html;
  assert.ok(ctx.read.includes("protection:r"));
  const k = settingKeys("r");
  assert.match(withP, new RegExp(`data-draft="${k.branches}"[^>]*value="main, &lt;script`));
  assert.match(withP, /data-act="protection-save"/);
  assert.match(withP, new RegExp(`data-draft="${k.branch}"[^>]*value="main"`), "mirror branch defaults to the default branch");
  // A draft wins over the server value.
  const drafted = VIEWS.settings(ctxFor(route, DATA, { protection: true, drafts: { [`anvil.draft.${k.checks}`]: "ci/x" } })).body.html;
  assert.match(drafted, new RegExp(`data-draft="${k.checks}"[^>]*value="ci/x"`));
  // A cleared field stays cleared (an empty draft is still a draft); clear() falls back to the server.
  const cleared = ctxFor(route, DATA, { protection: true });
  cleared.drafts.set(k.checks, "");
  cleared.drafts.set(k.branches, "");
  const emptied = VIEWS.settings(cleared).body.html;
  assert.match(emptied, new RegExp(`data-draft="${k.checks}"[^>]*value=""`));
  assert.match(emptied, new RegExp(`data-draft="${k.branches}"[^>]*value=""`));
  cleared.drafts.clear(k.checks);
  assert.doesNotMatch(VIEWS.settings(cleared).body.html, new RegExp(`data-draft="${k.checks}"[^>]*value=""`));
  assert.match(VIEWS.settings(ctxFor(route, {}, { protection: true })).body.html, /aria-busy="true"/);
});

test("settings: save and push results, leak-check refusal listed, buttons off while busy", () => {
  const route = match("/r/settings");
  const page = (ui) => VIEWS.settings(ctxFor(route, DATA, { protection: true, ui })).body.html;
  assert.match(page({ done: { act: "protection-save" } }), /✓ saved/);
  assert.match(page({ err: { act: "protection-save", message: "bad pattern" } }), /role="alert">bad pattern/);
  const ok = page({ done: { act: "mirror-push", branch: "main", sha: "d".repeat(40) } });
  assert.match(ok, /✓ leak check passed.*pushed <span class="sha">main<\/span> at <span class="sha">ddddddd<\/span>/s);
  const leak = page({ err: { act: "mirror-push", message: "mirror push refused — potential secret leak detected: TOKEN in refs/heads/main:a.txt; KEY in refs/heads/main:b" } });
  assert.match(leak, /✕ leak check refused the push/);
  assert.match(leak, /TOKEN in refs\/heads\/main:a\.txt<\/div><div class="m small">KEY in refs\/heads\/main:b/);
  assert.match(page({ err: { act: "mirror-push", message: "remote URL is required" } }), /role="alert">remote URL is required/);
  const busy = page({ busy: "mirror-push" });
  assert.match(busy, /<button[^>]*data-act="mirror-push"[^>]* disabled/);
  assert.match(busy, /<button[^>]*data-act="protection-save"[^>]* disabled/);
});

test("caps: protection is probed via /protection alongside browse", async () => {
  const api = (protection) => ({ health: async () => ({ ok: true }), branches: async () => [], protection, prs: async () => [] });
  assert.ok((await detect(api(async () => ({ protected_branches: [] })), [{ name: "r" }])).has("protection"));
  assert.equal((await detect(api(async () => Promise.reject(new ApiError(404, "no route"))), [{ name: "r" }])).has("protection"), false);
  assert.equal((await detect(api(async () => Promise.reject(new ApiError(0, "network"))), [{ name: "r" }])).has("protection"), false);
  assert.ok((await detect({ health: async () => ({ features: ["protection"] }) }, [])).has("protection"));
});

// ---------- PWA ----------

const REPO = path.resolve(path.dirname(new URL(import.meta.url).pathname), "..");

// A throwaway copy of the PWA files (index.html, manifest, icons, master logo) to break on purpose.
function pwaFixture() {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "aui-pwa-"));
  for (const f of ["dist/index.html", "assets/logo/anvil.svg", ...fs.readdirSync(path.join(REPO, "dist/@")).filter((f) => /^(icon|manifest)/.test(f)).map((f) => `dist/@/${f}`)]) {
    fs.mkdirSync(path.dirname(path.join(root, f)), { recursive: true });
    fs.copyFileSync(path.join(REPO, f), path.join(root, f));
  }
  const mf = path.join(root, "dist/@/manifest.webmanifest");
  const edit = (fn) => fs.writeFileSync(mf, JSON.stringify(fn(JSON.parse(fs.readFileSync(mf, "utf8")))));
  const html = (fn) => fs.writeFileSync(path.join(root, "dist/index.html"), fn(fs.readFileSync(path.join(root, "dist/index.html"), "utf8")));
  return { root, edit, html, done: () => fs.rmSync(root, { recursive: true }) };
}

test("pwa: the shipped manifest, icons and head tags pass", () => {
  assert.deepEqual(checkPwa(REPO), []);
  const m = JSON.parse(fs.readFileSync(path.join(REPO, "dist/@/manifest.webmanifest"), "utf8"));
  assert.equal(m.display, "standalone");
  for (const n of [180, 192, 512]) assert.deepEqual(pngSize(fs.readFileSync(path.join(REPO, `dist/@/icon-${n}.png`))), { width: n, height: n });
  // Shortcuts open real views.
  assert.deepEqual(m.shortcuts.map((s) => { const u = new URL(s.url, "http://x"); return match(u.pathname, u.search).view; }), ["repos", "events"]);
});

// The top-left pixel of an 8-bit RGB/RGBA PNG as "#rrggbb" plus alpha. For the first pixel of the
// first row every PNG filter predicts 0, so the raw bytes are the colour.
function pngCorner(buf) {
  const type = buf[25];
  assert.ok(buf[24] === 8 && (type === 2 || type === 6), "8-bit RGB or RGBA");
  const idat = [];
  for (let at = 8; at < buf.length; ) {
    const len = buf.readUInt32BE(at);
    if (buf.toString("latin1", at + 4, at + 8) === "IDAT") idat.push(buf.subarray(at + 8, at + 8 + len));
    at += 12 + len;
  }
  const px = zlib.inflateSync(Buffer.concat(idat)).subarray(1, type === 6 ? 5 : 4);
  return { hex: "#" + [...px.subarray(0, 3)].map((b) => b.toString(16).padStart(2, "0")).join(""), alpha: type === 6 ? px[3] : 255 };
}

test("pwa: one brand navy across the master, manifest, theme-color and icons.sh", () => {
  const read = (f) => fs.readFileSync(path.join(REPO, f), "utf8");
  const master = read("assets/logo/anvil.svg");
  const navy = master.match(/<rect width="512" height="512" fill="(#[0-9a-f]{6})"\/>/)[1];
  assert.equal(navy, "#152336");
  const m = JSON.parse(read("dist/@/manifest.webmanifest"));
  assert.equal(m.theme_color, navy);
  assert.equal(m.background_color, navy);
  assert.match(read("dist/index.html"), new RegExp(`<meta name="theme-color" content="${navy}">`));
  const sh = read("scripts/icons.sh");
  assert.ok(sh.includes(`background:${navy}`) && sh.includes(`linear-gradient(${navy} `), "icons.sh paints the same navy");
  assert.doesNotMatch(sh, /#1e2939/);
  // icons.sh squares the tile with sed 's/rx="112"/rx="0"/': it must match exactly once, or the PNGs keep rounded corners.
  assert.equal(master.split('rx="112"').length - 1, 1);
});

test("pwa: the PNG icons are full-bleed renders on the brand navy", () => {
  for (const f of ["icon-180.png", "icon-192.png", "icon-512.png", "icon-maskable-512.png"]) {
    assert.deepEqual(pngCorner(fs.readFileSync(path.join(REPO, "dist/@", f))), { hex: "#152336", alpha: 255 }, f);
  }
});

test("pwa: pngSize reads IHDR and rejects non-PNGs", () => {
  const png = Buffer.alloc(24);
  Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]).copy(png);
  png.write("IHDR", 12, "latin1");
  png.writeUInt32BE(180, 16);
  png.writeUInt32BE(90, 20);
  assert.deepEqual(pngSize(png), { width: 180, height: 90 });
  assert.equal(pngSize(Buffer.from("<svg/>")), null);
  assert.equal(pngSize(png.subarray(0, 20)), null);
});

test("pwa: checkPwa catches a broken manifest, icons or head", () => {
  const cases = [
    [(f) => f.edit((m) => ({ ...m, display: "browser" })), /display must be "standalone"/],
    [(f) => f.edit((m) => ({ ...m, start_url: "/x" })), /start_url and scope/],
    [(f) => f.edit((m) => ({ ...m, icons: m.icons.filter((i) => i.purpose !== "maskable") })), /maskable/],
    [(f) => f.edit((m) => ({ ...m, icons: m.icons.map((i) => (i.purpose === "maskable" ? { ...i, src: "/@/icon-512.png" } : i)) })), /padded render/],
    [(f) => f.edit((m) => ({ ...m, icons: m.icons.map((i) => (i.sizes === "192x192" ? { ...i, sizes: "196x196" } : i)) })), /icon-192.png is 192x192, manifest says 196x196/],
    [(f) => f.edit((m) => ({ ...m, icons: [...m.icons, { src: "/icon.png", sizes: "48x48", type: "image/png" }] })), /\/icon.png must live under \/@\//],
    [(f) => f.edit((m) => ({ ...m, shortcuts: [{ name: "x", url: "https://evil.example/" }] })), /same-origin url/],
    [(f) => fs.rmSync(path.join(f.root, "dist/@/icon-512.png")), /missing icon \/@\/icon-512.png/],
    [(f) => fs.copyFileSync(path.join(f.root, "dist/@/icon-192.png"), path.join(f.root, "dist/@/icon-180.png")), /apple-touch-icon .* 180x180/],
    [(f) => fs.writeFileSync(path.join(f.root, "dist/@/manifest.webmanifest"), "{"), /invalid JSON/],
    [(f) => f.html((h) => h.replace(/<link rel="manifest"[^>]*>/, "")), /missing <link rel="manifest">/],
    [(f) => f.html((h) => h.replace(/<link rel="apple-touch-icon"[^>]*>/, "")), /apple-touch-icon/],
    [(f) => f.html((h) => h.replace(/<link rel="icon" href="[^"]*\.svg"[^>]*>/, "")), /SVG <link rel="icon">/],
    [(f) => f.html((h) => h.replace(/<meta name="apple-mobile-web-app-capable"[^>]*>/, "")), /apple-mobile-web-app-capable/],
    [(f) => f.html((h) => h.replace(/<meta name="theme-color"[^>]*>/, "")), /theme-color/],
    [(f) => f.html((h) => h.replace('status-bar-style" content="default"', 'status-bar-style" content="black-translucent"')), /status-bar-style/],
    [(f) => fs.rmSync(path.join(f.root, "assets/logo/anvil.svg")), /master logo missing/],
  ];
  for (const [breakIt, want] of cases) {
    const f = pwaFixture();
    try {
      assert.deepEqual(checkPwa(f.root), [], "fixture starts clean");
      breakIt(f);
      const got = checkPwa(f.root);
      assert.ok(got.some((p) => want.test(p)), `${want} not in ${JSON.stringify(got)}`);
    } finally {
      f.done();
    }
  }
});

test("pwa: the header and the bars stuck under it clear the iOS status bar", () => {
  const css = fs.readFileSync(path.join(REPO, "dist/@/app.css"), "utf8");
  assert.match(css, /header\{[^}]*padding-top:env\(safe-area-inset-top\)/);
  // Every rule that sets top: on a sticky selector, media-query overrides included, must add the inset.
  const sticky = new Set([...css.matchAll(/([\w.#-]+)\{[^}]*position:sticky/g)].map(([, sel]) => sel).filter((sel) => sel !== "header"));
  assert.ok(sticky.has(".fh") && sticky.has("nav"), "found the sticky bars");
  let seen = 0;
  for (const [, sel, top] of css.matchAll(/([\w.#-]+)\{(?:[^}]*;)?top:([^;}]*)/g)) {
    if (!sticky.has(sel)) continue;
    seen++;
    assert.match(top, /safe-area-inset-top/, `${sel}{top:${top}} sticks under the header`);
  }
  assert.ok(seen >= 3, `checked the base and wide-screen top: rules (${seen})`);
});

// ---------- lazy /api/v1/repos & single-bundle boot (#52) ----------

test("needsCaps: core views and explicit-ref code routes render immediately; implicit-ref and cap-gated views wait", () => {
  for (const v of ["repos", "events", "prs", "pr", "issues", "issue", "issuenew", "notfound", "blob", "commit", "compare"]) {
    assert.equal(needsCaps(v), false, `${v} should not wait on caps`);
  }
  for (const v of ["repo", "tree", "commits", "branches", "search", "settings", "stats"]) {
    assert.equal(needsCaps(v), true, `${v} depends on caps without an explicit ref`);
  }
  for (const url of [
    "/",
    "/?view=events",
    "/r/pulls",
    "/r/pulls/2",
    "/r/issues",
    "/r/issues/1",
    "/r/issues/new",
    "/r/tree/main",
    "/r/tree/main/src",
    "/r/blob/main/x.rs",
    "/r/commits/main",
    `/r/commit/${SHA}`,
    "/r/compare/main...staging",
  ]) {
    const u = new URL(url, "http://x");
    assert.equal(needsCaps(match(u.pathname, u.search)), false, `${url} should render immediately`);
  }
  for (const url of ["/r", "/r/tree", "/r/commits", "/r/branches", "/r/search?q=x", "/r/settings", "/r/stats", "/r/stats/main"]) {
    const u = new URL(url, "http://x");
    assert.equal(needsCaps(match(u.pathname, u.search)), true, `${url} should wait on caps`);
  }
});

test("single-repo views never read /api/v1/repos when repos is not cached", () => {
  const { repos: _omit, ...noRepos } = DATA;
  const singleRepoUrls = [
    "/r/pulls",
    "/r/pulls/2",
    "/r/pulls/2/files",
    "/r/pulls/2/checks",
    "/r/issues",
    "/r/issues/1",
    "/r/issues/new",
    "/r/tree/main",
    "/r/blob/main/x.rs",
    "/r/commits/main",
    `/r/commit/${SHA}`,
    "/r/compare/main...staging",
    "/r/branches",
    "/r/stats/main",
    "/r/search?q=x",
    "/r/settings",
  ];
  for (const url of singleRepoUrls) {
    const u = new URL(url, "http://x");
    const route = match(u.pathname, u.search);
    const ctx = ctxFor(route, noRepos, { browse: true, stats: true, protection: true });
    const page = VIEWS[route.view](ctx);
    const out = shell(ctx, page).html;
    assert.ok(!ctx.read.includes("repos"), `${url} must not read repos (read: ${ctx.read.join(", ")})`);
    assertInert(out);
  }
  // Explicit-ref browse/stats views still read branches:r lazily for the branch picker without /repos.
  for (const url of ["/r/tree/main", "/r/blob/main/x.rs", "/r/commits/main", "/r/stats/main", "/r/settings"]) {
    const route = match(url);
    const ctx = ctxFor(route, noRepos, { browse: true, stats: true, protection: true });
    VIEWS[route.view](ctx);
    assert.ok(ctx.read.includes("branches:r"), `${url} resolves branches lazily from branches:r`);
    assert.ok(!ctx.read.includes("repos"), `${url} must not read repos when browse is available`);
  }
  // Omitting ref on tree/commits/stats resolves default branch via branches:r when browse is on.
  for (const url of ["/r/tree", "/r/commits", "/r/stats"]) {
    const route = match(url);
    const ctx = ctxFor(route, noRepos, { browse: true, stats: true });
    VIEWS[route.view](ctx);
    assert.ok(ctx.read.includes("branches:r"), `${url} resolves default branch from branches:r`);
    assert.ok(!ctx.read.includes("repos"), `${url} must not read repos when browse is available`);
  }
  // Without browse, branches, ref-less stats, and settings fall back to repos lazily.
  for (const url of ["/r/branches", "/r/stats", "/r/settings"]) {
    const route = match(url);
    const ctx = ctxFor(route, noRepos, { browse: false, stats: true });
    VIEWS[route.view](ctx);
    assert.ok(ctx.read.includes("repos"), `${url} falls back to repos without browse`);
  }
  // Home "/" view still reads repos.
  const home = ctxFor(match("/"), noRepos);
  VIEWS.repos(home);
  assert.ok(home.read.includes("repos"), "home view reads repos");
  // Language strip resolves default branch via branches:r when browse is available, without /repos.
  const prCtx = ctxFor(match("/r/pulls/2"), noRepos, { browse: true, stats: true });
  assert.match(strip(prCtx).html, /prod 70%/);
  assert.ok(prCtx.read.includes("branches:r"));
  assert.ok(!prCtx.read.includes("repos"));
  // Without browse, language strip falls back to repos lazily.
  const prNoBrowse = ctxFor(match("/r/pulls/2"), noRepos, { browse: false, stats: true });
  strip(prNoBrowse);
  assert.ok(prNoBrowse.read.includes("repos"));
});

test("caps: detect and detectStats accept lazy repos suppliers and skip them when health lists features", async () => {
  let called = 0;
  const lazy = async () => {
    called++;
    return [{ name: "r", default_branch: "main" }];
  };
  const listed = await detect({ health: async () => ({ features: ["browse", "stats"] }) }, lazy);
  assert.equal(called, 0, "health.features must not invoke lazy repos supplier");
  assert.equal(await detectStats({ stats: async () => ({}) }, lazy, listed), true);
  assert.equal(called, 0, "listed caps must not invoke lazy repos supplier in detectStats");

  const probed = await detect(
    { health: async () => ({ ok: true }), branches: async () => [], protection: async () => ({}) },
    lazy,
  );
  assert.equal(called, 1, "probing without health.features resolves lazy supplier once");
  assert.ok(probed.has("browse") && probed.has("protection"));
  // detectStats skips entries lacking default_branch instead of requesting /stats/undefined.
  const statCalls = [];
  const ok = await detectStats(
    {
      stats: async (r, ref) => {
        statCalls.push(`${r}@${ref}`);
        return { languages: [] };
      },
    },
    [{ name: "no-default" }, { name: "ok", default_branch: "main" }],
    createCaps(),
  );
  assert.equal(ok, true);
  assert.deepEqual(statCalls, ["ok@main"]);
});

test("cache: seed provides initial data without fetching, and wait reuses in-flight reads", async () => {
  const c = createCache();
  c.seed("branches:r", [{ name: "main", default: true }]);
  assert.deepEqual(c.peek("branches:r"), [{ name: "main", default: true }]);
  let loads = 0;
  c.begin();
  const hit = c.read("branches:r", () => {
    loads++;
    return Promise.resolve([]);
  });
  c.end();
  assert.equal(hit.has, true);
  assert.equal(loads, 0, "seeded entry is served immediately without refetch");
  c.tick();
  assert.equal(loads, 1, "tick refreshes seeded on-screen entry once read");

  // wait() reuses an in-flight read without starting a second request.
  let resolveRepos;
  let repoLoads = 0;
  c.begin();
  c.read("repos", () => {
    repoLoads++;
    return new Promise((r) => {
      resolveRepos = r;
    });
  });
  c.end();
  const waiting = c.wait("repos");
  assert.equal(await c.wait("missing"), undefined);
  resolveRepos([{ name: "r" }]);
  assert.deepEqual(await waiting, [{ name: "r" }]);
  assert.equal(repoLoads, 1);
});

test("bundle-ui: scans top-level modules, ignores strings/comments/regexes, rejects cycles", () => {
  const src = [
    '// import { fake } from "./nope.js";',
    'const s = "export const nope = 1;";',
    "const t = `line\nexport function nope2() {}\n${'import x from \"y\"'}`;",
    "const r = /import|export/g;",
    'import { a, b as c } from "./dep.js";',
    "export const val = a + c;",
  ].join("\n");
  const parsed = scanModule(src, "test.js");
  assert.equal(parsed.imports.length, 1);
  assert.equal(parsed.imports[0].spec, "./dep.js");
  assert.deepEqual(parsed.imports[0].bindings, [
    { imported: "a", local: "a" },
    { imported: "b", local: "c" },
  ]);
  assert.equal(parsed.exports.length, 1);
  assert.equal(parsed.exports[0].name, "val");

  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "aui-bundle-"));
  try {
    fs.writeFileSync(path.join(dir, "dep.js"), "export const a = 2;\nexport const b = 40;\n");
    fs.writeFileSync(path.join(dir, "entry.js"), 'import { a, b as c } from "./dep.js";\nglobalThis.result = a + c;\n');
    const out = bundle(dir, "entry.js");
    const box = { globalThis: {} };
    vm.runInNewContext(out, box);
    assert.equal(box.globalThis.result, 42);

    fs.writeFileSync(path.join(dir, "cycA.js"), 'import { y } from "./cycB.js";\nexport const x = y;\n');
    fs.writeFileSync(path.join(dir, "cycB.js"), 'import { x } from "./cycA.js";\nexport const y = x;\n');
    assert.throws(() => bundle(dir, "cycA.js"), /circular import/);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

// Execute the real generated dist/@/app.bundle.js in a minimal stub DOM sandbox to verify
// single-bundle runtime execution and exact network request behaviour on boot.
async function runBundleAt(pathname, responses) {
  const code = fs.readFileSync(path.join(REPO, BUNDLE_REL), "utf8");
  const fetched = [];
  const requests = [];
  const docListeners = new Map();
  const rootListeners = new Map();
  const addListener = (map) => (type, fn) => {
    if (!map.has(type)) map.set(type, []);
    map.get(type).push(fn);
  };
  const liveInputs = new Map();
  const docEl = { style: { removeProperty() {}, setProperty() {} }, dataset: {} };
  const rootEl = {
    innerHTML: "",
    ownerDocument: null,
    contains: (el) => Boolean(el && el.__inRoot),
    querySelector: (sel) => {
      const m = /^\[data-draft="([^"]+)"\]$/.exec(sel);
      if (!m) return null;
      const key = m[1];
      const re = new RegExp(`data-draft="${key.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}"[^>]*value="([^"]*)"`);
      const hit = re.exec(rootEl.innerHTML);
      if (liveInputs.has(key)) return { value: liveInputs.get(key), defaultValue: hit ? hit[1] : "" };
      return hit ? { value: hit[1], defaultValue: hit[1] } : null;
    },
    querySelectorAll: () => [],
    addEventListener: addListener(rootListeners),
  };
  const doc = {
    hidden: false,
    title: "",
    activeElement: null,
    documentElement: docEl,
    defaultView: null,
    getElementById: (id) => (id === "app" ? rootEl : null),
    querySelector: () => null,
    addEventListener: addListener(docListeners),
  };
  rootEl.ownerDocument = doc;
  const storage = memStorage();
  const rafQueue = [];
  const initialUrl = new URL(pathname, "http://127.0.0.1");
  const win = {
    document: doc,
    location: { pathname: initialUrl.pathname, search: initialUrl.search, hash: initialUrl.hash, href: initialUrl.href, origin: initialUrl.origin },
    history: {
      replaceState(_s, _t, u) {
        const parsed = new URL(u, "http://127.0.0.1");
        win.location.pathname = parsed.pathname;
        win.location.search = parsed.search;
        win.location.href = parsed.href;
      },
      pushState(_s, _t, u) {
        const parsed = new URL(u, "http://127.0.0.1");
        win.location.pathname = parsed.pathname;
        win.location.search = parsed.search;
        win.location.href = parsed.href;
      },
    },
    localStorage: storage,
    sessionStorage: memStorage(),
    matchMedia: () => ({ matches: false, addEventListener() {} }),
    requestAnimationFrame: (fn) => rafQueue.push(fn),
    scrollTo() {},
    scrollBy() {},
    addEventListener() {},
    CSS: { escape: (v) => String(v) },
    EventSource: class {
      constructor() {
        this.readyState = 1;
        this.h = {};
        lastEs = this;
      }
      addEventListener(t, fn) {
        (this.h[t] ||= []).push(fn);
      }
      emit(t, ev = {}) {
        for (const fn of this.h[t] || []) fn(ev);
      }
      close() {}
    },
    fetch: async (url, init = {}) => {
      fetched.push(url);
      requests.push({ url, method: init.method || "GET", body: init.body ? JSON.parse(init.body) : undefined });
      const entry = responses[url];
      const val = typeof entry === "function" ? await entry(init) : entry;
      if (val === undefined) return { ok: false, status: 404, text: async () => '{"error":"not found"}' };
      if (val && typeof val === "object" && "__status" in val) {
        const status = val.__status;
        const body = val.body ?? { error: `HTTP ${status}` };
        return { ok: status >= 200 && status < 300, status, text: async () => JSON.stringify(body), json: async () => body };
      }
      return { ok: true, status: 200, text: async () => JSON.stringify(val), json: async () => val };
    },
  };
  let lastEs = null;
  const timers = new Map();
  let nextTimer = 1;
  doc.defaultView = win;
  const ctx = {
    window: win,
    document: doc,
    location: win.location,
    history: win.history,
    CSS: win.CSS,
    URL,
    URLSearchParams,
    AbortController,
    TextDecoder,
    TextEncoder,
    EventSource: win.EventSource,
    fetch: win.fetch,
    console: { error() {}, log() {} },
    setTimeout: (fn) => {
      const id = nextTimer++;
      timers.set(id, fn);
      return id;
    },
    clearTimeout: (id) => {
      timers.delete(id);
    },
    setInterval: () => 1,
    clearInterval() {},
  };
  const flush = async (rounds = 24) => {
    for (let round = 0; round < rounds; round++) {
      await Promise.resolve();
      while (rafQueue.length) rafQueue.shift()();
    }
  };
  const runTimers = async () => {
    const pending = [...timers.entries()];
    timers.clear();
    for (const [, fn] of pending) fn();
    await flush();
  };
  const connect = () => {
    if (lastEs) {
      lastEs.readyState = 1;
      lastEs.emit("open");
    }
  };
  const disconnect = (closed = false) => {
    if (lastEs) {
      if (closed) lastEs.readyState = 2;
      lastEs.emit("error");
    }
  };
  const emitTick = () => {
    lastEs?.emit("update", { data: "tick" });
  };
  const emitUpdate = async () => {
    emitTick();
    await runTimers();
  };
  const clickLink = (hrefUrl) => {
    const a = {
      href: new URL(hrefUrl, "http://127.0.0.1").href,
      target: "",
      hasAttribute: () => false,
      closest: (s) => (s === "a[href]" ? a : null),
    };
    const ev = { target: a, button: 0, defaultPrevented: false, preventDefault() { this.defaultPrevented = true; } };
    for (const fn of docListeners.get("click") || []) fn(ev);
  };
  const clickAct = (act, dataset = {}) => {
    const el = {
      __inRoot: true,
      disabled: false,
      dataset: { act, ...dataset },
      closest: (s) => (s === "[data-act]" ? el : null),
    };
    const ev = { target: el, button: 0, defaultPrevented: false, preventDefault() { this.defaultPrevented = true; } };
    for (const fn of docListeners.get("click") || []) fn(ev);
  };
  const setDraft = (key, value) => {
    liveInputs.set(key, value);
    const el = { dataset: { draft: key }, value, hasAttribute: () => false };
    for (const fn of rootListeners.get("input") || []) fn({ target: el });
  };
  vm.runInNewContext(code, ctx);
  await flush();
  return {
    fetched,
    requests,
    location: win.location,
    get html() {
      return rootEl.innerHTML;
    },
    get title() {
      return doc.title;
    },
    flush,
    runTimers,
    connect,
    disconnect,
    emitTick,
    emitUpdate,
    clickLink,
    clickAct,
    setDraft,
  };
}

test("bundle boot: single-repo PR route skips /api/v1/repos and renders PR immediately", async () => {
  const { fetched, html: out, title } = await runBundleAt("/r/pulls/2", {
    "/api/v1/health": { ok: true, service: "anvil" },
    "/api/v1/repos/r/prs/2": {
      repo: "r",
      number: 2,
      issue: null,
      head_branch: "feat",
      base_branch: "staging",
      title: "Fast PR boot",
      body: "hello",
      head_sha: SHA,
      state: "open",
      labels: [],
      merge_sha: null,
      created_at: NOW - 30,
      updated_at: NOW,
      merged_at: null,
    },
    [`/api/v1/repos/r/checks/${SHA}`]: [],
    "/api/v1/repos/r/prs/2/comments": [],
    "/api/v1/events?limit=200&repo=r": [],
    "/api/v1/repos/r/branches": browse.branches,
    "/api/v1/repos/r/protection": { repo: "r", protected_branches: ["main"], require_checks: [] },
    "/api/v1/repos/r/stats/main": { languages: [] },
  });
  assert.ok(fetched.includes("/api/v1/repos/r/prs/2"), "fetches the PR directly");
  assert.ok(!fetched.includes("/api/v1/repos"), `must NOT fetch /api/v1/repos on PR route (fetched: ${fetched.join(", ")})`);
  assert.ok(out.includes("Fast PR boot"), "renders PR title from single bundle");
  assert.ok(title.includes("Fast PR boot"));
});

test("bundle boot: home / route fetches /api/v1/repos exactly once", async () => {
  const { fetched, html: out } = await runBundleAt("/", {
    "/api/v1/health": { ok: true, service: "anvil" },
    "/api/v1/repos": [{ name: "demo", default_branch: "main", branches: ["main"], open_prs: 1, open_issues: 0 }],
    "/api/v1/events?limit=200": [],
    "/api/v1/repos/demo/branches": [{ name: "main", default: true }],
    "/api/v1/repos/demo/protection": { repo: "demo", protected_branches: ["main"], require_checks: [] },
    "/api/v1/repos/demo/stats/main": { languages: [] },
  });
  const repoFetches = fetched.filter((u) => u === "/api/v1/repos");
  assert.equal(repoFetches.length, 1, `expected exactly 1 /api/v1/repos fetch on / (got ${repoFetches.length}: ${fetched.join(", ")})`);
  assert.ok(out.includes("demo"), "renders repo row on /");
});

test("bundle regression: mirror settings resolves non-main default branch lazily when health lists features", async () => {
  // 1) Cold load with browse listed in health: resolves staging via /branches without /repos.
  const sim = await runBundleAt("/r/settings", {
    "/api/v1/health": { features: ["browse"] },
    "/api/v1/repos/r/branches": [{ name: "staging", default: true }, { name: "main" }],
    "/api/v1/repos/r/mirror": { sha: SHA },
  });
  assert.ok(sim.fetched.includes("/api/v1/repos/r/branches"), "fetches repo branches lazily");
  assert.ok(!sim.fetched.includes("/api/v1/repos"), `must not fetch /api/v1/repos when browse exists (fetched: ${sim.fetched.join(", ")})`);
  assert.match(sim.html, /data-draft="mirror:r:branch"[^>]*value="staging"[^>]*placeholder="staging"/, "renders repo default branch staging");

  // Pushing with a cleared branch input still resolves and pushes staging, not main.
  sim.setDraft("mirror:r:url", "git@host:owner/r.git");
  sim.setDraft("mirror:r:branch", "");
  sim.clickAct("mirror-push", { repo: "r" });
  await sim.flush();
  const pushReq = sim.requests.find((r) => r.url === "/api/v1/repos/r/mirror");
  assert.ok(pushReq, "sent POST /mirror");
  assert.equal(pushReq.body.branch, "staging", "pushes staging default branch, not main");

  // 2) Clicking push BEFORE /branches finishes must also await branch metadata instead of pushing main.
  let resolveBranches;
  const racing = await runBundleAt("/r/settings", {
    "/api/v1/health": { features: ["browse"] },
    "/api/v1/repos/r/branches": () => new Promise((r) => { resolveBranches = r; }),
    "/api/v1/repos/r/mirror": { sha: SHA },
  });
  assert.match(racing.html, /data-draft="mirror:r:branch"[^>]*value=""[^>]*placeholder="…"/, "does not prefill main while branches load");
  racing.setDraft("mirror:r:url", "git@host:owner/r.git");
  racing.clickAct("mirror-push", { repo: "r" });
  await racing.flush();
  assert.equal(racing.requests.filter((r) => r.url === "/api/v1/repos/r/mirror").length, 0, "waits for branches before pushing");
  resolveBranches([{ name: "staging", default: true }, { name: "main" }]);
  await racing.flush();
  const racedPush = racing.requests.find((r) => r.url === "/api/v1/repos/r/mirror");
  assert.ok(racedPush, "pushes once branches resolve");
  assert.equal(racedPush.body.branch, "staging", "raced push resolves staging instead of defaulting to main");

  // 3) Without browse, falls back to /api/v1/repos and resolves staging default branch.
  const noBrowse = await runBundleAt("/r/settings", {
    "/api/v1/health": { features: [] },
    "/api/v1/repos": [{ name: "r", default_branch: "staging", branches: ["staging", "main"] }],
    "/api/v1/repos/r/mirror": { sha: SHA },
  });
  assert.ok(noBrowse.fetched.includes("/api/v1/repos"), "falls back to /repos when browse is unavailable");
  assert.match(noBrowse.html, /data-draft="mirror:r:branch"[^>]*value="staging"/);
  noBrowse.setDraft("mirror:r:url", "git@host:owner/r.git");
  noBrowse.setDraft("mirror:r:branch", "");
  noBrowse.clickAct("mirror-push", { repo: "r" });
  await noBrowse.flush();
  assert.equal(noBrowse.requests.find((r) => r.url === "/api/v1/repos/r/mirror")?.body.branch, "staging");
});

test("bundle regression: opening /r before capability detection finishes defers redirect until caps resolve", async () => {
  // Case 1: server confirms browse -> /r redirects to /r/tree (never stuck at /r/pulls).
  let resolveHealth;
  const withBrowse = await runBundleAt("/", {
    "/api/v1/health": () => new Promise((r) => { resolveHealth = r; }),
    "/api/v1/repos": [{ name: "r", default_branch: "staging", branches: ["staging", "main"] }],
    "/api/v1/events?limit=200": [],
    "/api/v1/repos/r/tree/staging": { ref: "staging", path: "", entries: [{ name: "README.md", path: "README.md", kind: "blob", size: 12 }], commit: SHA },
  });
  assert.equal(withBrowse.location.pathname, "/");
  withBrowse.clickLink("/r");
  await withBrowse.flush();
  assert.equal(withBrowse.location.pathname, "/r", "must NOT prematurely redirect /r to /r/pulls while health is pending");
  resolveHealth({ features: ["browse"] });
  await withBrowse.flush();
  assert.equal(withBrowse.location.pathname, "/r/tree", "redirects /r to /r/tree once browse is confirmed");
  assert.ok(withBrowse.html.includes("README.md"), "renders tree view after deferred redirect");

  // Case 2: server confirms NO browse -> /r redirects to /r/pulls once detection completes.
  let resolveHealthNoBrowse;
  const withoutBrowse = await runBundleAt("/", {
    "/api/v1/health": () => new Promise((r) => { resolveHealthNoBrowse = r; }),
    "/api/v1/repos": [{ name: "r", default_branch: "staging", branches: ["staging", "main"] }],
    "/api/v1/events?limit=200": [],
    "/api/v1/repos/r/prs": [],
  });
  withoutBrowse.clickLink("/r");
  await withoutBrowse.flush();
  assert.equal(withoutBrowse.location.pathname, "/r", "stays at /r while caps are pending");
  resolveHealthNoBrowse({ features: [] });
  await withoutBrowse.flush();
  assert.equal(withoutBrowse.location.pathname, "/r/pulls", "redirects to /r/pulls when browse is absent");
});

test("bundle regression: cold load with explicit ref populates branch picker alternatives via /branches", async () => {
  const baseResponses = {
    "/api/v1/health": { features: ["browse", "stats"] },
    "/api/v1/repos/r/branches": [{ name: "staging", default: true }, { name: "main" }],
    "/api/v1/repos/r/tree/main": { ref: "main", path: "", entries: [], commit: SHA },
    "/api/v1/repos/r/blob/main/x.rs": { ref: "main", path: "x.rs", name: "x.rs", size: 4, lines: 1, content: "fn()\n", binary: false },
    "/api/v1/repos/r/commits/main?limit=50&skip=0": { commits: [], has_more: false },
    "/api/v1/repos/r/stats/main": { commit: SHA, languages: [{ name: "Rust", loc: 10, files: 1 }], split: { prod: 10, test: 0 } },
    [`/api/v1/repos/r/checks/${SHA}`]: [],
  };
  for (const [route, expectedStagingOpt] of [
    ["/r/tree/main", '<option value="/r/tree/staging">staging</option>'],
    ["/r/blob/main/x.rs", '<option value="/r/blob/staging/x.rs">staging</option>'],
    ["/r/commits/main", '<option value="/r/commits/staging">staging</option>'],
    ["/r/stats/main", '<option value="/r/stats/staging">staging</option>'],
  ]) {
    const sim = await runBundleAt(route, baseResponses);
    assert.ok(sim.fetched.includes("/api/v1/repos/r/branches"), `${route} fetches /branches lazily`);
    assert.ok(!sim.fetched.includes("/api/v1/repos"), `${route} must not fetch /api/v1/repos (fetched: ${sim.fetched.join(", ")})`);
    const picker = sim.html.match(/<select[^>]*aria-label="branch"[^>]*>.*?<\/select>/)?.[0] || "";
    assert.ok(picker.includes(expectedStagingOpt), `${route} branch picker includes staging option (got: ${picker})`);
    assert.ok(picker.includes("selected>* main</option>"), `${route} branch picker selects main (got: ${picker})`);
  }
});

test("bundle regression: mirror push never fabricates main when branch lookup fails", async () => {
  // 1) /branches fails (404), /repos has staging: falls back to /repos and pushes staging, never main.
  const fallback = await runBundleAt("/r/settings", {
    "/api/v1/health": { features: ["browse", "stats"] },
    "/api/v1/repos": [{ name: "r", default_branch: "staging", branches: ["staging", "main"] }],
    "/api/v1/repos/r/mirror": { sha: SHA },
    "/api/v1/repos/r/prs": [],
  });
  fallback.setDraft("mirror:r:url", "git@host:r.git");
  fallback.clickAct("mirror-push", { repo: "r" });
  await fallback.flush(60);
  const fbPosts = fallback.requests.filter((r) => r.method === "POST");
  assert.equal(fbPosts.length, 1, "falls back to confirmed default branch from /repos");
  assert.equal(fbPosts[0].body.branch, "staging", "pushes staging, never main");

  // 2) Both /branches and /repos fail: refuses to push instead of defaulting to main; explicit branch works.
  const bothFail = await runBundleAt("/r/settings", {
    "/api/v1/health": { features: ["browse"] },
    "/api/v1/repos/r/mirror": { sha: SHA },
  });
  assert.doesNotMatch(bothFail.html, /data-draft="mirror:r:branch"[^>]*value="main"/, "must not prefill main on failure");
  bothFail.setDraft("mirror:r:url", "git@host:r.git");
  bothFail.clickAct("mirror-push", { repo: "r" });
  await bothFail.flush(60);
  assert.equal(bothFail.requests.filter((r) => r.method === "POST").length, 0, "must not POST /mirror without a confirmed branch");
  assert.match(bothFail.html, /role="alert">branch is required</);

  bothFail.setDraft("mirror:r:branch", "release");
  bothFail.clickAct("mirror-push", { repo: "r" });
  await bothFail.flush(60);
  const explicitPosts = bothFail.requests.filter((r) => r.method === "POST");
  assert.equal(explicitPosts.length, 1, "explicit branch allows pushing even when default lookup failed");
  assert.equal(explicitPosts[0].body.branch, "release");

  // 3) /branches has no branch marked default and /repos fails: also refuses to fabricate main.
  const noDefaultFlag = await runBundleAt("/r/settings", {
    "/api/v1/health": { features: ["browse"] },
    "/api/v1/repos/r/branches": [{ name: "main", default: false }, { name: "staging", default: false }],
    "/api/v1/repos/r/mirror": { sha: SHA },
  });
  noDefaultFlag.setDraft("mirror:r:url", "git@host:r.git");
  noDefaultFlag.clickAct("mirror-push", { repo: "r" });
  await noDefaultFlag.flush(60);
  assert.equal(noDefaultFlag.requests.filter((r) => r.method === "POST").length, 0, "must not guess a branch when none is flagged default");
});

test("caps & bundle regression: missing URL repo retries inconclusive probes against known repos", async () => {
  // Unit check: fallback is called only when the initial repo probe is inconclusive.
  let fallbackCalls = 0;
  const fallback = async () => {
    fallbackCalls++;
    return [{ name: "r", default_branch: "staging" }];
  };
  const missingApi = {
    health: async () => ({}),
    branches: async (r) => {
      if (r === "missing") throw new ApiError(404, "not found");
      return [{ name: "staging", default: true }];
    },
    protection: async (r) => {
      if (r === "missing") throw new ApiError(404, "not found");
      return { protected_branches: ["main"] };
    },
    prs: async (r) => {
      if (r === "missing") throw new ApiError(404, "not found");
      return [];
    },
  };
  const capsRecovered = await detect(missingApi, [{ name: "missing" }], fallback);
  assert.equal(fallbackCalls, 1, "inconclusive probe invokes fallback once");
  assert.ok(capsRecovered.has("browse") && capsRecovered.has("protection"), "recovered browse and protection from fallback repo");

  // Conclusive absence on an existing repo must NOT invoke fallback.
  fallbackCalls = 0;
  const noBrowseApi = {
    health: async () => ({}),
    branches: async () => {
      throw new ApiError(404, "no route");
    },
    protection: async () => {
      throw new ApiError(404, "no route");
    },
    prs: async () => [],
  };
  const capsAbsent = await detect(noBrowseApi, [{ name: "r" }], fallback);
  assert.equal(fallbackCalls, 0, "conclusive 404 on an existing repo skips fallback");
  assert.equal(capsAbsent.has("browse"), false);

  // Full bundle repro: opening /missing/pulls, then navigating to / and /r keeps browse and stats.
  const sim = await runBundleAt("/missing/pulls", {
    "/api/v1/health": {},
    "/api/v1/repos": [{ name: "r", default_branch: "staging", branches: ["staging", "main"] }],
    "/api/v1/repos/r/prs": [],
    "/api/v1/repos/r/branches": [{ name: "staging", default: true }],
    "/api/v1/repos/r/stats/staging": { languages: [{ name: "Rust", loc: 10 }] },
    "/api/v1/repos/r/tree/staging": { ref: "staging", path: "", entries: [{ name: "Cargo.toml", path: "Cargo.toml", kind: "blob", size: 42 }], commit: SHA },
  });
  await sim.flush(60);
  sim.clickLink("/");
  await sim.flush();
  sim.clickLink("/r");
  await sim.flush();
  assert.equal(sim.location.pathname, "/r/tree", "navigating to valid repo redirects to /r/tree instead of /r/pulls");
  assert.ok(sim.html.includes("Cargo.toml"), "renders code tree");
  assert.ok(sim.html.includes('class="strip"'), "stats capability is also detected via fallback repos");
});

test("parts & bundle regression: cached repos metadata registers a cache read so cache.tick refreshes it", async () => {
  // Unit check: every branch helper registers "repos" when reading from cached ctx.repos.
  for (const fn of [
    (ctx) => repoBranches(ctx, "r"),
    (ctx) => repoDefaultBranch(ctx, "r"),
    (ctx) => repoRef(ctx, "r"),
    (ctx) => repoRef(ctx, "r", "main"),
    (ctx) => VIEWS.branches(ctx),
  ]) {
    const ctx = ctxFor(match("/r/tree"), DATA, { browse: false });
    fn(ctx);
    assert.ok(ctx.read.includes("repos"), "cached repo helper must register repos cache read");
  }

  // Bundle check: navigate / -> /r/tree (uses cached repos), then live SSE tick updates branches & default_branch.
  let repoData = [{ name: "r", default_branch: "main", branches: ["main"] }];
  const sim = await runBundleAt("/", {
    "/api/v1/health": { features: ["browse"] },
    "/api/v1/repos": () => repoData,
    "/api/v1/events?limit=200": [],
    "/api/v1/repos/r/tree/main": { ref: "main", path: "", entries: [{ name: "old.txt", path: "old.txt", kind: "blob", size: 1 }], commit: SHA },
    "/api/v1/repos/r/tree/staging": { ref: "staging", path: "", entries: [{ name: "new.txt", path: "new.txt", kind: "blob", size: 2 }], commit: SHA },
  });
  sim.clickLink("/r/tree");
  await sim.flush();
  assert.ok(sim.html.includes("old.txt"), "renders initial default branch main");
  assert.ok(!sim.html.includes('value="/r/tree/feat"'), "feat branch not yet present");

  repoData = [{ name: "r", default_branch: "staging", branches: ["staging", "main", "feat"] }];
  await sim.emitUpdate();
  assert.ok(sim.html.includes("new.txt"), "cache.tick() refreshes default ref to staging");
  assert.ok(sim.html.includes('value="/r/tree/feat"'), "cache.tick() refreshes branch picker with new branch");
});

test("bundle regression: language strip appears on cold repo loads when health advertises stats", async () => {
  // 1) health lists browse + stats: fetches /branches and /stats/{default} without /repos.
  const sim = await runBundleAt("/r/pulls", {
    "/api/v1/health": { features: ["browse", "stats"] },
    "/api/v1/repos": [{ name: "r", default_branch: "staging", branches: ["staging", "main"] }],
    "/api/v1/repos/r/prs": [],
    "/api/v1/repos/r/branches": [{ name: "staging", default: true }],
    "/api/v1/repos/r/stats/staging": { languages: [{ name: "Rust", loc: 10 }] },
  });
  assert.ok(sim.fetched.includes("/api/v1/repos/r/branches"), "fetches repo branches lazily for default ref");
  assert.ok(sim.fetched.includes("/api/v1/repos/r/stats/staging"), "fetches default branch stats");
  assert.ok(!sim.fetched.includes("/api/v1/repos"), `must not fetch /api/v1/repos when browse is available (fetched: ${sim.fetched.join(", ")})`);
  assert.ok(sim.html.includes('class="strip"'), "renders language strip on cold load");
  assert.ok(sim.html.includes("Rust"), "strip includes language breakdown");

  // 2) health lists stats without browse: falls back to /repos to resolve default ref and renders strip.
  const noBrowse = await runBundleAt("/r/pulls", {
    "/api/v1/health": { features: ["stats"] },
    "/api/v1/repos": [{ name: "r", default_branch: "staging", branches: ["staging", "main"] }],
    "/api/v1/repos/r/prs": [],
    "/api/v1/repos/r/stats/staging": { languages: [{ name: "Rust", loc: 10 }] },
  });
  assert.ok(noBrowse.fetched.includes("/api/v1/repos"), "falls back to /repos without browse");
  assert.ok(noBrowse.fetched.includes("/api/v1/repos/r/stats/staging"), "fetches stats for staging");
  assert.ok(noBrowse.html.includes('class="strip"'), "renders language strip without browse");
});

test("parts & bundle regression: unmarked /branches falls back to /repos default branch instead of branch[0]", async () => {
  // Unit check: when /branches has no branch marked default, repoRef waits on /repos instead of picking branch[0].
  const loadingCtx = ctxFor(match("/r/tree"), { "branches:r": [{ name: "alpha" }, { name: "staging" }] }, { browse: true });
  const pending = repoRef(loadingCtx, "r");
  assert.equal(pending.ref, null, "does not pick alpha while /repos is still loading");
  assert.ok(loadingCtx.read.includes("branches:r") && loadingCtx.read.includes("repos"), "reads /branches then falls back to /repos");
  assert.ok(pending.gate.html.includes('aria-busy="true"'), "gates on loading while /repos resolves");

  // Once /repos has default_branch, repoRef selects staging.
  const resolvedCtx = ctxFor(
    match("/r/tree"),
    {
      "branches:r": [{ name: "alpha" }, { name: "staging" }],
      repos: [{ name: "r", default_branch: "staging", branches: ["alpha", "staging"] }],
    },
    { browse: true },
  );
  assert.equal(repoRef(resolvedCtx, "r").ref, "staging");

  // If /repos succeeds but omits the repo or its default_branch, return an explicit unavailable state instead of guessing branch[0].
  const missingRepoCtx = ctxFor(
    match("/r/tree"),
    {
      "branches:r": [{ name: "alpha" }, { name: "staging" }],
      repos: [],
    },
    { browse: true },
  );
  const missingRes = repoRef(missingRepoCtx, "r");
  assert.equal(missingRes.ref, null, "must not guess alpha when /repos omits the repo");
  assert.ok(missingRes.gate?.html.includes("no such repo"), `must show unavailable state when repo missing (got: ${missingRes.gate?.html})`);

  const noDefCtx = ctxFor(
    match("/r/tree"),
    {
      "branches:r": [{ name: "alpha" }, { name: "staging" }],
      repos: [{ name: "r", default_branch: "", branches: ["alpha", "staging"] }],
    },
    { browse: true },
  );
  const noDefRes = repoRef(noDefCtx, "r");
  assert.equal(noDefRes.ref, null, "must not guess alpha when /repos omits default_branch");
  assert.ok(noDefRes.gate?.html.includes("no default branch"), `must show unavailable state when default_branch missing (got: ${noDefRes.gate?.html})`);

  // Bundle check: cold load /r/tree with unmarked /branches fetches /repos and requests /tree/staging, never /tree/alpha.
  const sim = await runBundleAt("/r/tree", {
    "/api/v1/health": { features: ["browse"] },
    "/api/v1/repos": [{ name: "r", default_branch: "staging", branches: ["alpha", "staging"], open_prs: 0 }],
    "/api/v1/repos/r/branches": [{ name: "alpha" }, { name: "staging" }],
    "/api/v1/repos/r/tree/staging": { ref: "staging", path: "", entries: [{ name: "README.md", path: "README.md", kind: "blob", size: 5 }], commit: SHA },
  });
  await sim.flush();
  assert.ok(!sim.fetched.includes("/api/v1/repos/r/tree/alpha"), `must not request /tree/alpha (fetched: ${sim.fetched.join(", ")})`);
  assert.ok(sim.fetched.includes("/api/v1/repos"), "falls back to /api/v1/repos to find default branch");
  assert.ok(sim.fetched.includes("/api/v1/repos/r/tree/staging"), "requests /tree/staging from repo metadata");
  assert.ok(sim.html.includes("README.md"), "renders tree contents for staging");
});

test("caps & bundle regression: stats detection retries against known repos when initial repo is empty", async () => {
  // Unit check: inconclusive stats probe (empty initial list or 404 on initial repo) invokes fallback once.
  let fbCalls = 0;
  const fallback = async () => {
    fbCalls++;
    return [
      { name: "empty", default_branch: "main" },
      { name: "r", default_branch: "staging" },
    ];
  };
  const statsApi = {
    stats: async (repo, ref) => {
      if (repo === "r" && ref === "staging") return { languages: [] };
      throw new ApiError(404, "not found");
    },
  };
  assert.equal(await detectStats(statsApi, [], createCaps(), fallback), true, "recovers stats when initial repo list is empty");
  assert.equal(fbCalls, 1, "invokes fallback once on empty initial list");

  fbCalls = 0;
  assert.equal(
    await detectStats(statsApi, [{ name: "empty", default_branch: "main" }], createCaps(), fallback),
    true,
    "recovers stats when initial repo returns 404",
  );
  assert.equal(fbCalls, 1, "invokes fallback once on 404 initial repo");

  // Conclusive success on initial repo skips fallback.
  fbCalls = 0;
  assert.equal(await detectStats(statsApi, [{ name: "r", default_branch: "staging" }], createCaps(), fallback), true);
  assert.equal(fbCalls, 0, "does not invoke fallback when initial repo succeeds");

  // Network error (status 0) is conclusive unreachable and skips fallback.
  fbCalls = 0;
  const offlineApi = {
    stats: async () => {
      throw new ApiError(0, "offline");
    },
  };
  assert.equal(await detectStats(offlineApi, [{ name: "r", default_branch: "staging" }], createCaps(), fallback), false);
  assert.equal(fbCalls, 0, "does not invoke fallback on network error");

  // Bundle check: cold load on /empty/pulls (empty repo), then navigate / -> /r/stats renders stats.
  const sim = await runBundleAt("/empty/pulls", {
    "/api/v1/health": {},
    "/api/v1/repos": [{ name: "r", default_branch: "staging", branches: ["alpha", "staging"], open_prs: 0 }],
    "/api/v1/events?limit=200": [],
    "/api/v1/repos/empty/branches": [],
    "/api/v1/repos/empty/protection": {},
    "/api/v1/repos/empty/prs?open=true": [],
    "/api/v1/repos/r/stats/staging": { languages: [{ name: "Rust", loc: 10, files: 1 }], prod_loc: 10, test_loc: 0, total_loc: 10 },
  });
  await sim.flush(60);
  sim.clickLink("/");
  await sim.flush();
  sim.clickLink("/r/stats");
  await sim.flush();
  assert.ok(sim.fetched.includes("/api/v1/repos/r/stats/staging"), `probed and loaded /r/stats/staging (fetched: ${sim.fetched.join(", ")})`);
  assert.ok(!sim.html.includes("stats not available on this server"), "stats remain available after booting on an empty repo");
  assert.ok(sim.html.includes("Rust"), "renders populated repository stats");
});

test("shell & bundle regression: navigation tab counts register live repos read and refresh on SSE tick", async () => {
  // Unit check: shell registers a live "repos" read when cached metadata is displayed for the current repo.
  const cachedCtx = ctxFor(match("/r/pulls"), DATA, { browse: true });
  shell(cachedCtx, VIEWS.prs(cachedCtx));
  assert.ok(cachedCtx.read.includes("repos"), "shell tabs register live repos read when repo metadata is cached");

  const { repos: _omit, ...noRepos } = DATA;
  const coldCtx = ctxFor(match("/r/pulls"), noRepos, { browse: true });
  shell(coldCtx, VIEWS.prs(coldCtx));
  assert.ok(!coldCtx.read.includes("repos"), "shell tabs do not fetch /repos when not cached");

  // Bundle check: navigate / -> /r/pulls, then SSE update updates PR and issue tab counts live.
  let openPrs = 5;
  let openIssues = 3;
  const sim = await runBundleAt("/", {
    "/api/v1/health": { features: ["browse"] },
    "/api/v1/repos": () => [{ name: "r", default_branch: "staging", branches: ["alpha", "staging"], open_prs: openPrs, open_issues: openIssues }],
    "/api/v1/repos/r/prs?open=true": [],
    "/api/v1/events?limit=200": [],
  });
  sim.clickLink("/r/pulls");
  await sim.flush();
  const navBefore = sim.html.match(/<nav.*?<\/nav>/)?.[0] || "";
  assert.ok(navBefore.includes('<span class="t">prs</span> <span class="n">5</span>'), `initial PR badge should be 5 (got: ${navBefore})`);
  assert.ok(navBefore.includes('<span class="t">issues</span> <span class="n">3</span>'), `initial issue badge should be 3 (got: ${navBefore})`);

  const reposBefore = sim.fetched.filter((u) => u === "/api/v1/repos").length;
  openPrs = 2;
  openIssues = 1;
  await sim.emitUpdate();
  const reposAfter = sim.fetched.filter((u) => u === "/api/v1/repos").length;
  const navAfter = sim.html.match(/<nav.*?<\/nav>/)?.[0] || "";
  assert.ok(reposAfter > reposBefore, "SSE update refetches /api/v1/repos for live tab counts");
  assert.ok(navAfter.includes('<span class="t">prs</span> <span class="n">2</span>'), `updated PR badge should be 2 (got: ${navAfter})`);
  assert.ok(navAfter.includes('<span class="t">issues</span> <span class="n">1</span>'), `updated issue badge should be 1 (got: ${navAfter})`);
  assert.ok(!navAfter.includes('<span class="n">5</span>'), `stale PR badge 5 must be gone (got: ${navAfter})`);
});

test("search & bundle regression: unmarked /branches falls back to HEAD instead of guessing branch[0]", async () => {
  // Unit check: cachedDefaultBranch only returns a confirmed default branch.
  const unmarkedCtx = ctxFor(
    match("/r/search", "?q=x"),
    { "branches:r": [{ name: "alpha" }, { name: "staging" }], "search:r:x": { files: ["x.js"], matches: [{ path: "x.js", line: 3, text: "x" }] } },
    { browse: true },
  );
  assert.equal(cachedDefaultBranch(unmarkedCtx, "r"), "", "must not guess br[0] when no branch is marked default");
  const pageHtml = VIEWS.search(unmarkedCtx).body.html;
  assert.ok(pageHtml.includes('href="/r/blob/HEAD/x.js"'), `search page falls back to HEAD (got: ${pageHtml})`);
  assert.ok(pageHtml.includes('href="/r/blob/HEAD/x.js#L3"'), "search match falls back to HEAD");
  assert.ok(!pageHtml.includes("/r/blob/alpha/"), "must never link to unmarked first branch alpha");

  const sheetCtx = { ...unmarkedCtx, ui: { ...unmarkedCtx.ui, search: { text: "x", q: "x" } } };
  const sheetHtml = searchSheet(sheetCtx).html;
  assert.ok(sheetHtml.includes('href="/r/blob/HEAD/x.js"'), "search modal also falls back to HEAD");
  assert.ok(!sheetHtml.includes("/r/blob/alpha/"), "search modal must never link to unmarked first branch alpha");

  // Confirmed default branch from branches:{repo} or repos still wins over HEAD.
  const markedCtx = ctxFor(
    match("/r/search", "?q=x"),
    { "branches:r": [{ name: "alpha" }, { name: "staging", default: true }], "search:r:x": { files: ["x.js"] } },
    { browse: true },
  );
  assert.equal(cachedDefaultBranch(markedCtx, "r"), "staging");
  assert.ok(VIEWS.search(markedCtx).body.html.includes('href="/r/blob/staging/x.js"'), "uses confirmed default branch staging");

  const reposCtx = ctxFor(
    match("/r/search", "?q=x"),
    { repos: [{ name: "r", default_branch: "staging" }], "branches:r": [{ name: "alpha" }, { name: "staging" }], "search:r:x": { files: ["x.js"] } },
    { browse: true },
  );
  assert.equal(cachedDefaultBranch(reposCtx, "r"), "staging");
  assert.ok(VIEWS.search(reposCtx).body.html.includes('href="/r/blob/staging/x.js"'), "uses default_branch from cached repos");

  // Bundle check: cache unmarked /branches on /r/branches, then navigate to /r/search?q=x.
  const sim = await runBundleAt("/r/branches", {
    "/api/v1/health": { features: ["browse"] },
    "/api/v1/repos/r/branches": [
      { name: "alpha", sha: SHA, summary: "a", author: "dev", timestamp: 1700000000 },
      { name: "staging", sha: SHA, summary: "s", author: "dev", timestamp: 1700000001 },
    ],
    "/api/v1/repos/r/search?q=x": { files: ["x.js"], matches: [{ path: "x.js", line: 7, text: "const x = 1;" }] },
  });
  sim.clickLink("/r/search?q=x");
  await sim.flush();
  assert.ok(sim.html.includes('href="/r/blob/HEAD/x.js"'), `bundle search links to HEAD (got: ${sim.html})`);
  assert.ok(sim.html.includes('href="/r/blob/HEAD/x.js#L7"'), "bundle search line match links to HEAD");
  assert.ok(!sim.html.includes("/r/blob/alpha/"), "bundle search must not link to alpha");
});

test("parts & bundle regression: failed /repos lookup surfaces error and retries instead of selecting branch[0]", async () => {
  // Unit check: when /branches is unmarked and /repos fails (503), repoRef surfaces the error and never picks alpha.
  const errCtx = (route) => ({
    ...ctxFor(route, { "branches:r": [{ name: "alpha" }, { name: "staging" }] }, { browse: true, stats: true }),
    data: (key) => {
      if (key === "repos") return { has: false, data: undefined, error: new Error("HTTP 503"), loading: false };
      if (key === "branches:r") return { has: true, data: [{ name: "alpha" }, { name: "staging" }], error: null, loading: false };
      throw new Error(`unexpected downstream fetch ${key}`);
    },
  });
  const res = repoRef(errCtx(match("/r/tree")), "r", "");
  assert.equal(res.ref, null, "must not select alpha when /repos failed");
  assert.ok(res.gate?.html.includes('role="alert"') && res.gate.html.includes("503"), `must surface /repos error (got: ${res.gate?.html})`);

  // Ref-less tree, commits, and stats views all surface the error without fetching alpha.
  for (const [view, route] of [
    ["tree", match("/r/tree")],
    ["commits", match("/r/commits")],
    ["stats", match("/r/stats")],
  ]) {
    const out = VIEWS[view](errCtx(route));
    assert.ok(out.body.html.includes('role="alert"') && out.body.html.includes("503"), `${view} surfaces /repos error`);
  }

  // Bundle checks: ref-less /r/tree, /r/commits, and /r/stats surface 503 and recover to staging on retry.
  for (const { path: startPath, badUrl, goodUrl, marker, goodResp } of [
    {
      path: "/r/tree",
      badUrl: "/api/v1/repos/r/tree/alpha",
      goodUrl: "/api/v1/repos/r/tree/staging",
      marker: "STAGING_TREE.md",
      goodResp: { ref: "staging", path: "", entries: [{ name: "STAGING_TREE.md", path: "STAGING_TREE.md", kind: "blob", size: 9 }], commit: SHA },
    },
    {
      path: "/r/commits",
      badUrl: "/api/v1/repos/r/commits/alpha?limit=50&skip=0",
      goodUrl: "/api/v1/repos/r/commits/staging?limit=50&skip=0",
      marker: "staging commit msg",
      goodResp: { commits: [{ sha: SHA, short_sha: "abc1234", summary: "staging commit msg", author_name: "dev", author_time: 1700000000 }], has_more: false },
    },
    {
      path: "/r/stats",
      badUrl: "/api/v1/repos/r/stats/alpha",
      goodUrl: "/api/v1/repos/r/stats/staging",
      marker: "Rust",
      goodResp: { languages: [{ name: "Rust", loc: 42, files: 2 }], prod_loc: 42, test_loc: 0, total_loc: 42 },
    },
  ]) {
    let reposFail = true;
    const sim = await runBundleAt(startPath, {
      "/api/v1/health": { features: ["browse", "stats"] },
      "/api/v1/repos/r/branches": [{ name: "alpha" }, { name: "staging" }],
      "/api/v1/repos": () =>
        reposFail ? { __status: 503, body: { error: "service unavailable" } } : [{ name: "r", default_branch: "staging", branches: ["alpha", "staging"] }],
      [goodUrl]: goodResp,
    });
    assert.ok(sim.html.includes('role="alert"'), `${startPath} renders error alert on /repos 503 (got: ${sim.html})`);
    assert.ok(!sim.fetched.includes(badUrl), `${startPath} must not request ${badUrl} on /repos 503`);

    // Once /repos recovers, cache retry resolves staging and renders real content.
    reposFail = false;
    await sim.runTimers();
    assert.ok(sim.fetched.includes(goodUrl), `${startPath} retries /repos and fetches ${goodUrl} (fetched: ${sim.fetched.join(", ")})`);
    assert.ok(!sim.fetched.includes(badUrl), `${startPath} never requested ${badUrl} after retry`);
    assert.ok(sim.html.includes(marker), `${startPath} renders staging content after retry`);
  }
});

test("parts & bundle regression: unmarked /branches with /repos omitting repo or default_branch returns unavailable state", async () => {
  const cases = [
    { label: "omits repo", repos: [], expectedText: "no such repo" },
    { label: "omits default_branch", repos: [{ name: "r" }], expectedText: "no default branch" },
  ];

  // Unit checks: repoRef and ref-less tree/commits/stats views never guess branch[0] ("alpha").
  for (const { label, repos, expectedText } of cases) {
    const mkCtx = (route) => ({
      ...ctxFor(route, { "branches:r": [{ name: "alpha" }, { name: "staging" }], repos }, { browse: true, stats: true }),
      data: (key) => {
        if (key === "repos") return { has: true, data: repos, error: null, loading: false };
        if (key === "branches:r") return { has: true, data: [{ name: "alpha" }, { name: "staging" }], error: null, loading: false };
        throw new Error(`unexpected downstream fetch ${key} (${label})`);
      },
    });
    const res = repoRef(mkCtx(match("/r/tree")), "r", "");
    assert.equal(res.ref, null, `repoRef must not pick alpha when /repos ${label}`);
    assert.ok(res.gate?.html.includes(expectedText), `repoRef must show "${expectedText}" when /repos ${label} (got: ${res.gate?.html})`);

    for (const [view, route] of [
      ["tree", match("/r/tree")],
      ["commits", match("/r/commits")],
      ["stats", match("/r/stats")],
    ]) {
      const out = VIEWS[view](mkCtx(route));
      assert.ok(out.body.html.includes(expectedText), `${view} shows "${expectedText}" when /repos ${label} (got: ${out.body.html})`);
    }
  }

  // Bundle checks: cold load /r/tree, /r/commits, and /r/stats never fetch /alpha and render unavailable state.
  for (const { label, repos, expectedText } of cases) {
    for (const { path: startPath, badUrl } of [
      { path: "/r/tree", badUrl: "/api/v1/repos/r/tree/alpha" },
      { path: "/r/commits", badUrl: "/api/v1/repos/r/commits/alpha?limit=50&skip=0" },
      { path: "/r/stats", badUrl: "/api/v1/repos/r/stats/alpha" },
    ]) {
      const sim = await runBundleAt(startPath, {
        "/api/v1/health": { features: ["browse", "stats"] },
        "/api/v1/repos/r/branches": [{ name: "alpha" }, { name: "staging" }],
        "/api/v1/repos": repos,
      });
      assert.ok(!sim.fetched.includes(badUrl), `${startPath} must not fetch ${badUrl} when /repos ${label} (fetched: ${sim.fetched.join(", ")})`);
      assert.ok(sim.html.includes(expectedText), `${startPath} renders "${expectedText}" when /repos ${label} (got: ${sim.html})`);
    }
  }
});

test("bundle-ui regression: preserves multi-variable export const parity and rejects unsupported live-binding syntax", async () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "aui-bundle-sem-"));
  try {
    // 1) Multi-variable export const (nested commas, arrows, regexes, templates, ASI, re-export, hoisted imports)
    // produces the exact same result natively and bundled.
    fs.writeFileSync(
      path.join(dir, "dep.js"),
      [
        'export const a = 1, b = 2, c = (10, 20), d = { k: 1, m: 2 }, e = [3, 4], f = /x,y/, g = `p,${a + b};`;',
        "export const fn = (x, y) => { const z = x + y; return z; }, h = fn(5, 6)",
        "export const noSemi = 99",
        "export function helper() { let y = 0; y++\n return noSemi + y; }",
        "export const propAccess = ({ import: 7, export: 8 }).export;",
      ].join("\n"),
    );
    fs.writeFileSync(path.join(dir, "re.js"), 'export { b, h as sum, g } from "./dep.js";\n');
    fs.writeFileSync(
      path.join(dir, "entry.js"),
      [
        "globalThis.out = [a, b, c, d.m, e[1], f.source, g, sum, noSemi, helper(), propAccess];",
        'import { a, c, d, e, f, noSemi, helper, propAccess } from "./dep.js";',
        'import { b, sum, g } from "./re.js";',
      ].join("\n"),
    );

    const prevOut = globalThis.out;
    let nativeOut;
    try {
      await import(pathToFileURL(path.join(dir, "entry.js")).href);
      nativeOut = globalThis.out;
    } finally {
      if (prevOut === undefined) delete globalThis.out;
      else globalThis.out = prevOut;
    }
    const box = { globalThis: {} };
    vm.runInNewContext(bundle(dir, "entry.js"), box);
    const bundledOut = Array.from(box.globalThis.out);
    assert.deepEqual(bundledOut, nativeOut, "bundled output must match native ESM output");
    assert.deepEqual(bundledOut, [1, 2, 20, 2, 4, "x,y", "p,3;", 11, 99, 100, 8]);

    // 2) Live mutable bindings are rejected instead of silently snapshotted.
    const rejected = [
      ["live-let.js", "export let x = 0; export function inc() { x++; } export const a = 1, b = 2;", /export let is not supported/],
      ["live-var.js", "export var x = 0;", /export var is not supported/],
      ["live-list.js", "let x = 0; export function inc() { x++; } export { x };", /local export \{ \.\.\. \} is not supported/],
      ["live-fn-assign.js", "export function f() { return 1; } export function swap() { f = () => 2; }", /reassigning exported function "f"/],
      ["live-class-assign.js", "export class C {} export function swap() { C = class {}; }", /reassigning exported class "C"/],
      ["live-fn-inc.js", "export function f() {} export function bump() { ++f; }", /reassigning exported function "f"/],
      ["destruct-first.js", "export const { a } = { a: 1 };", /unsupported destructured export/],
      ["destruct-second.js", "export const a = 1, { b } = { b: 2 };", /unsupported destructured export/],
      ["dyn-import.js", 'export function f() { return import("./dep.js"); }', /dynamic import\(\) or import\.meta is not supported/],
      ["import-meta.js", "export function f() { return import.meta.url; }", /dynamic import\(\) or import\.meta is not supported/],
    ];
    for (const [name, code, pattern] of rejected) {
      fs.writeFileSync(path.join(dir, name), code);
      assert.throws(() => bundle(dir, name), pattern, `${name} must be rejected at bundle time`);
    }

    // 3) Missing named imports, missing re-exports, and duplicate exports are rejected at bundle time.
    fs.writeFileSync(path.join(dir, "bad-imp.js"), 'import { nope } from "./dep.js"; console.log(nope);');
    assert.throws(() => bundle(dir, "bad-imp.js"), /does not export "nope"/);

    fs.writeFileSync(path.join(dir, "bad-re.js"), 'export { nope } from "./dep.js";');
    assert.throws(() => bundle(dir, "bad-re.js"), /does not export "nope"/);

    fs.writeFileSync(path.join(dir, "dup-exp.js"), "export const x = 1;\nexport const x = 2;\n");
    assert.throws(() => bundle(dir, "dup-exp.js"), /duplicate export "x"/);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test("search & bundle regression: cached branch and repos metadata register live reads and refresh on SSE tick", async () => {
  // 1) Cache-level repro: seeded branches:r is registered by search and refreshed on cache.tick().
  const c = createCache();
  c.seed("branches:r", [{ name: "old", default: true }]);
  let branch = "old";
  const api = {
    branches: () => [{ name: branch, default: true }],
    search: () => ({ files: [`${branch}.txt`] }),
  };
  const ctx = {
    route: match("/r/search", "?q=txt"),
    caps: createCaps([...BASE, "browse"]),
    ui: { open: new Map(), mdMode: {}, sheet: null, typed: "", busy: null, err: null, q: "", search: { text: "", q: "" } },
    peek: c.peek,
    data: (k, l) => c.read(k, (s) => l(api, s)),
  };
  const draw = () => {
    c.begin();
    const html = shell(ctx, VIEWS.search(ctx)).html;
    c.end();
    return html;
  };
  draw();
  await c.wait("search:r:txt");
  const beforeHtml = draw();
  assert.ok(c.current().includes("branches:r"), `search must register cached branches:r (current: ${c.current()})`);
  assert.ok(beforeHtml.includes('href="/r/blob/old/old.txt"'), `initial search link uses old branch (got: ${beforeHtml})`);

  branch = "new";
  c.tick();
  await new Promise((r) => setImmediate(r));
  const afterHtml = draw();
  assert.ok(afterHtml.includes('href="/r/blob/new/new.txt"'), `SSE tick must refresh default branch to new (got: ${afterHtml})`);
  assert.ok(!afterHtml.includes("/r/blob/old/"), "stale default branch link must be gone after tick");

  // 2) Cached repos metadata is also registered by search and refreshed on cache.tick().
  const c2 = createCache();
  c2.seed("repos", [{ name: "r", default_branch: "old" }]);
  let repoBranch = "old";
  const api2 = {
    repos: () => [{ name: "r", default_branch: repoBranch }],
    search: () => ({ files: [`${repoBranch}.txt`] }),
  };
  const makeCtx2 = () => ({
    route: match("/r/search", "?q=txt"),
    caps: createCaps([...BASE, "browse"]),
    ui: { open: new Map(), mdMode: {}, sheet: null, typed: "", busy: null, err: null, q: "", search: { text: "", q: "" } },
    repos: c2.peek("repos"),
    peek: c2.peek,
    data: (k, l) => c2.read(k, (s) => l(api2, s)),
  });
  const draw2 = () => {
    c2.begin();
    const cctx = makeCtx2();
    const html = shell(cctx, VIEWS.search(cctx)).html;
    c2.end();
    return html;
  };
  draw2();
  await c2.wait("search:r:txt");
  assert.ok(draw2().includes('href="/r/blob/old/old.txt"'));
  assert.ok(c2.current().includes("repos"), "search must register cached repos read");
  repoBranch = "new";
  c2.tick();
  await new Promise((r) => setImmediate(r));
  assert.ok(draw2().includes('href="/r/blob/new/new.txt"'), "SSE tick must refresh cached repos default branch");

  // 3) Full bundle check: cache /branches on /r/branches, navigate to /r/search, then SSE update after default-branch flip.
  let liveBranch = "old";
  const sim = await runBundleAt("/r/branches", {
    "/api/v1/health": { features: ["browse"] },
    "/api/v1/repos/r/branches": () => [
      { name: liveBranch, default: true, sha: SHA, summary: "cur", author: "dev", timestamp: 1700000000 },
      { name: "other", default: false, sha: SHA, summary: "o", author: "dev", timestamp: 1700000001 },
    ],
    "/api/v1/repos/r/search?q=txt": () => ({ files: [`${liveBranch}.txt`] }),
  });
  sim.clickLink("/r/search?q=txt");
  await sim.flush();
  assert.ok(sim.html.includes('href="/r/blob/old/old.txt"'), `bundle search initially links to old branch (got: ${sim.html})`);

  const branchesBefore = sim.fetched.filter((u) => u === "/api/v1/repos/r/branches").length;
  liveBranch = "new";
  await sim.emitUpdate();
  const branchesAfter = sim.fetched.filter((u) => u === "/api/v1/repos/r/branches").length;
  assert.ok(branchesAfter > branchesBefore, "SSE update refetches /branches for live search links");
  assert.ok(sim.html.includes('href="/r/blob/new/new.txt"'), `bundle search links update to new branch (got: ${sim.html})`);
  assert.ok(!sim.html.includes("/r/blob/old/"), "stale old branch must not remain in search links");
});

test("bundle-ui regression: rejects destructuring/parenthesized/for-loop reassignments of exported functions and classes", async () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "anvil-bundle-mut-"));
  try {
    const rejected = [
      ["arr-destr.js", "export function f() { return 1; } export function s() { [f] = [() => 2]; }"],
      ["arr-rest.js", "export function f() { return 1; } export function s() { [, ...f] = [1, 2]; }"],
      ["arr-nested.js", "export function f() { return 1; } export function s() { [[(f) = () => 3]] = [[]]; }"],
      ["obj-shorthand.js", "export function f() { return 1; } export function s() { ({ f } = { f: () => 2 }); }"],
      ["obj-shorthand-def.js", "export function f() { return 1; } export function s() { ({ f = () => 2 } = {}); }"],
      ["obj-rename.js", "export function f() { return 1; } export function s() { ({ a: f } = { a: () => 2 }); }"],
      ["obj-computed.js", 'export function f() { return 1; } export function s() { const k = "a"; ({ [k]: [f] } = { a: [() => 2] }); }'],
      ["obj-rest.js", "export function f() { return 1; } export function s() { ({ ...f } = { a: 1 }); }"],
      ["paren-assign.js", "export function f() { return 1; } export function s() { (f) = () => 2; }"],
      ["paren-compound.js", "export function f() { return 1; } export function s() { ((f)) ||= () => 2; }"],
      ["paren-postinc.js", "export function f() { return 1; } export function s() { (f)++; }"],
      ["paren-preinc.js", "export function f() { return 1; } export function s() { ++(f); }"],
      ["for-of.js", "export function f() { return 1; } export function s() { for (f of [() => 2]) {} }"],
      ["for-in.js", "export function f() { return 1; } export function s() { for (f in { a: 1 }) {} }"],
      ["for-await-of.js", "export function f() { return 1; } export async function s() { for await (f of [() => 2]) {} }"],
      ["for-of-arr.js", "export function f() { return 1; } export function s() { for ([f] of [[() => 2]]) {} }"],
      ["for-of-obj.js", "export function f() { return 1; } export function s() { for ({ a: f } of [{ a: () => 2 }]) {} }"],
      ["for-of-paren.js", "export function f() { return 1; } export function s() { for ((f) of [() => 2]) {} }"],
      ["if-destr.js", "export function f() { return 1; } export function s() { if (true) [f] = [() => 2]; }"],
      ["if-cond-destr.js", "export function f() { return 1; } export function s() { if ([f] = [() => 2]) {} }"],
      ["if-cond-assign.js", "export function f() { return 1; } export function s() { if (f = () => 2) {} }"],
      ["after-fn-decl.js", "export function f() { return 1; }\n[f] = [() => 2];"],
      ["after-arrow-block.js", "export function f() { return 1; } export function s() { const g = () => {}\n[f] = [() => 2]; }"],
      ["after-if-block.js", "export function f() { return 1; } export function s() { if (true) {}\n[f] = [() => 2]; }"],
      ["def-val-side-effect.js", "export function f() { return 1; } export function s() { const [a = ([f] = [() => 2])] = []; return a; }"],
      ["param-def-side-effect.js", "export function f() { return 1; } export function s(a = (f = () => 2)) { return a; }"],
      ["tmpl-destr.js", "export function f() { return 1; } export function s() { return `${[f] = [() => 2]}`; }"],
      ["class-destr.js", "export class C {} export function s() { [C] = [class {}]; }"],
      ["class-static-block.js", "export class C {} class D { static { C = class {}; } }"],
      ["async-gen-destr.js", "export async function* f() { yield 1; } export function s() { [f] = [() => 2]; }"],
      ["direct-eval.js", 'export function f() { return 1; } export function s() { eval("f = () => 2"); }'],
    ];
    for (const [name, code] of rejected) {
      fs.writeFileSync(path.join(dir, name), code);
      assert.throws(() => bundle(dir, name), /reassigning exported|direct eval/, `${name} must be rejected`);
    }

    // Safe non-reassignments (local declarations, property keys, member accesses, class fields, ASI) still bundle with native ESM parity.
    fs.writeFileSync(
      path.join(dir, "safe.js"),
      [
        "export function f() { return 1; }",
        "export function checks() {",
        "  const [f] = [20];",
        "  const { a: [f2] = [30] } = {};",
        "  const fn1 = ([f] = [40]) => f;",
        "  function fn2(f = 50) { return f; }",
        "  let a;",
        "  ({ f: a } = { f: 60 });",
        "  let b;",
        "  [b = f] = [];",
        "  const obj = {};",
        "  obj[f] = 70;",
        "  const box = { x: 0 };",
        "  [box.x] = [80];",
        "  class Holder { f = 90; }",
        "  let x = 1;",
        "  x++",
        "  f;",
        "  f",
        "  ++x;",
        "  let sum = 0;",
        "  for (const [f] of [[1], [2]]) sum += f;",
        "  return [f, f2, fn1(), fn2(), a, b, obj[f], box.x, new Holder().f, x, sum];",
        "}",
      ].join("\n"),
    );
    fs.writeFileSync(path.join(dir, "safe-entry.js"), 'import { f, checks } from "./safe.js"; globalThis.safeOut = [f(), ...checks()];');

    const prev = globalThis.safeOut;
    let nativeOut;
    try {
      await import(pathToFileURL(path.join(dir, "safe-entry.js")).href);
      nativeOut = globalThis.safeOut;
    } finally {
      if (prev === undefined) delete globalThis.safeOut;
      else globalThis.safeOut = prev;
    }
    const box = { globalThis: {} };
    vm.runInNewContext(bundle(dir, "safe-entry.js"), box);
    assert.deepEqual(Array.from(box.globalThis.safeOut), nativeOut);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test("bundle-ui regression: traverses imports and re-exports in source order to match native ESM initialization", async () => {
  const cases = [
    {
      name: "reexport-before-import",
      files: {
        "a.js": 'globalThis.order.push("A"); export const a = 1;',
        "b.js": 'globalThis.order.push("B");',
        "entry.js": 'export { a } from "./a.js";\nimport "./b.js";',
      },
      expected: ["A", "B"],
    },
    {
      name: "interleaved-reexports-and-imports",
      files: {
        "a.js": 'globalThis.order.push("A"); export const a = 1;',
        "b.js": 'globalThis.order.push("B"); export const b = 2;',
        "c.js": 'globalThis.order.push("C"); export const c = 3;',
        "d.js": 'globalThis.order.push("D");',
        "entry.js": 'export { a } from "./a.js";\nimport { b } from "./b.js";\nexport { c } from "./c.js";\nimport "./d.js";\nglobalThis.order.push(`E:${b}`);',
      },
      expected: ["A", "B", "C", "D", "E:2"],
    },
  ];

  for (const tc of cases) {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), `anvil-bundle-order-${tc.name}-`));
    try {
      for (const [k, v] of Object.entries(tc.files)) fs.writeFileSync(path.join(dir, k), v);
      const prev = globalThis.order;
      let nativeOrder;
      try {
        globalThis.order = [];
        await import(pathToFileURL(path.join(dir, "entry.js")).href);
        nativeOrder = globalThis.order;
      } finally {
        if (prev === undefined) delete globalThis.order;
        else globalThis.order = prev;
      }
      const box = { order: [] };
      box.globalThis = box;
      vm.runInNewContext(bundle(dir, "entry.js"), box);
      assert.deepEqual(Array.from(box.order), nativeOrder, `${tc.name}: bundled init order must match native ESM`);
      assert.deepEqual(Array.from(box.order), tc.expected);
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  }
});

test("parts & bundle regression: failed or empty /branches falls back to /repos default branch", async () => {
  // Unit checks: repoRef and repoBranches fall back to /repos when /branches fails (503) or returns [].
  for (const [label, brEntry] of [
    ["503 error", { has: false, data: undefined, error: new Error("HTTP 503"), loading: false }],
    ["empty list", { has: true, data: [], error: null, loading: false }],
  ]) {
    const mkCtx = (reposEntry) => {
      const read = [];
      return {
        ...ctxFor(match("/r/commits"), {}, { browse: true, stats: true }),
        read,
        data: (key) => {
          read.push(key);
          if (key === "branches:r") return brEntry;
          if (key === "repos") return reposEntry;
          throw new Error(`unexpected fetch ${key} (${label})`);
        },
      };
    };

    const loadingCtx = mkCtx({ has: false, data: undefined, error: null, loading: true });
    const pending = repoRef(loadingCtx, "r");
    assert.equal(pending.ref, null, `${label}: waits on /repos while loading`);
    assert.ok(pending.gate?.html.includes('aria-busy="true"'), `${label}: shows loading gate while /repos resolves`);
    assert.ok(loadingCtx.read.includes("branches:r") && loadingCtx.read.includes("repos"), `${label}: reads branches then /repos`);

    const okRepos = { has: true, data: [{ name: "r", default_branch: "staging", branches: ["staging", "main"] }], error: null, loading: false };
    const resolved = repoRef(mkCtx(okRepos), "r");
    assert.equal(resolved.ref, "staging", `${label}: resolves staging from /repos`);
    assert.equal(resolved.gate, null, `${label}: no gate when /repos resolves default_branch`);
    assert.deepEqual(resolved.info.branches, ["staging", "main"], `${label}: uses branch list from /repos`);
    assert.deepEqual(repoBranches(mkCtx(okRepos), "r"), ["staging", "main"], `${label}: repoBranches falls back to /repos`);

    const missingRes = repoRef(mkCtx({ has: true, data: [], error: null, loading: false }), "r");
    assert.equal(missingRes.ref, null);
    assert.ok(missingRes.gate?.html.includes("no such repo"), `${label}: shows no such repo when absent from /repos`);

    const noDefRes = repoRef(mkCtx({ has: true, data: [{ name: "r", default_branch: "", branches: [] }], error: null, loading: false }), "r");
    assert.equal(noDefRes.ref, null);
    if (brEntry.error) {
      assert.ok(noDefRes.gate?.html.includes('role="alert"') && noDefRes.gate.html.includes("503"), `${label}: surfaces /branches error when /repos has no default_branch`);
    } else {
      assert.ok(noDefRes.gate?.html.includes("no branches"), `${label}: shows no branches for genuinely empty repo`);
    }
  }

  // Full bundle checks: cold /r/commits, /r/tree, and /r/stats recover from /branches 503 or [] via /repos.
  for (const [brLabel, brResp] of [
    ["503", { __status: 503, body: { error: "service unavailable" } }],
    ["empty", []],
  ]) {
    for (const { startPath, dataUrl, dataResp, marker } of [
      {
        startPath: "/r/commits",
        dataUrl: "/api/v1/repos/r/commits/staging?limit=50&skip=0",
        dataResp: { commits: [{ sha: SHA, short_sha: "abc1234", summary: "staging fallback commit", author_name: "dev", author_time: 1700000000 }], has_more: false },
        marker: "staging fallback commit",
      },
      {
        startPath: "/r/tree",
        dataUrl: "/api/v1/repos/r/tree/staging",
        dataResp: { ref: "staging", path: "", entries: [{ name: "FALLBACK.md", path: "FALLBACK.md", kind: "blob", size: 12 }], commit: SHA },
        marker: "FALLBACK.md",
      },
      {
        startPath: "/r/stats",
        dataUrl: "/api/v1/repos/r/stats/staging",
        dataResp: { languages: [{ name: "Rust", loc: 30, files: 1 }], prod_loc: 30, test_loc: 0, total_loc: 30 },
        marker: "Rust",
      },
    ]) {
      const sim = await runBundleAt(startPath, {
        "/api/v1/health": { features: ["browse", "stats"] },
        "/api/v1/repos/r/branches": brResp,
        "/api/v1/repos": [{ name: "r", default_branch: "staging", branches: ["staging", "main"] }],
        [dataUrl]: dataResp,
      });
      await sim.flush(60);
      assert.ok(sim.fetched.includes("/api/v1/repos"), `${startPath} (${brLabel}): falls back to /api/v1/repos`);
      assert.ok(sim.fetched.includes(dataUrl), `${startPath} (${brLabel}): loads ${dataUrl} (fetched: ${sim.fetched.join(", ")})`);
      assert.ok(!sim.html.includes('role="alert"'), `${startPath} (${brLabel}): does not render error alert (got: ${sim.html})`);
      assert.ok(sim.html.includes(marker), `${startPath} (${brLabel}): renders staging content`);
      assert.ok(sim.html.includes("staging"), `${startPath} (${brLabel}): populates branch picker with staging`);
    }

    // Explicit ref also populates branch picker alternatives from /repos when /branches fails or is empty.
    const explicit = await runBundleAt("/r/commits/staging", {
      "/api/v1/health": { features: ["browse"] },
      "/api/v1/repos/r/branches": brResp,
      "/api/v1/repos": [{ name: "r", default_branch: "staging", branches: ["staging", "main"] }],
      "/api/v1/repos/r/commits/staging?limit=50&skip=0": { commits: [], has_more: false },
    });
    await explicit.flush(60);
    assert.ok(explicit.html.includes('value="/r/commits/main"'), `/r/commits/staging (${brLabel}): picker falls back to /repos branches`);
  }
});

test("bundle-ui regression: preserves statement boundaries when stripping imports and exports", async () => {
  const cases = [
    {
      name: "asi-import-array",
      files: {
        "dep.js": "export const x = 2;",
        "app.js": 'globalThis.res = 1\nimport {x} from "./dep.js";\n[1,2].forEach(v => globalThis.res += v*x);',
      },
      expected: 7,
    },
    {
      name: "asi-nosemi-import-call-regex-template-unary",
      files: {
        "dep.js": "export const x = 2;\nexport const y = 3;",
        "app.js": [
          "let n = 1",
          'import { /* }, */ x } from "./dep.js" // trailing comment',
          "[1, 2].forEach((v) => (n += v * x))",
          "const fn = () => 99",
          "let ref = fn",
          'import { y } from "./dep.js"',
          "(() => { n += y })()",
          "let base = 10",
          'import "./dep.js"',
          '/10/.test(String(base)) && (n += base)',
          "const tag = () => 'tagged'",
          "let kept = tag",
          'import * as ns from "./dep.js"',
          "`noop ${ns.x}`",
          "let sum = 5",
          'import { x as x2 } from "./dep.js"',
          "+x2",
          "globalThis.res = [n, typeof ref, typeof kept, sum];",
        ].join("\n"),
      },
      expected: [20, "function", "function", 5],
    },
    {
      name: "asi-reexport-empty-export-obj-comment-semi",
      files: {
        "dep.js": "export const x = 2;",
        "app.js": [
          "const o = { k: 1 }",
          'export { x } from "./dep.js"',
          "[1, 2].forEach((v) => (o.k += v))",
          "let m = 1 // not a semicolon;",
          "export {}",
          "[3, 4].forEach((v) => (m += v))",
          "globalThis.res = [o.k, m];",
        ].join("\n"),
      },
      expected: [4, 8],
    },
  ];

  for (const tc of cases) {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), `anvil-bundle-asi-${tc.name}-`));
    try {
      for (const [k, v] of Object.entries(tc.files)) fs.writeFileSync(path.join(dir, k), v);
      const prev = globalThis.res;
      let nativeRes;
      try {
        delete globalThis.res;
        await import(pathToFileURL(path.join(dir, "app.js")).href);
        nativeRes = globalThis.res;
      } finally {
        if (prev === undefined) delete globalThis.res;
        else globalThis.res = prev;
      }
      const box = {};
      box.globalThis = box;
      vm.runInNewContext(bundle(dir, "app.js"), box);
      const bundledRes = Array.isArray(tc.expected) ? Array.from(box.res) : box.res;
      assert.deepEqual(bundledRes, nativeRes, `${tc.name}: bundled result must match native ESM`);
      assert.deepEqual(bundledRes, tc.expected, `${tc.name}: expected value`);
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  }
});

test("cache: load shares in-flight requests with read in both orders and survives render end", async () => {
  // 1) load() starts first, read() joins without starting a second request; end() does not abort while load() waits.
  const c = createCache();
  let calls = 0;
  let aborted = false;
  let resolveReq;
  const loader = (signal) => {
    calls++;
    signal?.addEventListener("abort", () => {
      aborted = true;
    });
    return new Promise((r) => {
      resolveReq = r;
    });
  };
  const p1 = c.load("repos", loader);
  const p2 = c.load("repos", loader);
  assert.equal(calls, 1, "concurrent load() calls share a single fetch");

  // Render that does NOT touch "repos" must not abort the active load().
  c.begin();
  c.end();
  assert.equal(aborted, false, "end() must not abort an entry awaited by load()");

  // View read() joins the same in-flight request.
  c.begin();
  const entry = c.read("repos", loader);
  c.end();
  assert.equal(entry.loading, true);
  assert.equal(calls, 1, "read() reuses in-flight request started by load()");

  resolveReq([{ name: "r" }]);
  assert.deepEqual(await p1, [{ name: "r" }]);
  assert.deepEqual(await p2, [{ name: "r" }]);
  assert.deepEqual(c.peek("repos"), [{ name: "r" }]);

  // 2) read() starts first, load() joins, then view leaves screen: load() keeps the request alive.
  let calls2 = 0;
  let aborted2 = false;
  let resolveReq2;
  const loader2 = (signal) => {
    calls2++;
    signal?.addEventListener("abort", () => {
      aborted2 = true;
    });
    return new Promise((r) => {
      resolveReq2 = r;
    });
  };
  c.begin();
  c.read("other", loader2);
  c.end();
  const p3 = c.load("other", loader2);
  assert.equal(calls2, 1, "load() reuses in-flight request started by read()");
  c.begin();
  c.end();
  assert.equal(aborted2, false, "leaving screen does not abort request awaited by load()");
  resolveReq2("ok");
  assert.equal(await p3, "ok");

  // 3) Off-screen load() failure rejects callers and leaves entry stale so a later read() retries immediately.
  let failCalls = 0;
  let shouldFail = true;
  const flaky = () => {
    failCalls++;
    return shouldFail ? Promise.reject(new Error("boom")) : Promise.resolve("recovered");
  };
  await assert.rejects(() => c.load("flaky", flaky), /boom/);
  assert.equal(failCalls, 1);
  shouldFail = false;
  c.begin();
  const retryRead = c.read("flaky", flaky);
  c.end();
  assert.equal(retryRead.loading, true, "next read() retries immediately after background load() failure");
  assert.equal(failCalls, 2);
  await flush();
  assert.equal(c.peek("flaky"), "recovered");
});

test("bundle regression: direct code links start loading immediately while /health is pending", async () => {
  const cases = [
    {
      url: "/r/tree/main",
      apiUrl: "/api/v1/repos/r/tree/main",
      resp: { ref: "main", path: "", entries: [{ name: "README.md", path: "README.md", kind: "blob", size: 12 }], commit: SHA },
      marker: "README.md",
      checksBranchPicker: true,
    },
    {
      url: "/r/blob/main/x.rs",
      apiUrl: "/api/v1/repos/r/blob/main/x.rs",
      resp: { ref: "main", path: "x.rs", name: "x.rs", content: "fn fast_boot() {}\n", size: 18, lines: 1, binary: false, too_large: false },
      marker: "fast_boot",
      checksBranchPicker: true,
    },
    {
      url: "/r/commits/main",
      apiUrl: "/api/v1/repos/r/commits/main?limit=50&skip=0",
      resp: { commits: [{ sha: SHA, short_sha: "abc1234", summary: "immediate commit log", author_name: "dev", author_time: NOW - 60 }], has_more: false },
      marker: "immediate commit log",
      checksBranchPicker: true,
    },
    {
      url: `/r/commit/${SHA}`,
      apiUrl: `/api/v1/repos/r/commit/${SHA}`,
      resp: { sha: SHA, summary: "immediate single commit", body: "", author_name: "dev", author_time: NOW - 60, parents: [], diff: "", diff_truncated: false },
      marker: "immediate single commit",
      checksBranchPicker: false,
    },
    {
      url: "/r/compare/main...staging",
      apiUrl: "/api/v1/repos/r/compare/main...staging",
      resp: { ahead_by: 1, behind_by: 0, head_sha: SHA, commits: [{ sha: SHA, short_sha: "abc1234", summary: "immediate compare commit", author_name: "dev", author_time: NOW - 60 }], diff: "", diff_truncated: false },
      marker: "immediate compare commit",
      checksBranchPicker: false,
    },
  ];

  for (const tc of cases) {
    let resolveHealth;
    const sim = await runBundleAt(tc.url, {
      "/api/v1/health": () => new Promise((r) => { resolveHealth = r; }),
      [tc.apiUrl]: tc.resp,
      "/api/v1/repos/r/prs?open=true": [],
      "/api/v1/repos/r/branches": [{ name: "main", default: true }, { name: "staging" }],
    });
    assert.ok(sim.fetched.includes(tc.apiUrl), `${tc.url}: must start ${tc.apiUrl} while /health is pending (fetched: ${sim.fetched.join(", ")})`);
    assert.ok(!sim.fetched.includes("/api/v1/repos"), `${tc.url}: must not fetch /api/v1/repos while /health is pending`);
    assert.ok(!sim.fetched.includes("/api/v1/repos/r/branches"), `${tc.url}: must not race /branches before caps resolve`);
    assert.ok(sim.html.includes(tc.marker), `${tc.url}: renders content immediately before /health resolves`);

    // Once /health confirms browse, primary request is not duplicated and branch picker populates lazily.
    resolveHealth({ features: ["browse"] });
    await sim.flush(60);
    assert.equal(sim.fetched.filter((u) => u === tc.apiUrl).length, 1, `${tc.url}: primary endpoint is not refetched after /health resolves`);
    assert.ok(!sim.fetched.includes("/api/v1/repos"), `${tc.url}: still skips /api/v1/repos once browse is confirmed`);
    if (tc.checksBranchPicker) {
      assert.ok(sim.html.includes("staging"), `${tc.url}: populates branch picker after caps resolve`);
    }
  }

  // Server without browse: 404 before /health stays loading (no raw 404 flash) and transitions to unavailable once caps resolve.
  let resolveNoBrowseHealth;
  const noBrowse = await runBundleAt("/r/tree/main", {
    "/api/v1/health": () => new Promise((r) => { resolveNoBrowseHealth = r; }),
    "/api/v1/repos/r/tree/main": { __status: 404, body: { error: "not found" } },
  });
  assert.ok(noBrowse.fetched.includes("/api/v1/repos/r/tree/main"), "starts tree request while /health is pending");
  assert.ok(!noBrowse.html.includes('role="alert"'), "does not flash raw 404 error before capability detection resolves");
  assert.ok(!noBrowse.fetched.includes("/api/v1/repos"), "must not fetch /api/v1/repos while /health is pending");
  resolveNoBrowseHealth({ features: [] });
  await noBrowse.flush(60);
  assert.ok(noBrowse.html.includes("code not available on this server"), "shows unavailable message once server confirms no browse");
  assert.ok(!noBrowse.fetched.includes("/api/v1/repos"), "still skips /api/v1/repos when browse is absent");

  // Implicit-ref code links still wait for capability detection before requesting default branch metadata.
  for (const implicitUrl of ["/r/tree", "/r/commits"]) {
    const waiting = await runBundleAt(implicitUrl, {
      "/api/v1/health": () => new Promise(() => {}),
    });
    assert.deepEqual(
      waiting.fetched.filter((u) => u.startsWith("/api/")),
      ["/api/v1/health"],
      `${implicitUrl}: waits on /health before resolving default branch`,
    );
  }
});

test("bundle regression: concurrent /repos fallbacks share a single in-flight request", async () => {
  for (const [brLabel, brResp] of [
    ["500", { __status: 500, body: { error: "internal error" } }],
    ["empty", []],
  ]) {
    for (const { startPath, dataUrl, dataResp, marker } of [
      {
        startPath: "/r/tree",
        dataUrl: "/api/v1/repos/r/tree/staging",
        dataResp: { ref: "staging", path: "", entries: [{ name: "SHARED.md", path: "SHARED.md", kind: "blob", size: 10 }], commit: SHA },
        marker: "SHARED.md",
      },
      {
        startPath: "/r/commits",
        dataUrl: "/api/v1/repos/r/commits/staging?limit=50&skip=0",
        dataResp: { commits: [{ sha: SHA, short_sha: "abc1234", summary: "shared fallback commit", author_name: "dev", author_time: NOW - 60 }], has_more: false },
        marker: "shared fallback commit",
      },
    ]) {
      let resolveRepos;
      const sim = await runBundleAt(startPath, {
        "/api/v1/health": {},
        "/api/v1/repos/r/branches": brResp,
        "/api/v1/repos/r/protection": { repo: "r", protected_branches: ["main"], require_checks: [] },
        "/api/v1/repos": () => new Promise((r) => { resolveRepos = r; }),
        [dataUrl]: dataResp,
        "/api/v1/repos/r/stats/staging": { languages: [{ name: "Rust", loc: 10, files: 1 }], prod_loc: 10, test_loc: 0, total_loc: 10 },
      });
      await sim.flush(80);
      const reposBefore = sim.fetched.filter((u) => u === "/api/v1/repos");
      assert.equal(
        reposBefore.length,
        1,
        `${startPath} (${brLabel}): must issue exactly 1 concurrent /api/v1/repos request (fetched: ${sim.fetched.join(", ")})`,
      );
      assert.ok(typeof resolveRepos === "function", `${startPath} (${brLabel}): /api/v1/repos request is in flight`);

      // Resolving the single shared /repos request unblocks both the view and stats capability probing.
      resolveRepos([{ name: "r", default_branch: "staging", branches: ["staging", "main"] }]);
      await sim.flush(80);
      assert.equal(
        sim.fetched.filter((u) => u === "/api/v1/repos").length,
        1,
        `${startPath} (${brLabel}): still only 1 /api/v1/repos request after resolution`,
      );
      assert.ok(sim.fetched.includes(dataUrl), `${startPath} (${brLabel}): loads ${dataUrl} after shared /repos resolves`);
      assert.ok(sim.html.includes(marker), `${startPath} (${brLabel}): renders fallback content`);
      assert.ok(sim.fetched.includes("/api/v1/repos/r/stats/staging"), `${startPath} (${brLabel}): stats probe also receives shared /repos result`);
    }
  }
});

test("bundle regression: loaded direct browse content stays visible when /branches probe hits a network error", async () => {
  const cases = [
    {
      url: "/r/tree/main",
      apiUrl: "/api/v1/repos/r/tree/main",
      resp: { ref: "main", path: "", entries: [{ name: "README.md", path: "README.md", kind: "blob", size: 12 }], commit: SHA },
      marker: "README.md",
    },
    {
      url: "/r/blob/main/x.rs",
      apiUrl: "/api/v1/repos/r/blob/main/x.rs",
      resp: { ref: "main", path: "x.rs", name: "x.rs", content: "fn survives_probe() {}\n", size: 23, lines: 1, binary: false, too_large: false },
      marker: "survives_probe",
    },
    {
      url: "/r/commits/main",
      apiUrl: "/api/v1/repos/r/commits/main?limit=50&skip=0",
      resp: { commits: [{ sha: SHA, short_sha: "abc1234", summary: "survives branch error", author_name: "dev", author_time: NOW - 60 }], has_more: false },
      marker: "survives branch error",
    },
    {
      url: `/r/commit/${SHA}`,
      apiUrl: `/api/v1/repos/r/commit/${SHA}`,
      resp: { sha: SHA, summary: "commit survives branch error", body: "", author_name: "dev", author_time: NOW - 60, parents: [], diff: "", diff_truncated: false },
      marker: "commit survives branch error",
    },
    {
      url: "/r/compare/main...staging",
      apiUrl: "/api/v1/repos/r/compare/main...staging",
      resp: { ahead_by: 1, behind_by: 0, head_sha: SHA, commits: [{ sha: SHA, short_sha: "abc1234", summary: "compare survives branch error", author_name: "dev", author_time: NOW - 60 }], diff: "", diff_truncated: false },
      marker: "compare survives branch error",
    },
  ];

  for (const tc of cases) {
    let resolveHealth;
    const sim = await runBundleAt(tc.url, {
      "/api/v1/health": () => new Promise((r) => { resolveHealth = r; }),
      [tc.apiUrl]: tc.resp,
      "/api/v1/repos/r/prs?open=true": [],
      "/api/v1/repos/r/branches": () => Promise.reject(new TypeError("network error")),
      "/api/v1/repos/r/protection": {},
      "/api/v1/repos": [{ name: "r", default_branch: "main", branches: ["main", "staging"] }],
    });
    assert.ok(sim.html.includes(tc.marker), `${tc.url}: renders content before /health resolves`);
    resolveHealth({});
    await sim.flush(100);
    assert.ok(sim.html.includes(tc.marker), `${tc.url}: content remains visible after /branches probe network error`);
    assert.ok(!sim.html.includes("not available on this server"), `${tc.url}: does not replace valid content with unavailable`);
    assert.ok(sim.html.includes(">code<") && sim.html.includes(">commits<"), `${tc.url}: keeps browse tabs enabled once browse endpoint succeeded`);
  }

  // When /health explicitly omits browse, authoritative feature exclusion wins and does not fetch /repos.
  let resolveListed;
  const listed = await runBundleAt("/r/tree/main", {
    "/api/v1/health": () => new Promise((r) => { resolveListed = r; }),
    "/api/v1/repos/r/tree/main": { ref: "main", path: "", entries: [{ name: "KEEP.md", path: "KEEP.md", kind: "blob", size: 8 }], commit: SHA },
    "/api/v1/repos": [{ name: "r", default_branch: "main", branches: ["main"] }],
  });
  assert.ok(listed.html.includes("KEEP.md"));
  resolveListed({ features: [] });
  await listed.flush(80);
  assert.ok(!listed.html.includes("KEEP.md"), "authoritative health.features: [] hides browse content");
  assert.ok(listed.html.includes("code not available on this server"));
  assert.ok(!listed.fetched.includes("/api/v1/repos"), "must not fetch /api/v1/repos when browse is excluded");
});

test("bundle regression: capability probes reuse stats, protection, and prs responses through the cache", async () => {
  // Cold startup on /r/pulls without health.features probes /stats/main once and reuses it in the language strip.
  const pulls = await runBundleAt("/r/pulls", {
    "/api/v1/health": {},
    "/api/v1/repos/r/prs?open=true": [],
    "/api/v1/repos/r/branches": [{ name: "main", default: true }],
    "/api/v1/repos/r/protection": {},
    "/api/v1/repos/r/stats/main": { languages: [{ name: "Rust", loc: 100, files: 2 }], prod_loc: 80, test_loc: 20, total_loc: 100 },
  });
  await pulls.flush(100);
  assert.equal(
    pulls.fetched.filter((u) => u === "/api/v1/repos/r/stats/main").length,
    1,
    `cold /r/pulls must request /stats/main once (fetched: ${pulls.fetched.join(", ")})`,
  );
  assert.ok(pulls.html.includes('class="strip"') && pulls.html.includes("Rust"), "language strip renders from cached stats probe");

  // Cold startup on /r/settings without health.features probes /protection and /stats/main once each.
  const settings = await runBundleAt("/r/settings", {
    "/api/v1/health": {},
    "/api/v1/repos/r/branches": [{ name: "main", default: true }],
    "/api/v1/repos/r/protection": { protected_branches: ["main"], require_checks: ["ci"], owner_token_set: false },
    "/api/v1/repos/r/stats/main": { languages: [{ name: "Rust", loc: 100, files: 2 }], prod_loc: 80, test_loc: 20, total_loc: 100 },
  });
  await settings.flush(100);
  assert.equal(
    settings.fetched.filter((u) => u === "/api/v1/repos/r/protection").length,
    1,
    `cold /r/settings must request /protection once (fetched: ${settings.fetched.join(", ")})`,
  );
  assert.equal(
    settings.fetched.filter((u) => u === "/api/v1/repos/r/stats/main").length,
    1,
    `cold /r/settings must request /stats/main once (fetched: ${settings.fetched.join(", ")})`,
  );
  assert.ok(settings.html.includes("ci"), "settings view renders cached protection probe");

  // Server without browse or protection reuses /prs?open=true instead of issuing duplicate probes.
  const noBrowse = await runBundleAt("/r/pulls", {
    "/api/v1/health": {},
    "/api/v1/repos/r/prs?open=true": [],
    "/api/v1/repos/r/branches": { __status: 404, body: { error: "not found" } },
    "/api/v1/repos/r/protection": { __status: 404, body: { error: "not found" } },
    "/api/v1/repos": [{ name: "r", default_branch: "main", branches: ["main"] }],
    "/api/v1/repos/r/stats/main": { __status: 404, body: { error: "not found" } },
  });
  await noBrowse.flush(100);
  assert.equal(
    noBrowse.fetched.filter((u) => u === "/api/v1/repos/r/prs?open=true").length,
    1,
    `cold /r/pulls without browse/protection must request /prs?open=true once (fetched: ${noBrowse.fetched.join(", ")})`,
  );
});

test("cache regression: load and seed do not evict themselves at capacity and deduplicate concurrent loads", async () => {
  const cache = createCache({ cap: 1 });
  cache.begin();
  cache.read("current", () => 42);
  cache.end();
  await flush();

  let calls = 0;
  const loader = () => ++calls;
  const results = await Promise.all([cache.load("repos", loader), cache.load("repos", loader)]);
  assert.deepEqual(results, [1, 1], "concurrent loads at capacity resolve to the same value");
  assert.equal(calls, 1, "concurrent loads at capacity issue only a single request");
  assert.ok(cache.keys().includes("repos"), "loaded entry is retained rather than self-evicted");

  // Once waiters finish and a subsequent render ends without touching "repos", LRU eviction reclaims it.
  cache.begin();
  cache.read("current", () => 42);
  cache.end();
  assert.deepEqual(cache.keys(), ["current"], "completed off-screen load entry is evicted on next render end");

  // seed() at capacity also does not immediately evict its own entry.
  cache.seed("seeded", 99);
  assert.equal(cache.peek("seeded"), 99, "seed() retains its newly inserted entry at capacity");

  // Concurrent failing loads at capacity still deduplicate and reject both callers.
  let failCalls = 0;
  const failing = () => {
    failCalls++;
    return Promise.reject(new Error("cap-boom"));
  };
  const settled = await Promise.allSettled([cache.load("broken", failing), cache.load("broken", failing)]);
  assert.equal(failCalls, 1, "concurrent failing loads at capacity issue only one request");
  assert.equal(settled[0].status, "rejected");
  assert.equal(settled[1].status, "rejected");
  assert.match(settled[0].reason.message, /cap-boom/);
  assert.match(settled[1].reason.message, /cap-boom/);
});

test("bundle-ui regression: generated module identifiers never collide with source bindings", async () => {
  const cases = [
    {
      name: "const-m0",
      files: {
        "dep.js": "export const x = 42;",
        "entry.js": 'import { x } from "./dep.js"; const __m0 = 1; globalThis.answer = x + __m0;',
      },
      expected: 43,
    },
    {
      name: "const-m0-and-m0_0",
      files: {
        "dep.js": "export const x = 40;",
        "entry.js": 'import { x } from "./dep.js"; const __m0 = 1, __m0_0 = 2; globalThis.answer = x + __m0 + __m0_0;',
      },
      expected: 43,
    },
    {
      name: "var-function-reexport-m0",
      files: {
        "dep.js": "export const x = 10;",
        "mid.js": 'export { x } from "./dep.js"; const __m0 = 5; export const y = __m0;',
        "entry.js": 'import { x, y } from "./mid.js"; var __m0 = 2; function __m1() { return 3; } globalThis.answer = x + y + __m0 + __m1();',
      },
      expected: 20,
    },
    {
      name: "unicode-escaped-m0-and-shadowed-Object",
      files: {
        "dep.js": "const Object = { freeze() { throw new Error('shadowed'); } }; export const x = 30;",
        "entry.js": 'import { x } from "./dep.js"; const \\u005f\\u005fm0 = 12; globalThis.answer = x + __m0;',
      },
      expected: 42,
    },
  ];

  for (const tc of cases) {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), `anvil-bundle-id-${tc.name}-`));
    try {
      for (const [k, v] of Object.entries(tc.files)) fs.writeFileSync(path.join(dir, k), v);
      const prev = globalThis.answer;
      let nativeAnswer;
      try {
        delete globalThis.answer;
        await import(pathToFileURL(path.join(dir, "entry.js")).href);
        nativeAnswer = globalThis.answer;
      } finally {
        if (prev === undefined) delete globalThis.answer;
        else globalThis.answer = prev;
      }
      const box = {};
      box.globalThis = box;
      vm.runInNewContext(bundle(dir, "entry.js"), box);
      assert.equal(box.answer, nativeAnswer, `${tc.name}: bundled result must match native ESM`);
      assert.equal(box.answer, tc.expected, `${tc.name}: expected value`);
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  }
});

test("bundle regression: pending direct code links survive failed /branches probe in both response orders", async () => {
  const cases = [
    {
      url: "/r/tree/main",
      apiUrl: "/api/v1/repos/r/tree/main",
      resp: { ref: "main", path: "", entries: [{ name: "KEEP.md", path: "KEEP.md", kind: "blob", size: 10 }], commit: SHA },
      marker: "KEEP.md",
    },
    {
      url: "/r/blob/main/x.rs",
      apiUrl: "/api/v1/repos/r/blob/main/x.rs",
      resp: { ref: "main", path: "x.rs", name: "x.rs", content: "fn pending_ok() {}\n", size: 19, lines: 1, binary: false, too_large: false },
      marker: "pending_ok",
    },
    {
      url: "/r/commits/main",
      apiUrl: "/api/v1/repos/r/commits/main?limit=50&skip=0",
      resp: { commits: [{ sha: SHA, short_sha: "abc1234", summary: "pending commit ok", author_name: "dev", author_time: NOW - 60 }], has_more: false },
      marker: "pending commit ok",
    },
    {
      url: `/r/commit/${SHA}`,
      apiUrl: `/api/v1/repos/r/commit/${SHA}`,
      resp: { sha: SHA, summary: "single pending commit", body: "", author_name: "dev", author_time: NOW - 60, parents: [], diff: "", diff_truncated: false },
      marker: "single pending commit",
    },
    {
      url: "/r/compare/main...staging",
      apiUrl: "/api/v1/repos/r/compare/main...staging",
      resp: { ahead_by: 1, behind_by: 0, head_sha: SHA, commits: [{ sha: SHA, short_sha: "abc1234", summary: "pending compare ok", author_name: "dev", author_time: NOW - 60 }], diff: "", diff_truncated: false },
      marker: "pending compare ok",
    },
  ];

  for (const tc of cases) {
    // Order 1: /branches probe fails FIRST while direct browse request is still pending.
    let finishDirect;
    let directSignal;
    const probeFirst = await runBundleAt(tc.url, {
      "/api/v1/health": {},
      "/api/v1/repos/r/branches": () => Promise.reject(new Error("offline")),
      "/api/v1/repos/r/protection": {},
      "/api/v1/repos/r/prs?open=true": [],
      [tc.apiUrl]: ({ signal }) => {
        directSignal = signal;
        return new Promise((resolve, reject) => {
          finishDirect = resolve;
          signal.addEventListener("abort", () => reject(signal.reason));
        });
      },
    });
    await probeFirst.flush(100);
    assert.equal(directSignal.aborted, false, `${tc.url} (probe first): must NOT abort pending direct request`);
    assert.ok(!probeFirst.html.includes("not available on this server"), `${tc.url} (probe first): must NOT show unavailable while direct request is pending`);

    finishDirect(tc.resp);
    await probeFirst.flush(100);
    assert.equal(directSignal.aborted, false, `${tc.url} (probe first): signal remains unaborted after settlement`);
    assert.ok(probeFirst.html.includes(tc.marker), `${tc.url} (probe first): renders content once pending direct request resolves`);
    assert.ok(!probeFirst.html.includes("not available on this server"), `${tc.url} (probe first): does not show unavailable after resolution`);
    assert.ok(probeFirst.html.includes(">code<") && probeFirst.html.includes(">commits<"), `${tc.url} (probe first): re-enables browse tabs after settlement`);

    // Order 2: direct browse request resolves FIRST, then /branches probe fails.
    let failBranches;
    const directFirst = await runBundleAt(tc.url, {
      "/api/v1/health": {},
      "/api/v1/repos/r/branches": () => new Promise((_, reject) => { failBranches = reject; }),
      "/api/v1/repos/r/protection": {},
      "/api/v1/repos/r/prs?open=true": [],
      [tc.apiUrl]: tc.resp,
    });
    await directFirst.flush(60);
    assert.ok(directFirst.html.includes(tc.marker), `${tc.url} (direct first): renders content before /branches settles`);
    failBranches(new Error("offline"));
    await directFirst.flush(100);
    assert.ok(directFirst.html.includes(tc.marker), `${tc.url} (direct first): keeps content visible after /branches fails`);
    assert.ok(!directFirst.html.includes("not available on this server"), `${tc.url} (direct first): does not show unavailable`);
    assert.ok(directFirst.html.includes(">code<") && directFirst.html.includes(">commits<"), `${tc.url} (direct first): keeps browse tabs enabled`);
  }

  // Negative case: server confirms no browse (/branches 404 + /prs 200) -> aborts pending /tree/main and shows unavailable immediately.
  let missingSignal;
  const noBrowse = await runBundleAt("/r/tree/main", {
    "/api/v1/health": {},
    "/api/v1/repos/r/branches": { __status: 404, body: { error: "not found" } },
    "/api/v1/repos/r/protection": { __status: 404, body: { error: "not found" } },
    "/api/v1/repos/r/prs?open=true": [],
    "/api/v1/repos": [{ name: "r", default_branch: "main", branches: ["main"] }],
    "/api/v1/repos/r/stats/main": { __status: 404, body: { error: "not found" } },
    "/api/v1/repos/r/tree/main": ({ signal }) => {
      missingSignal = signal;
      return new Promise((_, reject) => {
        signal.addEventListener("abort", () => reject(signal.reason));
      });
    },
  });
  await noBrowse.flush(100);
  assert.equal(missingSignal.aborted, true, "confirmed browse absence aborts pending /tree/main");
  assert.ok(noBrowse.html.includes("code not available on this server"), "shows unavailable once browse absence is confirmed");

  // Error case: /branches fails offline first, then pending /tree/main settles with 500 -> confirms browse and shows error.
  let finishErr;
  const serverErr = await runBundleAt("/r/tree/main", {
    "/api/v1/health": {},
    "/api/v1/repos/r/branches": () => Promise.reject(new Error("offline")),
    "/api/v1/repos/r/protection": {},
    "/api/v1/repos/r/tree/main": () => new Promise((resolve) => { finishErr = resolve; }),
  });
  await serverErr.flush(100);
  finishErr({ __status: 500, body: { error: "git failed" } });
  await serverErr.flush(100);
  assert.ok(serverErr.html.includes("git failed"), "surfaces non-404 error from settled direct browse request");
  assert.ok(!serverErr.html.includes("code not available on this server"), "500 confirms browse route exists");
});

test("bundle regression: SSE live update during slow stats or protection probe refreshes stale data", async () => {
  // 1) Language strip on /r/pulls: SSE update lands during slow stats probe -> refetches and shows NEW, not OLD.
  let statsCalls = 0;
  let finishStats;
  const stripSim = await runBundleAt("/r/pulls", {
    "/api/v1/health": {},
    "/api/v1/repos/r/prs?open=true": [],
    "/api/v1/repos/r/branches": [{ name: "main", default: true }],
    "/api/v1/repos/r/protection": {},
    "/api/v1/repos/r/stats/main": () =>
      ++statsCalls === 1
        ? new Promise((r) => { finishStats = r; })
        : { languages: [{ name: "NEW", loc: 100, files: 2 }], total_loc: 100 },
  });
  await stripSim.flush(100);
  assert.equal(statsCalls, 1, "initial slow stats probe is in flight");
  await stripSim.emitUpdate();
  finishStats({ languages: [{ name: "OLD", loc: 100, files: 2 }], total_loc: 100 });
  await stripSim.flush(100);
  assert.equal(
    stripSim.fetched.filter((u) => u === "/api/v1/repos/r/stats/main").length,
    2,
    `stats must refetch after SSE update during slow probe (fetched: ${stripSim.fetched.join(", ")})`,
  );
  assert.ok(stripSim.html.includes("NEW"), "language strip displays refreshed NEW stats");
  assert.ok(!stripSim.html.includes("OLD"), "language strip does not retain stale OLD stats");

  // 2) Full stats page /r/stats: same race refreshes stale stats table.
  let pageCalls = 0;
  let finishPageStats;
  const pageSim = await runBundleAt("/r/stats", {
    "/api/v1/health": {},
    "/api/v1/repos/r/branches": [{ name: "main", default: true }],
    "/api/v1/repos/r/protection": {},
    "/api/v1/repos/r/stats/main": () =>
      ++pageCalls === 1
        ? new Promise((r) => { finishPageStats = r; })
        : { languages: [{ name: "FreshLang", loc: 100, files: 2 }], total_loc: 100 },
  });
  await pageSim.flush(100);
  await pageSim.emitUpdate();
  finishPageStats({ languages: [{ name: "StaleLang", loc: 100, files: 2 }], total_loc: 100 });
  await pageSim.flush(100);
  assert.equal(pageSim.fetched.filter((u) => u === "/api/v1/repos/r/stats/main").length, 2, "stats page refetches stale probed stats");
  assert.ok(pageSim.html.includes("FreshLang"), "stats page shows FreshLang");
  assert.ok(!pageSim.html.includes("StaleLang"), "stats page drops StaleLang");

  // 3) Slow protection probe during boot on /r/pulls/1 with an intervening write/tick -> /r/settings refetches fresh protection.
  let protCalls = 0;
  let finishProt;
  const protSim = await runBundleAt("/r/pulls/1", {
    "/api/v1/health": {},
    "/api/v1/repos/r/prs/1": { number: 1, title: "p", body: "", state: "open", head_branch: "feat", base_branch: "main", head_sha: SHA, author: "dev", created_at: NOW - 60, updated_at: NOW },
    "/api/v1/repos/r/prs/1/comments": [],
    "/api/v1/repos/r/issues/1/comments": { id: 9, body: "hi", author: "dev", created_at: NOW },
    [`/api/v1/repos/r/checks/${SHA}`]: [],
    "/api/v1/repos/r/branches": [{ name: "main", default: true }],
    "/api/v1/repos/r/protection": () =>
      ++protCalls === 1
        ? new Promise((r) => { finishProt = r; })
        : { protected_branches: ["main"], require_checks: ["NEW_CHECK"], owner_token_set: false },
    "/api/v1/repos/r/stats/main": { languages: [{ name: "Rust", loc: 10, files: 1 }], total_loc: 10 },
  });
  await protSim.flush(60);
  assert.equal(protCalls, 1, "protection probe is in flight");
  // Trigger a write action (calls cache.tick()) while protection probe is still pending.
  protSim.setDraft("pr:r:1", "comment");
  protSim.clickAct("comment", { repo: "r", n: "1", dk: "pr:r:1" });
  await protSim.flush(60);
  finishProt({ protected_branches: ["main"], require_checks: ["OLD_CHECK"], owner_token_set: false });
  await protSim.flush(100);
  protSim.clickLink("/r/settings");
  await protSim.flush(100);
  assert.equal(protCalls, 2, "protection probe entry was marked stale by cache.tick() and refetched on settings view");
  assert.ok(protSim.html.includes("NEW_CHECK"), "settings displays refreshed NEW_CHECK");
  assert.ok(!protSim.html.includes("OLD_CHECK"), "settings does not retain stale OLD_CHECK");
});

test("cache regression: pending() tracks in-flight reads and load() respects version bumps and cleans failed off-screen entries", async () => {
  const c = createCache();
  assert.equal(c.pending("k"), false, "pending is false for unknown keys");

  let resolveRead;
  c.begin();
  c.read("k", () => new Promise((r) => { resolveRead = r; }));
  c.end();
  assert.equal(c.pending("k"), true, "pending is true while read() is in flight");

  resolveRead("ok");
  await flush();
  assert.equal(c.pending("k"), false, "pending is false once read() settles");

  // Aborting via render end clears pending().
  c.begin();
  c.read("abortme", (signal) => new Promise((_, rej) => signal.addEventListener("abort", () => rej(Object.assign(new Error("aborted"), { name: "AbortError" })))));
  c.end();
  assert.equal(c.pending("abortme"), true);
  c.begin();
  c.end();
  assert.equal(c.pending("abortme"), false, "pending is false after abort");

  // tick() during an in-flight load() marks the resolved entry stale so the next read() and load() refetch.
  let loadCalls = 0;
  let resolveLoad1;
  const loader = () => (++loadCalls === 1 ? new Promise((r) => { resolveLoad1 = r; }) : Promise.resolve(`v${loadCalls}`));
  const p1 = c.load("stats:r:main", loader);
  assert.equal(c.pending("stats:r:main"), true);
  c.tick();
  resolveLoad1("v1-stale");
  assert.equal(await p1, "v1-stale");

  // Subsequent read() refetches because ent.stale is true.
  c.begin();
  const r = c.read("stats:r:main", loader);
  c.end();
  assert.equal(r.loading, true, "read() refetches entry invalidated during load()");
  await flush();
  assert.equal(c.peek("stats:r:main"), "v2");

  // Subsequent load() after another tick() also refetches instead of returning stale data.
  c.tick();
  assert.equal(await c.load("stats:r:main", loader), "v3", "load() revalidates stale cached data");

  // Off-screen load() failure cleans up the entry so a later read() does not flash the stale probe error.
  let fCalls = 0;
  let resolveRecover;
  const flaky = () => (++fCalls === 1 ? Promise.reject(new Error("probe-500")) : new Promise((r) => { resolveRecover = r; }));
  await assert.rejects(() => c.load("probe-err", flaky), /probe-500/);
  assert.ok(!c.keys().includes("probe-err"), "failed off-screen load() entry is removed");
  c.begin();
  const cleanRead = c.read("probe-err", flaky);
  c.end();
  assert.equal(cleanRead.error, null, "later read() starts cleanly without flashing stale probe error");
  assert.equal(cleanRead.loading, true);
  resolveRecover("fresh");
  await flush();
  assert.equal(c.peek("probe-err"), "fresh");
});

test("caps & bundle regression: direct code links keep retrying after transient network failures until absence is confirmed", async () => {
  // Unit check: detect() distinguishes unconfirmed offline/inconclusive probes from confirmed absence.
  const offlineCaps = await detect(
    {
      health: async () => ({}),
      branches: async () => { throw new ApiError(0, "offline"); },
      protection: async () => ({}),
      prs: async () => [],
    },
    [{ name: "r" }],
  );
  assert.equal(offlineCaps.has("browse"), false);
  assert.equal(offlineCaps.absent("browse"), false, "network error must not confirm browse absence");

  const inconclusiveCaps = await detect(
    {
      health: async () => ({}),
      branches: async () => { throw new ApiError(404, "not found"); },
      protection: async () => { throw new ApiError(404, "not found"); },
      prs: async () => { throw new ApiError(404, "not found"); },
    },
    [{ name: "missing" }],
    async () => [],
  );
  assert.equal(inconclusiveCaps.has("browse"), false);
  assert.equal(inconclusiveCaps.absent("browse"), false, "inconclusive 404 probe must not confirm browse absence");

  const confirmedAbsent = await detect(
    {
      health: async () => ({}),
      branches: async () => { throw new ApiError(404, "no route"); },
      protection: async () => ({}),
      prs: async () => [],
    },
    [{ name: "r" }],
  );
  assert.equal(confirmedAbsent.has("browse"), false);
  assert.equal(confirmedAbsent.absent("browse"), true, "404 on /branches with 200 on /prs confirms browse absence");

  const listedAbsent = await detect({ health: async () => ({ features: [] }) }, [{ name: "r" }]);
  assert.equal(listedAbsent.has("browse"), false);
  assert.equal(listedAbsent.absent("browse"), true, "health.features without browse confirms absence");

  // Full bundle check across all direct code link routes: both retry timers and SSE updates recover after transient offline failures.
  const cases = [
    {
      url: "/r/tree/main",
      apiUrl: "/api/v1/repos/r/tree/main",
      resp: { ref: "main", path: "", entries: [{ name: "RECOVERED.md", path: "RECOVERED.md", kind: "blob", size: 12 }], commit: SHA },
      marker: "RECOVERED.md",
    },
    {
      url: "/r/blob/main/x.rs",
      apiUrl: "/api/v1/repos/r/blob/main/x.rs",
      resp: { ref: "main", path: "x.rs", name: "x.rs", content: "fn recovered_blob() {}\n", size: 23, lines: 1, binary: false, too_large: false },
      marker: "recovered_blob",
    },
    {
      url: "/r/commits/main",
      apiUrl: "/api/v1/repos/r/commits/main?limit=50&skip=0",
      resp: { commits: [{ sha: SHA, short_sha: "abc1234", summary: "recovered commit log", author_name: "dev", author_time: NOW - 60 }], has_more: false },
      marker: "recovered commit log",
    },
    {
      url: `/r/commit/${SHA}`,
      apiUrl: `/api/v1/repos/r/commit/${SHA}`,
      resp: { sha: SHA, summary: "recovered single commit", body: "", author_name: "dev", author_time: NOW - 60, parents: [], diff: "", diff_truncated: false },
      marker: "recovered single commit",
    },
    {
      url: "/r/compare/main...staging",
      apiUrl: "/api/v1/repos/r/compare/main...staging",
      resp: { ahead_by: 1, behind_by: 0, head_sha: SHA, commits: [{ sha: SHA, short_sha: "abc1234", summary: "recovered compare", author_name: "dev", author_time: NOW - 60 }], diff: "", diff_truncated: false },
      marker: "recovered compare",
    },
  ];

  const down = () => {
    throw new Error("offline");
  };

  for (const tc of cases) {
    // 1) Recovery via retry timer.
    let offline = true;
    const byTimer = await runBundleAt(tc.url, {
      "/api/v1/health": {},
      "/api/v1/repos/r/branches": () => (offline ? down() : [{ name: "main", default: true }]),
      "/api/v1/repos/r/protection": {},
      "/api/v1/repos": [],
      "/api/v1/repos/r/prs?open=true": [],
      [tc.apiUrl]: () => (offline ? down() : tc.resp),
    });
    await byTimer.flush(100);
    assert.ok(!byTimer.html.includes("not available on this server"), `${tc.url} (timer): must not claim unavailable after transient offline failure`);
    assert.ok(byTimer.html.includes('role="alert"'), `${tc.url} (timer): surfaces transient network error`);

    offline = false;
    await byTimer.runTimers();
    await byTimer.flush(100);
    assert.ok(byTimer.html.includes(tc.marker), `${tc.url} (timer): recovers content when retry timer fires`);
    assert.ok(byTimer.html.includes(">code<") && byTimer.html.includes(">commits<"), `${tc.url} (timer): re-enables browse tabs after recovery`);

    // 2) Recovery via SSE update even if /health also failed transiently.
    offline = true;
    const bySse = await runBundleAt(tc.url, {
      "/api/v1/health": () => (offline ? down() : {}),
      "/api/v1/repos/r/branches": () => (offline ? down() : [{ name: "main", default: true }]),
      "/api/v1/repos/r/protection": () => (offline ? down() : {}),
      "/api/v1/repos": () => (offline ? down() : []),
      "/api/v1/repos/r/prs?open=true": [],
      [tc.apiUrl]: () => (offline ? down() : tc.resp),
    });
    await bySse.flush(100);
    assert.ok(!bySse.html.includes("not available on this server"), `${tc.url} (sse): must not claim unavailable when offline`);

    offline = false;
    await bySse.emitUpdate();
    await bySse.flush(100);
    assert.ok(bySse.html.includes(tc.marker), `${tc.url} (sse): recovers content on SSE update`);
    assert.ok(bySse.html.includes(">code<") && bySse.html.includes(">commits<"), `${tc.url} (sse): re-enables browse tabs after SSE recovery`);
  }
});

test("bundle-ui regression: rejects Unicode-escaped and parenthesized live-binding reassignments while preserving valid Unicode identifiers", async () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "anvil-bundle-unicode-"));
  try {
    const rejected = [
      ["esc-direct.js", String.raw`export function f(){return 1} export function change(){\u0066=()=>2}`],
      ["esc-braced.js", String.raw`export function f(){return 1} export function change(){\u{66}=()=>2}`],
      ["esc-braced-pad.js", String.raw`export function f(){return 1} export function change(){\u{000066}=()=>2}`],
      ["esc-mid.js", String.raw`export function foo(){return 1} export function change(){f\u006fo=()=>2}`],
      ["esc-decl.js", String.raw`export function \u0066(){return 1} export function change(){f=()=>2}`],
      ["esc-class.js", String.raw`export class C{} export function change(){\u0043=class{}}`],
      ["esc-nonascii.js", String.raw`export function café(){return 1} export function change(){caf\u00e9=()=>2}`],
      ["esc-paren.js", String.raw`export function f(){return 1} export function change(){(\u0066)=()=>2}`],
      ["esc-arr.js", String.raw`export function f(){return 1} export function change(){[\u0066]=[()=>2]}`],
      ["esc-obj-short.js", String.raw`export function f(){return 1} export function change(){({\u0066}={f:()=>2})}`],
      ["esc-obj-val.js", String.raw`export function f(){return 1} export function change(){({a:\u0066}={a:()=>2})}`],
      ["esc-for-of.js", String.raw`export function f(){return 1} export function change(){for(\u0066 of [()=>2]){}}`],
      ["esc-for-in.js", String.raw`export function f(){return 1} export function change(){for(\u0066 in {a:1}){}}`],
      ["esc-update-pre.js", String.raw`export function f(){return 1} export function change(){++\u0066}`],
      ["esc-update-post.js", String.raw`export function f(){return 1} export function change(){\u0066++}`],
      ["esc-eval-start.js", String.raw`export function f(){return 1} export function change(){\u0065val("f=()=>2")}`],
      ["esc-eval-mid.js", String.raw`export function f(){return 1} export function change(){ev\u0061l("f=()=>2")}`],
      ["paren-eval.js", String.raw`export function f(){return 1} export function change(){(eval)("f=()=>2")}`],
      ["paren-esc-eval.js", String.raw`export function f(){return 1} export function change(){((\u0065val))("f=()=>2")}`],
      ["for-of-named-of.js", String.raw`export function of(){return 1} export function change(){for(of of [()=>2]){}}`],
      ["for-of-esc-of.js", String.raw`export function of(){return 1} export function change(){for(\u006ff of [()=>2]){}}`],
    ];
    for (const [name, code] of rejected) {
      fs.writeFileSync(path.join(dir, name), code);
      assert.throws(() => bundle(dir, name), /reassigning exported|direct eval/, `${name} must be rejected`);
    }

    // Valid Unicode and Unicode-escaped identifiers without reassignment keep exact native ESM parity.
    fs.writeFileSync(
      path.join(dir, "ok-mod.js"),
      [
        String.raw`export function \u0066() { return 10; }`,
        String.raw`export function café() { return 20; }`,
        String.raw`export const \u0061 = 5, π = 7;`,
        String.raw`export function safeShadow() { const \u0066 = 1; const obj = {}; obj.\u0066 = 2; class H { \u0066 = 3; } return \u0066 + obj.f + new H().f; }`,
      ].join("\n"),
    );
    fs.writeFileSync(
      path.join(dir, "ok-entry.js"),
      String.raw`import { \u0066, caf\u00e9 as c, a, π, safeShadow } from "./ok-mod.js"; globalThis.unicodeOut = [\u0066(), c(), a, π, safeShadow()];`,
    );

    const prev = globalThis.unicodeOut;
    let nativeOut;
    try {
      delete globalThis.unicodeOut;
      await import(pathToFileURL(path.join(dir, "ok-entry.js")).href);
      nativeOut = globalThis.unicodeOut;
    } finally {
      if (prev === undefined) delete globalThis.unicodeOut;
      else globalThis.unicodeOut = prev;
    }
    const box = { globalThis: {} };
    vm.runInNewContext(bundle(dir, "ok-entry.js"), box);
    assert.deepEqual(Array.from(box.globalThis.unicodeOut), nativeOut);
    assert.deepEqual(nativeOut, [10, 20, 5, 7, 6]);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test("cache & bundle regression: mirror push awaits fresh metadata after SSE invalidation or refuses stale branch", async () => {
  // 1) Cache unit checks: failed revalidation on stale entry rejects instead of returning stale data;
  //    load(..., { fresh: true }) keeps awaiting across mid-flight invalidations.
  const c = createCache();
  let calls = 0;
  let resolveMid;
  let resolveFresh;
  const loader = () => {
    calls++;
    if (calls === 1) return Promise.resolve("old");
    if (calls === 2) return Promise.reject(new Error("refresh-503"));
    if (calls === 3) return new Promise((r) => { resolveMid = r; });
    return new Promise((r) => { resolveFresh = r; });
  };
  c.begin();
  c.read("branches:r", loader);
  c.end();
  await flush();
  assert.equal(c.peek("branches:r"), "old");

  // Tick triggers on-screen refresh #2 which fails (ent.has remains true, ent.error is set).
  c.tick();
  await flush();
  assert.equal(c.peek("branches:r"), "old", "view keeps stale-while-revalidate data");

  // load({ fresh: true }) must NOT return stale "old" while ent.error is set; it starts refresh #3.
  const pFresh = c.load("branches:r", loader, { fresh: true });
  assert.equal(calls, 3, "load re-fetches instead of returning stale data after failed refresh");
  // Invalidate again while refresh #3 is in flight, then settle #3 with "mid" and #4 with "new".
  c.tick();
  resolveMid("mid");
  await flush();
  assert.equal(calls, 4, "fresh load continues awaiting after mid-flight invalidation");
  resolveFresh("new");
  assert.equal(await pFresh, "new", "fresh load resolves only once non-stale data arrives");

  // 2) Bundle repro (browse enabled): SSE invalidates /branches -> blank mirror push waits for refresh and pushes "new".
  let finishBranches;
  let brCalls = 0;
  const s = await runBundleAt("/r/settings", {
    "/api/v1/health": { features: ["browse"] },
    "/api/v1/repos/r/branches": () => (++brCalls === 1 ? [{ name: "old", default: true }] : new Promise((r) => { finishBranches = r; })),
    "/api/v1/repos/r/mirror": { sha: SHA },
  });
  s.setDraft("mirror:r:url", "git@host:r.git");
  s.setDraft("mirror:r:branch", "");
  await s.emitUpdate();
  assert.equal(typeof finishBranches, "function", "SSE update started pending /branches refresh");
  s.clickAct("mirror-push", { repo: "r" });
  await s.flush();
  assert.equal(s.requests.filter((x) => x.method === "POST").length, 0, "must NOT push stale 'old' while refresh is pending");
  finishBranches([{ name: "new", default: true }]);
  await s.flush();
  const posts = s.requests.filter((x) => x.method === "POST");
  assert.equal(posts.length, 1, "pushes once fresh /branches resolves");
  assert.equal(posts[0].body.branch, "new", "pushes fresh default branch 'new', never stale 'old'");

  // 3) Bundle repro (refresh fails & /repos fails): must refuse push instead of falling back to stale "old".
  let failRefresh;
  let brFailCalls = 0;
  const failed = await runBundleAt("/r/settings", {
    "/api/v1/health": { features: ["browse"] },
    "/api/v1/repos/r/branches": () =>
      ++brFailCalls === 1
        ? [{ name: "old", default: true }]
        : new Promise((_, rej) => { failRefresh = rej; }),
    "/api/v1/repos": { __status: 503, body: { error: "unavailable" } },
    "/api/v1/repos/r/mirror": { sha: SHA },
  });
  failed.setDraft("mirror:r:url", "git@host:r.git");
  failed.setDraft("mirror:r:branch", "");
  await failed.emitUpdate();
  failed.clickAct("mirror-push", { repo: "r" });
  await failed.flush();
  assert.equal(failed.requests.filter((x) => x.method === "POST").length, 0, "waits for pending refresh");
  failRefresh(new Error("offline"));
  await failed.flush(60);
  assert.equal(failed.requests.filter((x) => x.method === "POST").length, 0, "must refuse push instead of using stale 'old'");
  assert.match(failed.html, /role="alert">branch is required</, "surfaces branch-required error when fresh metadata fails");

  // 4) Bundle repro (cached /repos path: / -> /r/settings): SSE invalidates /repos -> awaits fresh /repos and pushes "new".
  let repoCalls = 0;
  let finishRepos;
  const viaRepos = await runBundleAt("/", {
    "/api/v1/health": { features: [] },
    "/api/v1/repos": () =>
      ++repoCalls === 1
        ? [{ name: "r", default_branch: "old", branches: ["old"] }]
        : new Promise((r) => { finishRepos = r; }),
    "/api/v1/events?limit=200": [],
    "/api/v1/repos/r/mirror": { sha: SHA },
  });
  viaRepos.clickLink("/r/settings");
  await viaRepos.flush();
  viaRepos.setDraft("mirror:r:url", "git@host:r.git");
  viaRepos.setDraft("mirror:r:branch", "");
  await viaRepos.emitUpdate();
  assert.equal(typeof finishRepos, "function", "SSE update started pending /repos refresh");
  viaRepos.clickAct("mirror-push", { repo: "r" });
  await viaRepos.flush();
  assert.equal(viaRepos.requests.filter((x) => x.method === "POST").length, 0, "must NOT push stale /repos default 'old'");
  finishRepos([{ name: "r", default_branch: "new", branches: ["new"] }]);
  await viaRepos.flush();
  const repoPosts = viaRepos.requests.filter((x) => x.method === "POST");
  assert.equal(repoPosts.length, 1, "pushes once fresh /repos resolves");
  assert.equal(repoPosts[0].body.branch, "new", "pushes fresh /repos default branch 'new'");
});

test("bundle regression: authoritative health.features: [] hides direct browse routes without fetching /repos", async () => {
  const cases = [
    {
      url: "/r/tree/main",
      apiUrl: "/api/v1/repos/r/tree/main",
      resp: { entries: [{ kind: "blob", name: "visible", path: "visible" }], ref: "main", path: "", commit: SHA },
      marker: "visible",
      unavail: "code not available on this server",
    },
    {
      url: "/r/blob/main/x.rs",
      apiUrl: "/api/v1/repos/r/blob/main/x.rs",
      resp: { ref: "main", path: "x.rs", name: "x.rs", content: "fn secret_blob() {}\n", size: 20, lines: 1, binary: false, too_large: false },
      marker: "secret_blob",
      unavail: "code not available on this server",
    },
    {
      url: "/r/commits/main",
      apiUrl: "/api/v1/repos/r/commits/main?limit=50&skip=0",
      resp: { commits: [{ sha: SHA, short_sha: "abc1234", summary: "visible commit", author_name: "dev", author_time: NOW - 60 }], has_more: false },
      marker: "visible commit",
      unavail: "commits not available on this server",
    },
    {
      url: `/r/commit/${SHA}`,
      apiUrl: `/api/v1/repos/r/commit/${SHA}`,
      resp: { sha: SHA, summary: "visible single commit", body: "", author_name: "dev", author_time: NOW - 60, parents: [], diff: "", diff_truncated: false },
      marker: "visible single commit",
      unavail: "commits not available on this server",
    },
    {
      url: "/r/compare/main...staging",
      apiUrl: "/api/v1/repos/r/compare/main...staging",
      resp: { ahead_by: 1, behind_by: 0, head_sha: SHA, commits: [{ sha: SHA, short_sha: "abc1234", summary: "visible compare", author_name: "dev", author_time: NOW - 60 }], diff: "", diff_truncated: false },
      marker: "visible compare",
      unavail: "compare not available on this server",
    },
  ];

  for (const tc of cases) {
    // 1) Direct route resolves alongside /health: { features: [] } -> hides content, shows unavailable, never fetches /repos.
    const sim = await runBundleAt(tc.url, {
      "/api/v1/health": { features: [] },
      [tc.apiUrl]: tc.resp,
      "/api/v1/repos/r/prs?open=true": [],
      "/api/v1/repos": [{ name: "r", default_branch: "main", branches: ["main"] }],
    });
    await sim.flush(100);
    assert.ok(!sim.html.includes(tc.marker), `${tc.url}: must not display browse content when health.features omits browse`);
    assert.ok(sim.html.includes(tc.unavail), `${tc.url}: shows "${tc.unavail}"`);
    assert.ok(!sim.fetched.includes("/api/v1/repos"), `${tc.url}: must not fetch /api/v1/repos (fetched: ${sim.fetched.join(", ")})`);

    // 2) /health: { features: [] } resolves while direct route is still pending -> aborts pending request and shows unavailable.
    let directSignal;
    const pendingSim = await runBundleAt(tc.url, {
      "/api/v1/health": { features: [] },
      "/api/v1/repos/r/prs?open=true": [],
      "/api/v1/repos": [{ name: "r", default_branch: "main", branches: ["main"] }],
      [tc.apiUrl]: ({ signal }) => {
        directSignal = signal;
        return new Promise((_, reject) => {
          signal.addEventListener("abort", () => reject(signal.reason));
        });
      },
    });
    await pendingSim.flush(100);
    assert.equal(directSignal.aborted, true, `${tc.url}: aborts pending direct request when health.features omits browse`);
    assert.ok(pendingSim.html.includes(tc.unavail), `${tc.url}: shows "${tc.unavail}" when direct request was pending`);
    assert.ok(!pendingSim.fetched.includes("/api/v1/repos"), `${tc.url}: must not fetch /api/v1/repos while aborting pending request`);
  }
});

test("bundle regression: untouched prefilled mirror branch awaits fresh default while explicit user drafts submit directly", async () => {
  // 1) Browse enabled: untouched prefilled branch "old" awaits pending /branches refresh instead of pushing stale "old".
  let brCalls = 0;
  let finishBranches;
  const untouched = await runBundleAt("/r/settings", {
    "/api/v1/health": { features: ["browse"] },
    "/api/v1/repos/r/branches": () =>
      ++brCalls === 1 ? [{ name: "old", default: true }] : new Promise((r) => { finishBranches = r; }),
    "/api/v1/repos/r/mirror": { sha: SHA },
  });
  assert.match(untouched.html, /data-draft="mirror:r:branch"[^>]*value="old"/, "branch input prefills cached default");
  untouched.setDraft("mirror:r:url", "git@host:r.git");
  // Leave mirror:r:branch untouched (do NOT clear it).
  await untouched.emitUpdate();
  assert.equal(brCalls, 2, "SSE update started pending /branches refresh");
  untouched.clickAct("mirror-push", { repo: "r" });
  await untouched.flush();
  assert.equal(untouched.requests.filter((x) => x.method === "POST").length, 0, "untouched prefilled field must NOT push stale 'old'");
  finishBranches([{ name: "new", default: true }]);
  await untouched.flush();
  const untouchedPosts = untouched.requests.filter((x) => x.method === "POST");
  assert.equal(untouchedPosts.length, 1, "pushes once refreshed /branches resolves");
  assert.equal(untouchedPosts[0].body.branch, "new", "pushes refreshed default 'new'");

  // 2) Untouched prefilled branch always revalidates /branches fresh before pushing (never trusts idle cache).
  let freshCalls = 0;
  let currentDefault = "old";
  const freshSim = await runBundleAt("/r/settings", {
    "/api/v1/health": { features: ["browse"] },
    "/api/v1/repos/r/branches": () => (++freshCalls, [{ name: currentDefault, default: true }]),
    "/api/v1/repos/r/mirror": { sha: SHA },
  });
  currentDefault = "main";
  freshSim.setDraft("mirror:r:url", "git@host:r.git");
  freshSim.clickAct("mirror-push", { repo: "r" });
  await freshSim.flush();
  assert.equal(freshCalls, 2, "untouched field revalidates /branches fresh before pushing");
  assert.equal(freshSim.requests.find((x) => x.method === "POST")?.body.branch, "main");

  // 3) Untouched prefilled branch with a debounced (unfired) SSE before click flushes tickTimer and awaits fresh metadata.
  let debCalls = 0;
  let finishDeb;
  const preDebounced = await runBundleAt("/r/settings", {
    "/api/v1/health": { features: ["browse"] },
    "/api/v1/repos/r/branches": () =>
      ++debCalls === 1 ? [{ name: "old", default: true }] : new Promise((r) => { finishDeb = r; }),
    "/api/v1/repos/r/mirror": { sha: SHA },
  });
  preDebounced.setDraft("mirror:r:url", "git@host:r.git");
  preDebounced.emitTick(); // Debounce timer not fired yet.
  preDebounced.clickAct("mirror-push", { repo: "r" });
  await preDebounced.flush();
  assert.equal(debCalls, 2, "flushed pending debounced tick and started refresh #2");
  assert.equal(preDebounced.requests.filter((x) => x.method === "POST").length, 0, "does not push stale 'old' before refresh #2 resolves");
  finishDeb([{ name: "new", default: true }]);
  await preDebounced.flush();
  assert.equal(preDebounced.requests.find((x) => x.method === "POST")?.body.branch, "new");

  // 4) Untouched prefilled branch when refresh and /repos both fail refuses push instead of using stale "old".
  let failCalls = 0;
  let failRefresh;
  const failedUntouched = await runBundleAt("/r/settings", {
    "/api/v1/health": { features: ["browse"] },
    "/api/v1/repos/r/branches": () =>
      ++failCalls === 1 ? [{ name: "old", default: true }] : new Promise((_, rej) => { failRefresh = rej; }),
    "/api/v1/repos": { __status: 503, body: { error: "unavailable" } },
    "/api/v1/repos/r/mirror": { sha: SHA },
  });
  failedUntouched.setDraft("mirror:r:url", "git@host:r.git");
  await failedUntouched.emitUpdate();
  failedUntouched.clickAct("mirror-push", { repo: "r" });
  await failedUntouched.flush();
  failRefresh(new Error("offline"));
  await failedUntouched.flush(60);
  assert.equal(failedUntouched.requests.filter((x) => x.method === "POST").length, 0, "refuses push instead of sending stale prefilled 'old'");
  assert.match(failedUntouched.html, /role="alert">branch is required</);

  // 5) Cached /repos path (/ -> /r/settings): untouched prefilled branch awaits fresh /repos.
  let repoCalls = 0;
  let finishRepos;
  const viaRepos = await runBundleAt("/", {
    "/api/v1/health": { features: [] },
    "/api/v1/repos": () =>
      ++repoCalls === 1
        ? [{ name: "r", default_branch: "old", branches: ["old"] }]
        : new Promise((r) => { finishRepos = r; }),
    "/api/v1/events?limit=200": [],
    "/api/v1/repos/r/mirror": { sha: SHA },
  });
  viaRepos.clickLink("/r/settings");
  await viaRepos.flush();
  viaRepos.setDraft("mirror:r:url", "git@host:r.git");
  await viaRepos.emitUpdate();
  viaRepos.clickAct("mirror-push", { repo: "r" });
  await viaRepos.flush();
  assert.equal(viaRepos.requests.filter((x) => x.method === "POST").length, 0, "untouched /repos prefill must NOT push stale 'old'");
  finishRepos([{ name: "r", default_branch: "new", branches: ["new"] }]);
  await viaRepos.flush();
  assert.equal(viaRepos.requests.find((x) => x.method === "POST")?.body.branch, "new");

  // 6) Explicit user-entered draft (even matching "old") is honored immediately without waiting for pending refresh.
  for (const explicitBranch of ["release", "old"]) {
    let expCalls = 0;
    const explicit = await runBundleAt("/r/settings", {
      "/api/v1/health": { features: ["browse"] },
      "/api/v1/repos/r/branches": () => (++expCalls === 1 ? [{ name: "old", default: true }] : new Promise(() => {})),
      "/api/v1/repos/r/mirror": { sha: SHA },
    });
    explicit.setDraft("mirror:r:url", "git@host:r.git");
    explicit.setDraft("mirror:r:branch", explicitBranch);
    await explicit.emitUpdate();
    explicit.clickAct("mirror-push", { repo: "r" });
    await explicit.flush();
    const expPosts = explicit.requests.filter((x) => x.method === "POST");
    assert.equal(expPosts.length, 1, `explicit draft '${explicitBranch}' pushes immediately`);
    assert.equal(expPosts[0].body.branch, explicitBranch);
  }
});

test("bundle regression: debounced SSE update arriving mid-wait forces mirror push to re-fetch before submitting", async () => {
  // 1) Browse path (/branches): test both untouched prefilled field and explicitly cleared field.
  for (const clear of [false, true]) {
    let calls = 0;
    let finish;
    const sim = await runBundleAt("/r/settings", {
      "/api/v1/health": { features: ["browse"] },
      "/api/v1/repos/r/branches": () =>
        ++calls === 1 ? [{ name: "old", default: true }] : new Promise((r) => { finish = r; }),
      "/api/v1/repos/r/mirror": { sha: SHA },
    });
    sim.setDraft("mirror:r:url", "git@host:r.git");
    if (clear) sim.setDraft("mirror:r:branch", "");
    await sim.emitUpdate();
    assert.equal(calls, 2, `clear=${clear}: initial SSE started refresh #2`);

    sim.clickAct("mirror-push", { repo: "r" });
    await sim.flush();
    assert.equal(sim.requests.filter((x) => x.method === "POST").length, 0, `clear=${clear}: waits while refresh #2 is pending`);

    // A second SSE event arrives during the wait and remains debounced (timer not fired yet).
    sim.emitTick();
    finish([{ name: "mid", default: true }]);
    await sim.flush();
    assert.equal(calls, 3, `clear=${clear}: debounced mid-wait SSE triggers refresh #3`);
    assert.equal(sim.requests.filter((x) => x.method === "POST").length, 0, `clear=${clear}: must NOT push outdated 'mid'`);

    // A third debounced SSE during refresh #3 keeps waiting until a clean response settles.
    sim.emitTick();
    finish([{ name: "mid2", default: true }]);
    await sim.flush();
    assert.equal(calls, 4, `clear=${clear}: repeated debounced mid-wait SSE triggers refresh #4`);
    assert.equal(sim.requests.filter((x) => x.method === "POST").length, 0, `clear=${clear}: must NOT push outdated 'mid2'`);

    finish([{ name: "new", default: true }]);
    await sim.flush();
    const posts = sim.requests.filter((x) => x.method === "POST");
    assert.equal(posts.length, 1, `clear=${clear}: pushes once final fresh response settles with no pending SSE`);
    assert.equal(posts[0].body.branch, "new", `clear=${clear}: pushes final fresh branch 'new'`);
  }

  // 2) Cached /repos path (/ -> /r/settings): debounced SSE during /repos refresh prevents pushing outdated "mid".
  for (const clear of [false, true]) {
    let calls = 0;
    let finish;
    const sim = await runBundleAt("/", {
      "/api/v1/health": { features: [] },
      "/api/v1/repos": () =>
        ++calls === 1
          ? [{ name: "r", default_branch: "old", branches: ["old"] }]
          : new Promise((r) => { finish = r; }),
      "/api/v1/events?limit=200": [],
      "/api/v1/repos/r/mirror": { sha: SHA },
    });
    sim.clickLink("/r/settings");
    await sim.flush();
    sim.setDraft("mirror:r:url", "git@host:r.git");
    if (clear) sim.setDraft("mirror:r:branch", "");
    await sim.emitUpdate();
    assert.equal(calls, 2, `/repos clear=${clear}: initial SSE started refresh #2`);

    sim.clickAct("mirror-push", { repo: "r" });
    await sim.flush();
    assert.equal(sim.requests.filter((x) => x.method === "POST").length, 0);

    sim.emitTick();
    finish([{ name: "r", default_branch: "mid", branches: ["mid"] }]);
    await sim.flush();
    assert.equal(calls, 3, `/repos clear=${clear}: debounced mid-wait SSE triggers /repos refresh #3`);
    assert.equal(sim.requests.filter((x) => x.method === "POST").length, 0, `/repos clear=${clear}: must NOT push outdated 'mid'`);

    finish([{ name: "r", default_branch: "new", branches: ["new"] }]);
    await sim.flush();
    const posts = sim.requests.filter((x) => x.method === "POST");
    assert.equal(posts.length, 1);
    assert.equal(posts[0].body.branch, "new");
  }

  // 3) Debounced SSE during refresh #2 where refresh #3 and /repos fail -> refuses push instead of pushing outdated "mid".
  let failCalls = 0;
  let finishMid;
  let failNext;
  const failAfterMid = await runBundleAt("/r/settings", {
    "/api/v1/health": { features: ["browse"] },
    "/api/v1/repos/r/branches": () => {
      failCalls++;
      if (failCalls === 1) return [{ name: "old", default: true }];
      if (failCalls === 2) return new Promise((r) => { finishMid = r; });
      return new Promise((_, rej) => { failNext = rej; });
    },
    "/api/v1/repos": { __status: 503, body: { error: "unavailable" } },
    "/api/v1/repos/r/mirror": { sha: SHA },
  });
  failAfterMid.setDraft("mirror:r:url", "git@host:r.git");
  await failAfterMid.emitUpdate();
  failAfterMid.clickAct("mirror-push", { repo: "r" });
  await failAfterMid.flush();
  failAfterMid.emitTick();
  finishMid([{ name: "mid", default: true }]);
  await failAfterMid.flush();
  assert.equal(failCalls, 3, "started refresh #3 after debounced mid-wait SSE");
  assert.equal(failAfterMid.requests.filter((x) => x.method === "POST").length, 0, "did not push outdated 'mid'");
  failNext(new Error("offline"));
  await failAfterMid.flush(60);
  assert.equal(failAfterMid.requests.filter((x) => x.method === "POST").length, 0, "refuses push when post-SSE refresh fails");
  assert.match(failAfterMid.html, /role="alert">branch is required</);
});

test("cache & bundle regression: abandoning settings cancels mirror branch resolution and SSE revalidation is bounded", async () => {
  // 1) Cache unit checks: load() honors AbortSignal and bounds { fresh: true } retries on continuous ticks.
  const c = createCache();
  let abortedSignal;
  const ctrl = new AbortController();
  const abortedLoad = c.load(
    "branches:r",
    (sig) => {
      abortedSignal = sig;
      return new Promise((_, rej) => sig.addEventListener("abort", () => rej(sig.reason)));
    },
    { fresh: true, signal: ctrl.signal },
  );
  ctrl.abort();
  await assert.rejects(abortedLoad, (err) => err?.name === "AbortError");
  assert.equal(abortedSignal.aborted, true, "aborting the only waiter aborts the underlying off-screen fetch");

  let freshCalls = 0;
  let resolveFresh;
  const bounded = c.load(
    "branches:busy",
    () => {
      freshCalls++;
      return new Promise((r) => { resolveFresh = r; });
    },
    { fresh: true, maxFresh: 3 },
  );
  const boundedCheck = assert.rejects(bounded, (err) => err?.code === "STALE");
  for (let i = 0; i < 6; i++) {
    c.tick();
    resolveFresh([{ name: "main", default: true }]);
    await flush();
  }
  await boundedCheck;
  assert.equal(freshCalls, 3, "cache.load({ fresh: true, maxFresh: 3 }) stops after 3 attempts instead of recursing forever");

  // 2) Bundle: navigating away while /branches resolution is pending aborts fetch and never sends POST /mirror.
  let navCalls = 0;
  let navPending;
  let navSignal;
  const nav = await runBundleAt("/r/settings", {
    "/api/v1/health": { features: ["browse"] },
    "/api/v1/repos/r/branches": ({ signal }) => {
      navCalls++;
      if (navCalls === 1) return [{ name: "main", default: true }];
      navSignal = signal;
      return new Promise((r) => { navPending = r; });
    },
    "/api/v1/repos/r/issues?open=true": [],
    "/api/v1/repos/r/mirror": { sha: SHA },
  });
  nav.setDraft("mirror:r:url", "git@host:r.git");
  nav.emitTick();
  nav.clickAct("mirror-push", { repo: "r" });
  await nav.flush();
  assert.equal(navCalls, 2);
  assert.equal(nav.requests.filter((x) => x.method === "POST").length, 0);

  nav.emitTick();
  nav.clickLink("/r/issues");
  await nav.flush();
  assert.equal(nav.location.pathname, "/r/issues");
  assert.equal(navSignal.aborted, true, "leaving /r/settings aborts pending /branches resolution");
  // Even if the abandoned response resolves late after navigation, no retry or mirror POST may execute.
  navPending([{ name: "other", default: true }]);
  await nav.flush(100);
  assert.equal(navCalls, 2, "does not retry /branches after leaving /r/settings");
  assert.equal(nav.requests.filter((x) => x.method === "POST").length, 0, "never sends POST /mirror after navigating away");

  // 3) Bundle: navigating away while /repos resolution is pending (no browse) also cancels mirror push.
  let repoNavCalls = 0;
  let repoNavPending;
  const repoNav = await runBundleAt("/", {
    "/api/v1/health": { features: [] },
    "/api/v1/repos": () =>
      ++repoNavCalls === 1
        ? [{ name: "r", default_branch: "main", branches: ["main"] }]
        : new Promise((r) => { repoNavPending = r; }),
    "/api/v1/events?limit=200": [],
    "/api/v1/repos/r/issues?open=true": [],
    "/api/v1/repos/r/mirror": { sha: SHA },
  });
  repoNav.clickLink("/r/settings");
  await repoNav.flush();
  repoNav.setDraft("mirror:r:url", "git@host:r.git");
  repoNav.emitTick();
  repoNav.clickAct("mirror-push", { repo: "r" });
  await repoNav.flush();
  assert.equal(repoNavCalls, 2);
  repoNav.clickLink("/r/issues");
  await repoNav.flush();
  repoNavPending([{ name: "r", default_branch: "other", branches: ["other"] }]);
  await repoNav.flush(100);
  assert.equal(repoNav.requests.filter((x) => x.method === "POST").length, 0, "never sends POST /mirror after navigating away on /repos path");

  // 4) Bundle: navigating to cap-gated /r while /health is still pending also cancels pending mirror resolution.
  let capHealth;
  let capBrCalls = 0;
  let capPending;
  const capNav = await runBundleAt("/r/settings", {
    "/api/v1/health": () => new Promise((r) => { capHealth = r; }),
    "/api/v1/repos/r/branches": () =>
      ++capBrCalls === 1 ? [{ name: "main", default: true }] : new Promise((r) => { capPending = r; }),
    "/api/v1/repos": () => new Promise((r) => { capPending = r; }),
    "/api/v1/repos/r/mirror": { sha: SHA },
  });
  capNav.setDraft("mirror:r:url", "git@host:r.git");
  capNav.clickAct("mirror-push", { repo: "r" });
  await capNav.flush();
  capNav.clickLink("/r");
  await capNav.flush();
  capPending?.([{ name: "r", default_branch: "other", branches: ["other"] }]);
  capHealth({ features: [] });
  await capNav.flush(100);
  assert.equal(capNav.requests.filter((x) => x.method === "POST").length, 0, "entering waitingCaps cancels pending mirror push");

  // 5) Bundle: continuous SSE updates during resolution stop at bounded retries and never push after navigation.
  let floodPending;
  let floodCalls = 0;
  const flood = await runBundleAt("/r/settings", {
    "/api/v1/health": { features: ["browse"] },
    "/api/v1/repos/r/branches": () =>
      ++floodCalls === 1 ? [{ name: "main", default: true }] : new Promise((r) => { floodPending = r; }),
    "/api/v1/repos/r/issues?open=true": [],
    "/api/v1/repos/r/mirror": { sha: SHA },
  });
  flood.setDraft("mirror:r:url", "git@host:r.git");
  flood.emitTick();
  flood.clickAct("mirror-push", { repo: "r" });
  await flood.flush();
  for (let i = 0; i < 20; i++) {
    flood.emitTick();
    floodPending([{ name: "main", default: true }]);
    await flood.flush(100);
  }
  assert.equal(floodCalls, 6, `retries must stop at bounded limit (got ${floodCalls} calls instead of unbounded 22)`);
  assert.equal(flood.requests.filter((x) => x.method === "POST").length, 0, "no mirror POST during SSE flood");
  assert.match(flood.html, /role="alert">default branch kept changing; retry or enter branch</, "surfaces retry-limit error and clears busy state");
  flood.clickLink("/r/issues");
  floodPending([{ name: "other", default: true }]);
  await flood.flush(100);
  assert.equal(flood.location.pathname, "/r/issues");
  assert.equal(flood.requests.filter((x) => x.method === "POST").length, 0, "no mirror POST after navigating away");
});

test("bundle regression: confirmed browse absence hides browse regardless of direct error response order", async () => {
  const cases = [
    { url: "/r/tree/main", apiUrl: "/api/v1/repos/r/tree/main", unavail: "code not available on this server" },
    { url: "/r/blob/main/x.rs", apiUrl: "/api/v1/repos/r/blob/main/x.rs", unavail: "code not available on this server" },
    { url: "/r/commits/main", apiUrl: "/api/v1/repos/r/commits/main?limit=50&skip=0", unavail: "commits not available on this server" },
    { url: `/r/commit/${SHA}`, apiUrl: `/api/v1/repos/r/commit/${SHA}`, unavail: "commits not available on this server" },
    { url: "/r/compare/main...staging", apiUrl: "/api/v1/repos/r/compare/main...staging", unavail: "compare not available on this server" },
  ];

  for (const tc of cases) {
    // Order 1: direct browse endpoint returns HTTP 502 BEFORE /branches 404 + /prs 200 finishes.
    let resolveBranches;
    let resolvePrs;
    const errorFirst = await runBundleAt(tc.url, {
      "/api/v1/health": {},
      "/api/v1/repos/r/branches": () => new Promise((r) => { resolveBranches = r; }),
      "/api/v1/repos/r/protection": { __status: 404, body: { error: "not found" } },
      "/api/v1/repos/r/prs?open=true": () => new Promise((r) => { resolvePrs = r; }),
      [tc.apiUrl]: { __status: 502, body: { error: "bad gateway" } },
    });
    await errorFirst.flush(40);
    resolveBranches({ __status: 404, body: { error: "not found" } });
    await errorFirst.flush(40);
    resolvePrs([]);
    await errorFirst.flush(100);
    assert.ok(errorFirst.html.includes(tc.unavail), `${tc.url} (502 first): hides browse once /branches 404 + /prs 200 confirms absence`);
    assert.ok(!errorFirst.html.includes(">code<") && !errorFirst.html.includes(">commits<"), `${tc.url} (502 first): hides browse tabs`);

    // Order 2a: /branches 404 + /prs 200 resolves FIRST while direct browse is pending (aborting it).
    let abortSignal;
    const probeFirstAbort = await runBundleAt(tc.url, {
      "/api/v1/health": {},
      "/api/v1/repos/r/branches": { __status: 404, body: { error: "not found" } },
      "/api/v1/repos/r/protection": { __status: 404, body: { error: "not found" } },
      "/api/v1/repos/r/prs?open=true": [],
      [tc.apiUrl]: ({ signal }) => {
        abortSignal = signal;
        return new Promise((_, reject) => signal.addEventListener("abort", () => reject(signal.reason)));
      },
    });
    await probeFirstAbort.flush(100);
    assert.equal(abortSignal.aborted, true, `${tc.url} (probe first): aborts pending direct browse request`);
    assert.ok(probeFirstAbort.html.includes(tc.unavail), `${tc.url} (probe first): hides browse`);
    assert.ok(!probeFirstAbort.html.includes(">code<") && !probeFirstAbort.html.includes(">commits<"), `${tc.url} (probe first): hides browse tabs`);

    // Order 2b: /branches 404 + /prs 200 resolves FIRST, then direct browse still settles with 502 (ignoring abort).
    let finishLate502;
    const probeFirstLate = await runBundleAt(tc.url, {
      "/api/v1/health": {},
      "/api/v1/repos/r/branches": { __status: 404, body: { error: "not found" } },
      "/api/v1/repos/r/protection": { __status: 404, body: { error: "not found" } },
      "/api/v1/repos/r/prs?open=true": [],
      [tc.apiUrl]: () => new Promise((r) => { finishLate502 = r; }),
    });
    await probeFirstLate.flush(100);
    finishLate502({ __status: 502, body: { error: "bad gateway" } });
    await probeFirstLate.flush(100);
    assert.ok(probeFirstLate.html.includes(tc.unavail), `${tc.url} (late 502): late 502 must not override confirmed browse absence`);
    assert.ok(!probeFirstLate.html.includes(">code<") && !probeFirstLate.html.includes(">commits<"), `${tc.url} (late 502): browse tabs stay hidden`);
  }

  // Control: when /branches fails offline (absence NOT confirmed), 502 confirms browse in both response orders.
  let failBrOffline;
  const offline502First = await runBundleAt("/r/tree/main", {
    "/api/v1/health": {},
    "/api/v1/repos/r/branches": () => new Promise((_, rej) => { failBrOffline = rej; }),
    "/api/v1/repos/r/protection": {},
    "/api/v1/repos/r/tree/main": { __status: 502, body: { error: "upstream down" } },
  });
  await offline502First.flush(40);
  failBrOffline(new Error("offline"));
  await offline502First.flush(100);
  assert.ok(offline502First.html.includes("upstream down"), "502 before offline probe surfaces error");
  assert.ok(!offline502First.html.includes("code not available on this server"), "502 before offline probe does not hide browse");
});

test("bundle-ui regression: __proto__ exports and module namespaces match native ESM", async () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "aui-bundle-proto-"));
  try {
    fs.writeFileSync(path.join(dir, "a.js"), "export const value = 42;\nexport const obj = { leaked: 99 };\n");
    fs.writeFileSync(
      path.join(dir, "b.js"),
      'export { value as __proto__ } from "./a.js";\nexport const extra = 1;\n',
    );
    fs.writeFileSync(
      path.join(dir, "b-obj.js"),
      'export { obj as __proto__ } from "./a.js";\n',
    );
    fs.writeFileSync(
      path.join(dir, "c.js"),
      'export { __proto__ as chained } from "./b.js";\nexport { value as \\u005f\\u005fproto__ } from "./a.js";\n',
    );
    fs.writeFileSync(
      path.join(dir, "d.js"),
      "export const __proto__ = 7;\nexport const ok = 8;\n",
    );
    fs.writeFileSync(
      path.join(dir, "entry.js"),
      [
        'import { __proto__ as x, extra } from "./b.js";',
        'import * as nsB from "./b.js";',
        'import * as nsObj from "./b-obj.js";',
        'import { chained, __proto__ as escaped } from "./c.js";',
        'import { __proto__, ok } from "./d.js";',
        'import * as nsA from "./a.js";',
        "globalThis.protoOut = {",
        "  x,",
        "  extra,",
        "  nsBProtoVal: nsB.__proto__,",
        "  nsBPrototype: Object.getPrototypeOf(nsB),",
        "  nsBToString: nsB.toString,",
        "  nsObjLeaked: nsObj.leaked,",
        "  nsObjProtoLeaked: nsObj.__proto__.leaked,",
        "  nsObjPrototype: Object.getPrototypeOf(nsObj),",
        "  chained,",
        "  escaped,",
        "  direct: __proto__,",
        "  ok,",
        "  nsAPrototype: Object.getPrototypeOf(nsA),",
        "  nsAToString: nsA.toString,",
        "  nsAProtoProp: nsA.__proto__,",
        "};",
      ].join("\n"),
    );

    const prev = globalThis.protoOut;
    let nativeOut;
    try {
      delete globalThis.protoOut;
      await import(pathToFileURL(path.join(dir, "entry.js")).href);
      nativeOut = globalThis.protoOut;
    } finally {
      if (prev === undefined) delete globalThis.protoOut;
      else globalThis.protoOut = prev;
    }

    const box = { globalThis: {} };
    vm.runInNewContext(bundle(dir, "entry.js"), box);
    const bundledOut = { ...box.globalThis.protoOut };
    assert.deepEqual(bundledOut, nativeOut);
    assert.equal(bundledOut.x, 42);
    assert.equal(bundledOut.nsBProtoVal, 42);
    assert.equal(bundledOut.nsBPrototype, null);
    assert.equal(bundledOut.nsBToString, undefined);
    assert.equal(bundledOut.nsObjLeaked, undefined);
    assert.equal(bundledOut.nsObjProtoLeaked, 99);
    assert.equal(bundledOut.nsObjPrototype, null);
    assert.equal(bundledOut.chained, 42);
    assert.equal(bundledOut.escaped, 42);
    assert.equal(bundledOut.direct, 7);
    assert.equal(bundledOut.nsAPrototype, null);
    assert.equal(bundledOut.nsAToString, undefined);
    assert.equal(bundledOut.nsAProtoProp, undefined);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test("cache & bundle regression: mirror push revalidates default branch when SSE is disconnected", async () => {
  // 1) Cache unit check: load({ fresh: true }) revalidates idle cached entries even without tick(),
  //    and rejects instead of returning stale data if revalidation fails.
  const c = createCache({ timers: fakeTimers() });
  let calls = 0;
  let value = "old";
  let shouldFail = false;
  const loader = () => {
    calls++;
    if (shouldFail) return Promise.reject(new Error("offline"));
    return Promise.resolve(value);
  };
  c.begin();
  c.read("branches:r", loader);
  c.end();
  await flush();
  assert.equal(c.peek("branches:r"), "old");
  assert.equal(calls, 1);

  value = "new";
  assert.equal(await c.load("branches:r", loader, { fresh: true }), "new", "fresh load revalidates idle entry without prior invalidation");
  assert.equal(calls, 2);

  shouldFail = true;
  await assert.rejects(c.load("branches:r", loader, { fresh: true }), /offline/, "failed fresh load rejects instead of returning stale cache");
  assert.equal(calls, 3);

  // 2) Browse enabled: SSE connects then disconnects (both retry and closed/down), default branch changes
  //    on server -> both blank and untouched branch pushes revalidate /branches and submit "new".
  for (const [closed, clear] of [
    [false, true],
    [true, false],
  ]) {
    let branch = "old";
    const sim = await runBundleAt("/r/settings", {
      "/api/v1/health": { features: ["browse"] },
      "/api/v1/repos/r/branches": () => [{ name: branch, default: true }],
      "/api/v1/repos/r/mirror": { sha: SHA },
    });
    sim.connect();
    sim.disconnect(closed);
    branch = "new";
    sim.setDraft("mirror:r:url", "git@host:r.git");
    if (clear) sim.setDraft("mirror:r:branch", "");
    sim.clickAct("mirror-push", { repo: "r" });
    await sim.flush();
    assert.equal(
      sim.requests.filter((r) => r.url === "/api/v1/repos/r/branches").length,
      2,
      `closed=${closed} clear=${clear}: revalidates /branches after SSE disconnect`,
    );
    assert.ok(!sim.fetched.includes("/api/v1/repos"), `closed=${closed} clear=${clear}: does not fetch /repos when browse exists`);
    const post = sim.requests.find((r) => r.method === "POST");
    assert.ok(post, `closed=${closed} clear=${clear}: sends POST /mirror`);
    assert.equal(post.body.branch, "new", `closed=${closed} clear=${clear}: submits fresh default branch 'new', never stale 'old'`);
  }

  // 3) Cached /repos path (/ -> /r/settings, no browse): SSE disconnects, default branch changes ->
  //    revalidates /repos and submits "new".
  let repoBranch = "old";
  const viaRepos = await runBundleAt("/", {
    "/api/v1/health": { features: [] },
    "/api/v1/repos": () => [{ name: "r", default_branch: repoBranch, branches: [repoBranch] }],
    "/api/v1/events?limit=200": [],
    "/api/v1/repos/r/mirror": { sha: SHA },
  });
  viaRepos.clickLink("/r/settings");
  await viaRepos.flush();
  viaRepos.connect();
  viaRepos.disconnect(true);
  repoBranch = "new";
  viaRepos.setDraft("mirror:r:url", "git@host:r.git");
  viaRepos.setDraft("mirror:r:branch", "");
  viaRepos.clickAct("mirror-push", { repo: "r" });
  await viaRepos.flush();
  assert.equal(viaRepos.requests.filter((r) => r.url === "/api/v1/repos").length, 2, "revalidates /repos after SSE disconnect");
  assert.equal(viaRepos.requests.find((r) => r.method === "POST")?.body.branch, "new");

  // 4) Disconnected offline failure: both /branches and /repos fail -> refuses push instead of using stale "old".
  let offline = false;
  const offSim = await runBundleAt("/r/settings", {
    "/api/v1/health": { features: ["browse"] },
    "/api/v1/repos/r/branches": () =>
      offline ? Promise.reject(new Error("offline")) : [{ name: "old", default: true }],
    "/api/v1/repos": { __status: 503, body: { error: "unavailable" } },
    "/api/v1/repos/r/mirror": { sha: SHA },
  });
  offSim.connect();
  offSim.disconnect(true);
  offline = true;
  offSim.setDraft("mirror:r:url", "git@host:r.git");
  offSim.setDraft("mirror:r:branch", "");
  offSim.clickAct("mirror-push", { repo: "r" });
  await offSim.flush(60);
  assert.equal(offSim.requests.filter((r) => r.method === "POST").length, 0, "must refuse push instead of sending stale 'old' when offline");
  assert.match(offSim.html, /role="alert">branch is required</);
});

test("bundle-ui regression: bundled module namespaces preserve native ESM key order, toStringTag, and exotic semantics", async () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "aui-bundle-ns-"));
  try {
    fs.writeFileSync(path.join(dir, "base.js"), "export const m = 10;\n");
    fs.writeFileSync(
      path.join(dir, "dep.js"),
      [
        'export { m as b } from "./base.js";',
        "export const z = 1, a = 2;",
        "export const _ = 3, A = 4, __proto__ = 5;",
        "const Object = null, Symbol = null, Proxy = null, Reflect = null;",
        "export const shadowOk = Object === null && Symbol === null && Proxy === null && Reflect === null;",
      ].join("\n") + "\n",
    );
    fs.writeFileSync(path.join(dir, "empty.js"), "export {};\n");
    fs.writeFileSync(
      path.join(dir, "entry.js"),
      [
        'import * as ns from "./dep.js";',
        'import * as empty from "./empty.js";',
        "const probe = (mod, key) => {",
        "  const safe = (fn) => {",
        "    try { return ['ok', fn()]; } catch (e) { return ['err', e.name]; }",
        "  };",
        "  const out = {",
        "    keys: Object.keys(mod),",
        "    names: Object.getOwnPropertyNames(mod),",
        "    syms: Object.getOwnPropertySymbols(mod).map(String),",
        "    ownKeys: Reflect.ownKeys(mod).map(String),",
        "    tag: Object.prototype.toString.call(mod),",
        "    tagVal: mod[Symbol.toStringTag],",
        "    tagDesc: Object.getOwnPropertyDescriptor(mod, Symbol.toStringTag),",
        "    proto: Object.getPrototypeOf(mod),",
        "    extensible: Object.isExtensible(mod),",
        "    sealed: Object.isSealed(mod),",
        "    frozen: Object.isFrozen(mod),",
        "    freezeRes: safe(() => Object.freeze(mod) === mod),",
        "    setMissing: safe(() => { mod.nope = 1; }),",
        "    delMissing: safe(() => delete mod.nope),",
        "    delTag: safe(() => delete mod[Symbol.toStringTag]),",
        "    setProtoNull: safe(() => Object.setPrototypeOf(mod, null) === mod),",
        "    setProtoObj: safe(() => Object.setPrototypeOf(mod, {})),",
        "    forIn: (() => { const r = []; for (const k in mod) r.push(k); return r; })(),",
        "  };",
        "  if (key) {",
        "    out.keyDesc = Object.getOwnPropertyDescriptor(mod, key);",
        "    out.setKey = safe(() => { mod[key] = 99; });",
        "    out.delKey = safe(() => delete mod[key]);",
        "    out.defSame = safe(() => Object.defineProperty(mod, key, { value: mod[key] }) === mod);",
        "    out.defDiff = safe(() => Object.defineProperty(mod, key, { value: 999 }));",
        "    out.defRO = safe(() => Object.defineProperty(mod, key, { writable: false }));",
        "    out.defAccessor = safe(() => Object.defineProperty(mod, key, { get: undefined }));",
        "  }",
        "  return out;",
        "};",
        "globalThis.nsReport = { dep: probe(ns, 'a'), empty: probe(empty, null), shadowOk: ns.shadowOk };",
      ].join("\n") + "\n",
    );

    const prev = globalThis.nsReport;
    let nativeReport;
    try {
      delete globalThis.nsReport;
      await import(pathToFileURL(path.join(dir, "entry.js")).href);
      nativeReport = globalThis.nsReport;
    } finally {
      if (prev === undefined) delete globalThis.nsReport;
      else globalThis.nsReport = prev;
    }

    const box = { globalThis: {} };
    vm.runInNewContext(bundle(dir, "entry.js"), box);
    const bundledReport = JSON.parse(JSON.stringify(box.globalThis.nsReport));
    const expectedReport = JSON.parse(JSON.stringify(nativeReport));

    assert.deepEqual(bundledReport, expectedReport);
    assert.deepEqual(bundledReport.dep.keys, ["A", "_", "__proto__", "a", "b", "shadowOk", "z"]);
    assert.equal(bundledReport.dep.tag, "[object Module]");
    assert.equal(bundledReport.empty.tag, "[object Module]");
    assert.equal(bundledReport.shadowOk, true);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test("cache & bundle regression: mirror push revalidates in-flight /branches and /repos that predate an SSE disconnect", async () => {
  // 1) Cache unit checks: bump() leaves idle entries intact, replaces unshared pre-bump in-flight
  //    fetches on load({ fresh: true }), and forces shared pre-bump fetches to revalidate on settle.
  const c = createCache({ timers: fakeTimers() });
  let calls = 0;
  let releaseOld;
  let firstSignal;
  const loader = (sig) => {
    calls++;
    if (calls === 1) return Promise.resolve("v1");
    if (calls === 2) {
      firstSignal = sig;
      return new Promise((r) => { releaseOld = r; });
    }
    return Promise.resolve("v3");
  };
  c.begin();
  c.read("branches:r", loader);
  c.end();
  await flush();
  assert.equal(calls, 1);

  // Bumping an idle entry does not trigger a refetch on subsequent read().
  c.bump();
  c.begin();
  const idleRead = c.read("branches:r", loader);
  c.end();
  assert.equal(idleRead.data, "v1");
  assert.equal(calls, 1, "bump() does not refetch idle entries on view read()");

  // Start an unshared in-flight refresh (#2), bump() while it is pending, then call load({ fresh: true }).
  c.tick();
  assert.equal(calls, 2);
  c.bump();
  const freshP = c.load("branches:r", loader, { fresh: true });
  assert.equal(firstSignal.aborted, true, "unshared pre-bump in-flight fetch is aborted");
  assert.equal(calls, 3, "fresh load immediately starts post-bump revalidation");
  releaseOld("old");
  assert.equal(await freshP, "v3", "fresh load resolves with post-bump value, ignoring stale pre-bump response");

  // Shared in-flight fetch (waiters > 0) bumped mid-flight: settles stale and revalidates before fresh load resolves.
  const c2 = createCache({ timers: fakeTimers() });
  let c2Calls = 0;
  let releaseShared;
  const sharedLoader = () => {
    c2Calls++;
    if (c2Calls === 1) return new Promise((r) => { releaseShared = r; });
    return Promise.resolve("fresh");
  };
  const sharedP = c2.load("repos", sharedLoader, { fresh: true });
  c2.bump();
  releaseShared("old");
  assert.equal(await sharedP, "fresh", "shared in-flight fresh load revalidates after mid-flight bump()");
  assert.equal(c2Calls, 2);

  // 2) Browse enabled (/branches): SSE update starts pending refresh #2 -> SSE disconnects
  //    (both retry and closed/down) -> server default changes "old" -> "new" -> user clicks Push
  //    (both cleared and untouched branch) -> pending #2 returns "old" -> revalidates #3 and pushes "new".
  for (const [closed, clear] of [
    [true, true],
    [false, false],
  ]) {
    let brCalls = 0;
    let release;
    const sim = await runBundleAt("/r/settings", {
      "/api/v1/health": { features: ["browse"] },
      "/api/v1/repos/r/branches": () =>
        ++brCalls === 2
          ? new Promise((r) => { release = r; })
          : [{ name: brCalls === 1 ? "old" : "new", default: true }],
      "/api/v1/repos/r/mirror": { sha: SHA },
    });
    sim.connect();
    await sim.emitUpdate();
    assert.equal(brCalls, 2, `branches closed=${closed} clear=${clear}: SSE update started pending refresh #2`);
    sim.disconnect(closed);
    sim.setDraft("mirror:r:url", "git@host:r.git");
    if (clear) sim.setDraft("mirror:r:branch", "");
    sim.clickAct("mirror-push", { repo: "r" });
    release([{ name: "old", default: true }]);
    await sim.flush(100);
    assert.equal(
      sim.requests.filter((r) => r.url === "/api/v1/repos/r/branches").length,
      3,
      `branches closed=${closed} clear=${clear}: revalidates /branches after disconnect instead of reusing pre-disconnect #2`,
    );
    const posts = sim.requests.filter((r) => r.method === "POST");
    assert.equal(posts.length, 1);
    assert.equal(posts[0].body.branch, "new", `branches closed=${closed} clear=${clear}: submits 'new', never stale 'old'`);
  }

  // 3) Browse enabled (/branches): disconnect mid-wait AFTER Push attached to #2, AND disconnect ->
  //    reconnect before "init" arrives -> both revalidate and submit "new".
  {
    let brCalls = 0;
    let release;
    const mid = await runBundleAt("/r/settings", {
      "/api/v1/health": { features: ["browse"] },
      "/api/v1/repos/r/branches": () =>
        ++brCalls === 2
          ? new Promise((r) => { release = r; })
          : [{ name: brCalls === 1 ? "old" : "new", default: true }],
      "/api/v1/repos/r/mirror": { sha: SHA },
    });
    mid.connect();
    await mid.emitUpdate();
    mid.setDraft("mirror:r:url", "git@host:r.git");
    mid.setDraft("mirror:r:branch", "");
    mid.clickAct("mirror-push", { repo: "r" });
    await mid.flush();
    assert.equal(mid.requests.filter((r) => r.method === "POST").length, 0);
    mid.disconnect(true);
    release([{ name: "old", default: true }]);
    await mid.flush(100);
    assert.equal(mid.requests.filter((r) => r.url === "/api/v1/repos/r/branches").length, 3, "mid-wait disconnect triggers /branches #3");
    assert.equal(mid.requests.find((r) => r.method === "POST")?.body.branch, "new");
  }
  {
    let brCalls = 0;
    let release;
    const recon = await runBundleAt("/r/settings", {
      "/api/v1/health": { features: ["browse"] },
      "/api/v1/repos/r/branches": () =>
        ++brCalls === 2
          ? new Promise((r) => { release = r; })
          : [{ name: brCalls === 1 ? "old" : "new", default: true }],
      "/api/v1/repos/r/mirror": { sha: SHA },
    });
    recon.connect();
    await recon.emitUpdate();
    recon.disconnect(true);
    recon.connect(); // Reconnected before server "init" tick arrives.
    recon.setDraft("mirror:r:url", "git@host:r.git");
    recon.setDraft("mirror:r:branch", "");
    recon.clickAct("mirror-push", { repo: "r" });
    release([{ name: "old", default: true }]);
    await recon.flush(100);
    assert.equal(recon.requests.filter((r) => r.url === "/api/v1/repos/r/branches").length, 3, "pre-disconnect request is not reused after reconnect");
    assert.equal(recon.requests.find((r) => r.method === "POST")?.body.branch, "new");
  }

  // 4) Cached /repos path (/ -> /r/settings, no browse): SSE update starts pending /repos #2 ->
  //    SSE disconnects (both retry and closed/down) -> server default changes "old" -> "new" ->
  //    user clicks Push (both cleared and untouched) -> #2 resolves "old" -> revalidates /repos #3 and pushes "new".
  for (const [closed, clear] of [
    [true, true],
    [false, false],
  ]) {
    let repoCalls = 0;
    let release;
    const viaRepos = await runBundleAt("/", {
      "/api/v1/health": { features: [] },
      "/api/v1/repos": () =>
        ++repoCalls === 2
          ? new Promise((r) => { release = r; })
          : [{ name: "r", default_branch: repoCalls === 1 ? "old" : "new", branches: [repoCalls === 1 ? "old" : "new"] }],
      "/api/v1/events?limit=200": [],
      "/api/v1/repos/r/mirror": { sha: SHA },
    });
    viaRepos.clickLink("/r/settings");
    await viaRepos.flush();
    viaRepos.connect();
    await viaRepos.emitUpdate();
    assert.equal(repoCalls, 2, `repos closed=${closed} clear=${clear}: SSE update started pending /repos #2`);
    viaRepos.disconnect(closed);
    viaRepos.setDraft("mirror:r:url", "git@host:r.git");
    if (clear) viaRepos.setDraft("mirror:r:branch", "");
    viaRepos.clickAct("mirror-push", { repo: "r" });
    release([{ name: "r", default_branch: "old", branches: ["old"] }]);
    await viaRepos.flush(100);
    assert.equal(
      viaRepos.requests.filter((r) => r.url === "/api/v1/repos").length,
      3,
      `repos closed=${closed} clear=${clear}: revalidates /repos after disconnect instead of reusing pre-disconnect #2`,
    );
    const posts = viaRepos.requests.filter((r) => r.method === "POST");
    assert.equal(posts.length, 1);
    assert.equal(posts[0].body.branch, "new", `repos closed=${closed} clear=${clear}: submits 'new', never stale 'old'`);
  }

  // 5) Cached /repos path: disconnect mid-wait AFTER Push attached to /repos #2 -> revalidates /repos #3 and pushes "new".
  {
    let repoCalls = 0;
    let release;
    const midRepos = await runBundleAt("/", {
      "/api/v1/health": { features: [] },
      "/api/v1/repos": () =>
        ++repoCalls === 2
          ? new Promise((r) => { release = r; })
          : [{ name: "r", default_branch: repoCalls === 1 ? "old" : "new", branches: [repoCalls === 1 ? "old" : "new"] }],
      "/api/v1/events?limit=200": [],
      "/api/v1/repos/r/mirror": { sha: SHA },
    });
    midRepos.clickLink("/r/settings");
    await midRepos.flush();
    midRepos.connect();
    await midRepos.emitUpdate();
    midRepos.setDraft("mirror:r:url", "git@host:r.git");
    midRepos.setDraft("mirror:r:branch", "");
    midRepos.clickAct("mirror-push", { repo: "r" });
    await midRepos.flush();
    assert.equal(midRepos.requests.filter((r) => r.method === "POST").length, 0);
    midRepos.disconnect(true);
    release([{ name: "r", default_branch: "old", branches: ["old"] }]);
    await midRepos.flush(100);
    assert.equal(midRepos.requests.filter((r) => r.url === "/api/v1/repos").length, 3, "mid-wait disconnect triggers /repos #3");
    assert.equal(midRepos.requests.find((r) => r.method === "POST")?.body.branch, "new");
  }

  // 6) Offline after disconnect while pre-disconnect /branches #2 or /repos #2 is in flight ->
  //    refuses push instead of accepting late "old" response from pre-disconnect #2.
  {
    let brCalls = 0;
    let release;
    const offBr = await runBundleAt("/r/settings", {
      "/api/v1/health": { features: ["browse"] },
      "/api/v1/repos/r/branches": () => {
        brCalls++;
        if (brCalls === 1) return [{ name: "old", default: true }];
        if (brCalls === 2) return new Promise((r) => { release = r; });
        return Promise.reject(new Error("offline"));
      },
      "/api/v1/repos": { __status: 503, body: { error: "unavailable" } },
      "/api/v1/repos/r/mirror": { sha: SHA },
    });
    offBr.connect();
    await offBr.emitUpdate();
    offBr.disconnect(true);
    offBr.setDraft("mirror:r:url", "git@host:r.git");
    offBr.setDraft("mirror:r:branch", "");
    offBr.clickAct("mirror-push", { repo: "r" });
    release([{ name: "old", default: true }]);
    await offBr.flush(100);
    assert.equal(offBr.requests.filter((r) => r.method === "POST").length, 0, "refuses /branches push when post-disconnect revalidation fails");
    assert.match(offBr.html, /role="alert">branch is required</);
  }
  {
    let repoCalls = 0;
    let release;
    const offRepos = await runBundleAt("/", {
      "/api/v1/health": { features: [] },
      "/api/v1/repos": () => {
        repoCalls++;
        if (repoCalls === 1) return [{ name: "r", default_branch: "old", branches: ["old"] }];
        if (repoCalls === 2) return new Promise((r) => { release = r; });
        return Promise.reject(new Error("offline"));
      },
      "/api/v1/events?limit=200": [],
      "/api/v1/repos/r/mirror": { sha: SHA },
    });
    offRepos.clickLink("/r/settings");
    await offRepos.flush();
    offRepos.connect();
    await offRepos.emitUpdate();
    offRepos.disconnect(true);
    offRepos.setDraft("mirror:r:url", "git@host:r.git");
    offRepos.setDraft("mirror:r:branch", "");
    offRepos.clickAct("mirror-push", { repo: "r" });
    release([{ name: "r", default_branch: "old", branches: ["old"] }]);
    await offRepos.flush(100);
    assert.equal(offRepos.requests.filter((r) => r.method === "POST").length, 0, "refuses /repos push when post-disconnect revalidation fails");
    assert.match(offRepos.html, /role="alert">branch is required</);
  }
});


