// Unit tests for anvil-ui. Run: node --test scripts/ui.test.mjs
import test from "node:test";
import assert from "node:assert/strict";
import http from "node:http";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import zlib from "node:zlib";

import { esc, html, join, isSafe } from "../dist/@/lib/html.js";
import { md, safeUrl } from "../dist/@/lib/md.js";
import { match, href, encPath, SECTION, hashId } from "../dist/@/lib/route.js";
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
import { createServer, assetPath, isBackend, isOriginForm, proxyTarget } from "./serve.mjs";
import { checkSource, imports, parseArch, layerOf, checkPwa, pngSize } from "./check-ui.mjs";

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
  assert.deepEqual(ctx.read, ["search:r:fn"]);
  // Cross-repo results name the repo and link into it.
  const g = ctxFor(match("/", "?view=search&q=x"), DATA, { browse: true });
  const gout = VIEWS.search(g).body.html;
  assert.deepEqual(g.read, ["search::x"]);
  assert.ok(gout.includes('href="/r/blob/'));
  assert.ok(gout.includes('<span class="m">r / </span>'));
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
