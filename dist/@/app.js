// Entry: wires prefs, scheme, API, cache, live stream, router, keyboard and actions.

import { html } from "./lib/html.js";
import { match, href, hashId, needsCaps } from "./lib/route.js";
import { step, initial as keysInitial } from "./lib/keys.js";
import { mergeBody } from "./lib/merge.js";
import { createAnchor } from "./lib/anchor.js";
import { TOKENS, source, pick, decls, next as nextScheme } from "./lib/scheme.js";
import { createClient } from "./api/client.js";
import { createAnvil } from "./api/anvil.js";
import { promote } from "./api/promote.js";
import { promotionPair } from "./lib/promote.js";
import { parseList } from "./lib/settings.js";
import { BASE, createCaps, detect, detectStats } from "./api/caps.js";
import { createCache } from "./store/cache.js";
import { createLive } from "./store/live.js";
import { createPrefs } from "./store/prefs.js";
import { createDrafts } from "./store/drafts.js";
import { VIEWS } from "./views/index.js";
import { shell } from "./views/shell.js";
import { mount } from "./views/dom.js";
import { matches, errLine } from "./views/parts.js";
import { draftKeys, parseLabels } from "./views/issue.js";
import { newKeys } from "./views/issuenew.js";
import { draftKey } from "./lib/comments.js";
import { settingKeys } from "./views/settings.js";

const root = document.getElementById("app");
const prefs = createPrefs(window.localStorage);
const drafts = createDrafts(window.sessionStorage);
const baseAnvil = createAnvil(createClient(window.fetch.bind(window)), { actor: () => prefs.get("actor") });
const wideMq = window.matchMedia("(min-width:900px)");
const darkMq = window.matchMedia("(prefers-color-scheme: dark)");

let caps = createCaps();
let capsReady = false;
let browseConfirmed = false;
let waitingCaps = false;
let deferredScrollTop = false;

const confirmBrowse = () => {
  browseConfirmed = true;
  if (capsReady && !caps.listed && !caps.absent("browse") && !caps.has("browse")) {
    caps = caps.with("browse");
    schedule();
  }
};
const wrapBrowse = (fn) => (...args) =>
  fn(...args).then(
    (res) => {
      confirmBrowse();
      return res;
    },
    (err) => {
      if (err?.status && err.status !== 404) confirmBrowse();
      throw err;
    },
  );
const anvil = {
  ...baseAnvil,
  tree: wrapBrowse(baseAnvil.tree),
  blob: wrapBrowse(baseAnvil.blob),
  commits: wrapBrowse(baseAnvil.commits),
  commit: wrapBrowse(baseAnvil.commit),
  compare: wrapBrowse(baseAnvil.compare),
};
let route = match(location.pathname, location.search);
let routeKey = null;
let liveState = "off";
let keyState = keysInitial();
let pending = false;
const anchor = createAnchor();

const freshUi = () => ({ sheet: null, typed: "", open: new Map(), mdMode: {}, editing: false, busy: null, err: null, done: null, promote: null, q: "", src: false, line: null, search: { text: "", q: "" } });
let ui = freshUi();
let viewCtrl = new AbortController();
const resetView = () => {
  viewCtrl.abort();
  viewCtrl = new AbortController();
  ui = freshUi();
};

const schedule = () => {
  if (pending) return;
  pending = true;
  window.requestAnimationFrame(render);
};
const cache = createCache({ cap: prefs.get("cache"), onChange: schedule });

// ---------- render ----------

function makeCtx() {
  return {
    route,
    ui,
    prefs: prefs.all(),
    caps,
    capsReady,
    drafts,
    now: Date.now() / 1000,
    // The URL fragment's element id (a blob line "L12" is highlighted).
    target: location.hash ? hashId(location.hash) : null,
    wide: wideMq.matches,
    live: liveState,
    // Cached repos without triggering /api/v1/repos; views that display or rely on it call
    // cachedRepo(ctx, repo) or ctx.data("repos", ...) so cache.tick() refreshes it.
    repos: cache.peek("repos"),
    data: (key, load, opts) => cache.read(key, (signal) => load(anvil, signal), opts),
    // Cached data without fetching it or keeping it on screen.
    peek: (key) => cache.peek(key),
    pending: (key) => cache.pending(key),
  };
}

function render() {
  pending = false;
  if (waitingCaps) return;
  cache.begin();
  const ctx = makeCtx();
  let page;
  try {
    page = (VIEWS[route.view] || VIEWS.notfound)(ctx);
  } catch (err) {
    console.error(err);
    page = { title: "error", body: errLine(err) };
  }
  const tree = shell(ctx, page);
  cache.end();
  mount(root, tree);
  document.title = page.title ? `${page.title} · anvil` : "anvil";
  applyFilter();
  anchor.take((id) => document.getElementById(id))?.scrollIntoView({ block: "center" });
}

function applyFilter() {
  for (const row of root.querySelectorAll("[data-text]")) row.hidden = !matches(row.getAttribute("data-text"), ui.q);
}

// ---------- routing ----------

function onRoute(scrollTop) {
  const r = match(location.pathname, location.search);
  if (!capsReady && needsCaps(r)) {
    if (routeKey !== null) {
      resetView();
      cache.begin();
      cache.end();
    }
    route = r;
    routeKey = null;
    waitingCaps = true;
    deferredScrollTop = scrollTop;
    mount(root, html`<div class="empty">…</div>`);
    return;
  }
  waitingCaps = false;
  if (r.view === "repo") {
    const to = caps.has("browse") ? href.tree(r.params.repo) : href.prs(r.params.repo);
    history.replaceState(null, "", to);
    onRoute(scrollTop);
    return;
  }
  const key = location.pathname + location.search;
  if (key !== routeKey) {
    resetView();
    ui.q = r.params.q || "";
    routeKey = key;
  }
  route = r;
  // Following a search result closes the modal, even when it opens the page already shown.
  if (ui.sheet === "search") ui.sheet = null;
  anchor.set(location.hash ? hashId(location.hash) : null);
  if (!anchor.pending() && scrollTop) window.scrollTo(0, 0);
  render();
}

function navigate(url, replace = false) {
  history[replace ? "replaceState" : "pushState"](null, "", url);
  onRoute(true);
}

// ---------- schemes ----------

// Loaded scheme files. A failed load isn't kept, so the next apply (pref change, OS theme
// change) tries again.
const schemeFiles = new Map();
let schemeSeq = 0;
function loadScheme(name) {
  if (!schemeFiles.has(name)) {
    const p = fetch(`/@/schemes/${encodeURIComponent(name)}.json`)
      .then((r) => (r.ok ? r.json() : null))
      .catch(() => null)
      .then((json) => {
        if (json === null && schemeFiles.get(name) === p) schemeFiles.delete(name);
        return json;
      });
    schemeFiles.set(name, p);
  }
  return schemeFiles.get(name);
}

async function applyScheme() {
  const seq = ++schemeSeq;
  const choice = prefs.get("scheme");
  const [file, variant] = source(choice, darkMq.matches);
  const s = pick(await loadScheme(file), variant);
  if (!s || seq !== schemeSeq) return;
  const style = document.documentElement.style;
  for (const k of ["color-scheme", ...TOKENS]) style.removeProperty(k);
  const props = decls(s);
  for (const [k, v] of props) style.setProperty(k, v);
  document.documentElement.dataset.scheme = choice;
  // Only a valid --bg; without one the meta keeps its value from index.html.
  const bg = new Map(props).get("--bg");
  if (bg) document.querySelector('meta[name="theme-color"]')?.setAttribute("content", bg);
}

// ---------- writes ----------

// One write at a time per page: a second click or Cmd+Enter while one is in flight is ignored.
async function write(name, fn) {
  const mine = ui;
  if (mine.busy) return;
  mine.busy = name;
  mine.err = null;
  mine.done = null;
  render();
  try {
    await fn(mine);
  } catch (err) {
    mine.err = { act: name, message: err?.message || String(err) };
  } finally {
    mine.busy = null;
    if (ui === mine) render();
  }
}

// Text of a draft: the live textarea/input if it is on screen, else the stored draft.
function draftValue(key) {
  const el = root.querySelector(`[data-draft="${CSS.escape(key)}"]`);
  return el ? el.value : drafts.get(key);
}

// User-entered text for a draft key, ignoring prefilled fallback values when no draft exists.
function explicitDraftValue(key) {
  if (drafts.has(key)) return draftValue(key);
  const el = root.querySelector(`[data-draft="${CSS.escape(key)}"]`);
  if (el && typeof el.defaultValue === "string" && el.value !== el.defaultValue) return el.value;
  return "";
}

const ACTIONS = {
  sheet(d) {
    ui.sheet = d.arg;
    ui.typed = "";
    if (ui.err?.act === "merge" || ui.err?.act === "promote") ui.err = null;
    if (d.arg === "promote") ui.promote = null;
    render();
    (root.querySelector(".sheet input") || root.querySelector(".sheet button"))?.focus();
  },
  "close-sheet"() {
    ui.sheet = null;
    render();
  },
  "search-open"() {
    if (!caps.has("browse")) return;
    // On the results page the page's own box is the search box.
    const own = root.querySelector('[data-search="page"]');
    if (own) {
      own.focus();
      own.select();
      return;
    }
    ui.sheet = "search";
    render();
    const el = root.querySelector('[data-search="sheet"]');
    el?.focus();
    el?.select();
  },
  pref(d) {
    prefs.set(d.pref, d.val);
    applyScheme();
    render();
  },
  "toggle-file"(d, el) {
    ui.open.set(d.arg, el.getAttribute("aria-expanded") !== "true");
    render();
  },
  "md-mode"(d) {
    drafts.set(d.dk, draftValue(d.dk));
    ui.mdMode[d.dk] = d.val;
    render();
  },
  "toggle-src"() {
    ui.src = !ui.src;
    render();
  },
  "issue-edit"(d) {
    const it = cache.peek(`issue:${d.repo}:${d.n}`);
    if (!it) return;
    const k = draftKeys(d.repo, d.n);
    drafts.set(k.title, it.title);
    drafts.set(k.body, it.body);
    drafts.set(k.labels, it.labels.join(", "));
    ui.editing = true;
    ui.err = null;
    render();
  },
  "issue-cancel"() {
    const { repo, n } = route.params;
    const k = draftKeys(repo, n);
    for (const key of [k.title, k.body, k.labels]) drafts.clear(key);
    ui.editing = false;
    render();
  },
  "issue-save"(d) {
    const k = draftKeys(d.repo, d.n);
    return write("issue-save", async (mine) => {
      const title = draftValue(k.title).trim();
      if (!title) throw new Error("title is required");
      await anvil.updateIssue(d.repo, Number(d.n), { title, body: draftValue(k.body), labels: parseLabels(draftValue(k.labels)) });
      for (const key of [k.title, k.body, k.labels]) drafts.clear(key);
      mine.editing = false;
      cache.tick();
    });
  },
  "issue-state"(d) {
    return write("issue-state", async () => {
      await anvil.updateIssue(d.repo, Number(d.n), { state: d.val });
      cache.tick();
    });
  },
  comment(d) {
    const text = draftValue(d.dk).trim();
    if (!text && !d.state) return undefined;
    return write("comment", async (mine) => {
      if (text) {
        await anvil.comment(d.repo, Number(d.n), text);
        drafts.clear(d.dk);
        mine.mdMode[d.dk] = "write";
      }
      if (d.state) await anvil.updateIssue(d.repo, Number(d.n), { state: d.state });
      cache.tick();
    });
  },
  // Inline PR diff comments: one composer at a time, under the line its "+" was on.
  "line-comment"(d) {
    if (route.view !== "pr") return;
    ui.line = { file_path: d.path, side: d.side, line: Number(d.line) };
    if (ui.err?.act === "line-comment") ui.err = null;
    render();
    root.querySelector(`[data-key="${CSS.escape(`ta:${draftKey(route.params.repo, route.params.n, ui.line)}`)}"]`)?.focus();
  },
  "line-cancel"() {
    ui.line = null;
    render();
  },
  "line-send"(d) {
    if (route.view !== "pr") return undefined;
    const { repo, n } = route.params;
    const text = draftValue(d.dk).trim();
    if (!text) return undefined;
    const a = { file_path: d.path, side: d.side, line: Number(d.line) };
    return write("line-comment", async (mine) => {
      await anvil.prComment(repo, Number(n), { body: text, ...a });
      drafts.clear(d.dk);
      mine.mdMode[d.dk] = "write";
      mine.line = null;
      cache.tick();
    });
  },
  "issue-create"(d) {
    const k = newKeys(d.repo);
    return write("issue-create", async () => {
      const title = draftValue(k.title).trim();
      if (!title) throw new Error("title is required");
      const created = await anvil.createIssue(d.repo, { title, body: draftValue(k.body), labels: parseLabels(draftValue(k.labels)) });
      for (const key of [k.title, k.body, k.labels]) drafts.clear(key);
      cache.tick();
      navigate(href.issue(d.repo, created.number));
    });
  },
  "merge-confirm"() {
    if (route.view !== "pr") return undefined;
    const { repo, n } = route.params;
    const pr = cache.peek(`pr:${repo}:${n}`);
    if (!pr || pr.state !== "open") return undefined;
    // The base comes from the server's PR, never from the page.
    const body = mergeBody({ base: pr.base_branch, typed: ui.typed, actor: prefs.get("actor") });
    if (!body) return undefined;
    return write("merge", async (mine) => {
      await anvil.merge(repo, n, body);
      mine.sheet = null;
      mine.typed = "";
      cache.tick();
    });
  },
  // Open (or reuse) the staging -> main PR and merge it. The sheet stays open to show each step.
  "promote-confirm"() {
    if (route.view !== "compare") return undefined;
    const { repo, base, head, threeDot } = route.params;
    const pair = promotionPair(base, head);
    if (!pair) return undefined;
    const body = mergeBody({ base: pair.to, typed: ui.typed, actor: prefs.get("actor") });
    if (!body) return undefined;
    const cmp = cache.peek(`compare:${repo}:${base}${threeDot ? "..." : ".."}${head}`);
    return write("promote", async (mine) => {
      const onStep = (s) => {
        mine.promote = s;
        if (ui === mine) render();
      };
      try {
        await promote(anvil, repo, { merge: body, commits: cmp?.commits, pair, onStep });
        mine.typed = "";
      } finally {
        cache.tick();
      }
    });
  },
  "protection-save"(d) {
    const k = settingKeys(d.repo);
    return write("protection-save", async (mine) => {
      const protected_branches = parseList(draftValue(k.branches));
      const require_checks = parseList(draftValue(k.checks));
      await anvil.setProtection(d.repo, { protected_branches, require_checks });
      drafts.clear(k.branches);
      drafts.clear(k.checks);
      mine.done = { act: "protection-save" };
      cache.tick();
    });
  },
  "mirror-push"(d) {
    const k = settingKeys(d.repo);
    const signal = viewCtrl.signal;
    return write("mirror-push", async (mine) => {
      const remote_url = draftValue(k.url).trim();
      if (!remote_url) throw new Error("remote URL is required");
      const branch = explicitDraftValue(k.branch).trim() || (await resolveDefaultBranch(d.repo, signal));
      if (ui !== mine || signal.aborted) return;
      if (!branch) throw new Error("branch is required");
      const res = await anvil.mirror(d.repo, { remote_url, branch });
      mine.done = { act: "mirror-push", branch, sha: res?.sha || "" };
    });
  },
};

function flushTick() {
  if (tickTimer === null) return false;
  clearTimeout(tickTimer);
  tickTimer = null;
  cache.tick();
  return true;
}

const STALE_BRANCH_MSG = "default branch kept changing; retry or enter branch";

async function resolveDefaultBranch(repo, signal, maxAttempts = 5) {
  const fromRepos = (list) => (Array.isArray(list) ? list.find((r) => r.name === repo)?.default_branch || "" : "");
  const fromBranches = (list) => (Array.isArray(list) ? list.find((b) => b.default)?.name || "" : "");
  const loadFresh = (key, loader, budget) => {
    if (liveState !== "live") cache.bump(key);
    return cache.load(key, loader, { fresh: true, maxFresh: budget, signal });
  };
  const retryOnTick = (attempt) => {
    if (tickTimer === null) return false;
    if (attempt + 1 >= maxAttempts) throw new Error(STALE_BRANCH_MSG);
    return flushTick();
  };

  for (let attempt = 0; attempt < maxAttempts; attempt++) {
    if (signal?.aborted) return "";
    flushTick();
    const budget = maxAttempts - attempt;

    let triedRepos = false;
    const cachedRepos = cache.peek("repos");
    if (Array.isArray(cachedRepos) && cachedRepos.some((r) => r.name === repo)) {
      triedRepos = true;
      try {
        const list = await loadFresh("repos", (sig) => anvil.repos({ signal: sig }), budget);
        if (signal?.aborted) return "";
        if (retryOnTick(attempt)) continue;
        const def = fromRepos(list);
        if (def) return def;
      } catch (err) {
        if (signal?.aborted) return "";
        if (err?.code === "STALE" || err?.message === STALE_BRANCH_MSG) throw new Error(STALE_BRANCH_MSG);
        if (retryOnTick(attempt)) continue;
        // fall through to /branches if available
      }
    }

    if (caps.has("browse")) {
      try {
        const br = await loadFresh(`branches:${repo}`, (sig) => anvil.branches(repo, { signal: sig }), budget);
        if (signal?.aborted) return "";
        if (retryOnTick(attempt)) continue;
        const def = fromBranches(br);
        if (def) return def;
      } catch (err) {
        if (signal?.aborted) return "";
        if (err?.code === "STALE" || err?.message === STALE_BRANCH_MSG) throw new Error(STALE_BRANCH_MSG);
        if (retryOnTick(attempt)) continue;
        // fall through to /repos
      }
    }

    if (!triedRepos) {
      try {
        const list = await loadFresh("repos", (sig) => anvil.repos({ signal: sig }), budget);
        if (signal?.aborted) return "";
        if (retryOnTick(attempt)) continue;
        return fromRepos(list);
      } catch (err) {
        if (signal?.aborted) return "";
        if (err?.code === "STALE" || err?.message === STALE_BRANCH_MSG) throw new Error(STALE_BRANCH_MSG);
        if (retryOnTick(attempt)) continue;
        // no confirmed default branch
      }
    }

    if (!retryOnTick(attempt)) return "";
  }

  throw new Error(STALE_BRANCH_MSG);
}

// ---------- keyboard ----------

function rows() {
  return [...root.querySelectorAll("[data-row]")].filter((el) => !el.hidden && el.offsetParent !== null);
}

function moveRow(dir) {
  const list = rows();
  if (!list.length) return;
  const i = list.indexOf(document.activeElement);
  const nextEl = list[Math.max(0, Math.min(list.length - 1, i === -1 ? (dir > 0 ? 0 : list.length - 1) : i + dir))];
  nextEl.focus();
  nextEl.scrollIntoView({ block: "nearest" });
}

function fileAtTop() {
  const files = [...root.querySelectorAll("[data-file]")];
  const top = 2 * 48;
  return files.find((f) => f.getBoundingClientRect().bottom > top) || null;
}

function jumpFile(dir) {
  const files = [...root.querySelectorAll("[data-file]")];
  if (!files.length) return;
  const cur = fileAtTop();
  let i = cur ? files.indexOf(cur) : -1;
  if (dir > 0 && cur && cur.getBoundingClientRect().top > 100) i -= 1;
  const target = files[Math.max(0, Math.min(files.length - 1, i + dir))];
  target.scrollIntoView({ block: "start" });
  window.scrollBy(0, -2 * 48);
}

const GO = {
  repos: () => href.repos(),
  events: () => href.events(),
  prs: (r) => r && href.prs(r),
  issues: (r) => r && href.issues(r),
  branches: (r) => r && href.branches(r),
  code: (r) => r && caps.has("browse") && href.tree(r),
  commits: (r) => r && caps.has("browse") && href.commits(r),
  stats: (r) => r && caps.has("stats") && href.stats(r),
};

function onKeyAction(a, typing) {
  const repo = route.params.repo;
  switch (a.type) {
    case "go": {
      const to = GO[a.to]?.(repo);
      if (to) navigate(to);
      return Boolean(to);
    }
    case "help":
      ACTIONS.sheet({ arg: "help" });
      return true;
    case "next":
    case "prev":
      moveRow(a.type === "next" ? 1 : -1);
      return true;
    case "open":
      if (document.activeElement?.hasAttribute("data-row")) document.activeElement.click();
      return true;
    case "search":
      ACTIONS["search-open"]();
      return caps.has("browse");
    case "filter": {
      const f = root.querySelector("[data-filter]");
      f?.focus();
      return Boolean(f);
    }
    case "tab":
      if (route.view !== "pr") return false;
      navigate(href.pr(repo, route.params.n, a.tab));
      return true;
    case "file":
      jumpFile(a.dir);
      return true;
    case "toggle-split":
      if (!wideMq.matches) return false;
      ACTIONS.pref({ pref: "diff", val: prefs.get("diff") === "split" ? "unified" : "split" });
      return true;
    case "toggle-file": {
      const b = fileAtTop()?.querySelector('[data-act="toggle-file"]');
      b?.click();
      return Boolean(b);
    }
    case "comment": {
      const c = root.querySelector("[data-composer]");
      c?.focus();
      return Boolean(c);
    }
    case "submit": {
      const b = root.querySelector("[data-submit]:not([disabled])");
      b?.click();
      return Boolean(b);
    }
    case "open-merge-sheet": {
      const pr = route.view === "pr" ? cache.peek(`pr:${repo}:${route.params.n}`) : null;
      if (!pr || pr.state !== "open") return false;
      ACTIONS.sheet({ arg: "merge" });
      return true;
    }
    case "scheme":
      ACTIONS.pref({ pref: "scheme", val: nextScheme(prefs.get("scheme")) });
      return true;
    case "escape":
      if (ui.sheet) {
        ACTIONS["close-sheet"]();
        return true;
      }
      if (typing) {
        document.activeElement.blur();
        return true;
      }
      if (ui.q) {
        ui.q = "";
        const f = root.querySelector("[data-filter]");
        if (f) f.value = "";
        applyFilter();
        return true;
      }
      return false;
    default:
      return false;
  }
}

// ---------- search ----------

// Search waits for a pause in typing (pref searchDelay). In the modal the query is ui state; on
// the results page it is the URL (replaced, so typing doesn't fill the history).
let searchTimer = null;
function searchInput(mode, value) {
  const mine = ui;
  if (mode === "sheet") mine.search.text = value;
  clearTimeout(searchTimer);
  searchTimer = setTimeout(() => {
    if (ui !== mine) return;
    if (mode === "sheet") {
      mine.search.q = value;
      render();
    } else navigate(href.search(route.params.repo || "", value), true);
  }, prefs.get("searchDelay"));
}

// Enter in the box opens the first result (or the results page while results are still for an
// older query); arrows move between the box and the results. Returns true when handled.
function searchKeys(ev) {
  const t = ev.target;
  const box = t.dataset?.search ? t : null;
  if (!box && !t.hasAttribute?.("data-hit")) return false;
  const scope = box ? box.closest(".sheet") || root.querySelector("main") : t.closest(".sheet") || root.querySelector("main");
  const hits = [...scope.querySelectorAll("[data-hit]")];
  if (ev.key === "ArrowDown" || ev.key === "ArrowUp") {
    const i = box ? -1 : hits.indexOf(t);
    const j = i + (ev.key === "ArrowDown" ? 1 : -1);
    const to = j < 0 ? scope.querySelector("[data-search]") : hits[Math.min(j, hits.length - 1)];
    if (!to) return false;
    ev.preventDefault();
    to.focus();
    to.scrollIntoView?.({ block: "nearest" });
    return true;
  }
  if (ev.key === "Enter" && box && !ev.isComposing) {
    ev.preventDefault();
    clearTimeout(searchTimer);
    const repo = route.params.repo || "";
    const fresh = box.dataset.search === "sheet" ? ui.search.q === box.value : (route.params.q || "") === box.value;
    if (fresh && hits[0]) hits[0].click();
    else if (box.value.trim()) navigate(href.search(repo, box.value), box.dataset.search === "page");
    return true;
  }
  return false;
}

// ---------- events ----------

document.addEventListener("click", (ev) => {
  const actEl = ev.target.closest?.("[data-act]");
  if (actEl && root.contains(actEl)) {
    ev.preventDefault();
    if (!actEl.disabled) ACTIONS[actEl.dataset.act]?.(actEl.dataset, actEl);
    return;
  }
  const a = ev.target.closest?.("a[href]");
  if (!a || ev.defaultPrevented || ev.button !== 0 || ev.metaKey || ev.ctrlKey || ev.shiftKey || ev.altKey || a.target || a.hasAttribute("download")) return;
  const url = new URL(a.href, location.href);
  if (url.origin !== location.origin || /^\/(api|git|mcp)(\/|$)/.test(url.pathname)) return;
  if (url.pathname === location.pathname && url.search === location.search && url.hash) {
    // A hit in the open file: close the modal, then jump (hashchange re-renders the highlight).
    if (ui.sheet === "search") {
      ev.preventDefault();
      ui.sheet = null;
      if (location.hash === url.hash) render();
      else location.hash = url.hash;
      document.getElementById(hashId(url.hash))?.scrollIntoView({ block: "center" });
    }
    return;
  }
  ev.preventDefault();
  navigate(url.pathname + url.search + url.hash);
});

root.addEventListener("input", (ev) => {
  const el = ev.target;
  if (el.dataset.draft !== undefined) drafts.set(el.dataset.draft, el.value);
  if (el.hasAttribute("data-filter")) {
    ui.q = el.value;
    applyFilter();
  }
  if (el.dataset.search) searchInput(el.dataset.search, el.value);
  if (el.dataset.ui === "typed") {
    // Update the button in place: re-rendering would close the phone keyboard.
    ui.typed = el.value;
    const b = root.querySelector("[data-confirm]");
    if (b) b.disabled = el.value !== b.dataset.base || Boolean(ui.busy);
  }
});

root.addEventListener("change", (ev) => {
  const el = ev.target;
  if (el.matches("select[data-nav]")) navigate(el.value);
  else if (el.dataset.pref) {
    prefs.set(el.dataset.pref, el.type === "number" ? Number(el.value) : el.value);
    render();
  }
});

root.addEventListener("keydown", (ev) => {
  if (searchKeys(ev)) return;
  if (ev.key === "Enter" && ev.target.dataset?.ui === "typed") {
    ev.preventDefault();
    const b = root.querySelector("[data-confirm]");
    if (b && !b.disabled) b.click();
  }
});

document.addEventListener("keydown", (ev) => {
  if (ev.defaultPrevented || ev.isComposing) return;
  const t = ev.target;
  const typing = Boolean(t.matches?.("input, textarea, select, [contenteditable]"));
  const r = step(keyState, { key: ev.key, ctrl: ev.ctrlKey, meta: ev.metaKey, alt: ev.altKey, typing, t: Date.now() });
  keyState = r.state;
  if (r.action && onKeyAction(r.action, typing)) ev.preventDefault();
});

window.addEventListener("popstate", () => onRoute(false));
// A same-page #L12 link (line number, or a search hit in the open file) keeps the route.
window.addEventListener("hashchange", () => {
  if (ui.sheet === "search") ui.sheet = null;
  render();
});
// Once the user scrolls or acts, a deep link still loading must not yank the page.
for (const t of ["wheel", "touchmove", "keydown", "pointerdown"]) window.addEventListener(t, () => anchor.cancel(), { passive: true, capture: true });
darkMq.addEventListener("change", applyScheme);
wideMq.addEventListener("change", schedule);

// ---------- live ----------

let tickTimer = null;
const DOT = { live: "live", retry: "reconnecting", down: "offline", off: "paused" };
const live = createLive({
  EventSourceImpl: window.EventSource,
  onUpdate() {
    clearTimeout(tickTimer);
    tickTimer = setTimeout(() => {
      tickTimer = null;
      cache.tick();
    }, prefs.get("debounce"));
  },
  onState(s) {
    const prev = liveState;
    liveState = s;
    if (prev !== "off") cache.bump();
    const dot = document.getElementById("dot");
    if (dot) {
      dot.className = s;
      dot.title = DOT[s] || s;
      dot.setAttribute("aria-label", DOT[s] || s);
    }
  },
  timers: { set: (f, ms) => setTimeout(f, ms), clear: (id) => clearTimeout(id) },
});

let idleTimer = null;
document.addEventListener("visibilitychange", () => {
  clearTimeout(idleTimer);
  if (document.hidden) {
    const min = prefs.get("idle");
    if (min > 0) idleTimer = setTimeout(() => live.stop(), min * 60000);
  } else {
    if (live.state() === "off") live.start();
    schedule();
  }
});

// ---------- boot ----------

async function boot() {
  applyScheme();
  const initial = match(location.pathname, location.search);
  onRoute(false);

  const probedBranches = new Map();
  const probeApi = {
    ...anvil,
    branches: async (repo, opts) => {
      const res = await cache.load(`branches:${repo}`, (signal) => anvil.branches(repo, { ...opts, signal }));
      if (Array.isArray(res)) probedBranches.set(repo, res);
      return res;
    },
    protection: (repo, opts) => cache.load(`protection:${repo}`, (signal) => anvil.protection(repo, { ...opts, signal })),
    prs: (repo, open, opts) => cache.load(`prs:${repo}:${Boolean(open)}`, (signal) => anvil.prs(repo, open, { ...opts, signal })),
    stats: (repo, ref, opts) => cache.load(`stats:${repo}:${ref}`, (signal) => anvil.stats(repo, ref, { ...opts, signal })),
  };
  const loadReposForProbe = () => cache.load("repos", (signal) => anvil.repos({ signal }));
  const repoFromUrl = initial.params.repo;
  const detectTarget = repoFromUrl ? [{ name: repoFromUrl }] : loadReposForProbe;

  try {
    caps = await detect(probeApi, detectTarget, repoFromUrl ? loadReposForProbe : null);
  } catch {
    caps = createCaps(BASE, false, []);
  }
  if (!caps.listed && !caps.absent("browse") && browseConfirmed && !caps.has("browse")) caps = caps.with("browse");
  capsReady = true;
  if (waitingCaps) onRoute(deferredScrollTop);
  else schedule();
  live.start();
  // Stats can be slow to compute, so it is probed after the first render, not before.
  const statsTarget = () => {
    const cached = cache.peek("repos");
    if (Array.isArray(cached) && cached.length) return cached;
    if (repoFromUrl) {
      const br = cache.peek(`branches:${repoFromUrl}`) || probedBranches.get(repoFromUrl);
      const def = Array.isArray(br) ? br.find((b) => b.default)?.name : null;
      return def ? [{ name: repoFromUrl, default_branch: def }] : [];
    }
    return [];
  };
  detectStats(probeApi, statsTarget, caps, repoFromUrl ? loadReposForProbe : null)
    .then((ok) => {
      if (ok && !caps.has("stats")) {
        caps = caps.with("stats");
        schedule();
      }
    })
    .catch(() => {});
  // Keep relative times fresh, but not while hidden or typing (visibilitychange catches up).
  setInterval(() => {
    if (!document.hidden && !document.activeElement?.matches?.("input, textarea, select")) schedule();
  }, 60000);
}

boot();
