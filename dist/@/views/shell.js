// Page chrome: header with breadcrumb and live dot, section tab bar, language strip, help and
// settings sheets. Call it between cache begin() and end(): the strip reads stats.

import { html, EMPTY } from "../lib/html.js";
import { href, SECTION } from "../lib/route.js";
import { HELP } from "../lib/keys.js";
import { CHOICES } from "../lib/scheme.js";
import { btn } from "./parts.js";
import { strip } from "./stats.js";
import { searchSheet } from "./search.js";

const DOT = { live: "live", retry: "reconnecting", down: "offline", off: "paused" };

function tabs(ctx) {
  const { view, params } = ctx.route;
  const on = SECTION[view];
  const tab = (name, url, n) =>
    html`<a class="${on === name ? "on" : ""}" href="${url}"${on === name ? html` aria-current="page"` : EMPTY}><span class="t">${name}</span>${
      n ? html` <span class="n">${n}</span>` : EMPTY
    }</a>`;
  if (!params.repo) return html`<nav aria-label="sections">${tab("repos", href.repos())}${tab("events", href.events())}</nav>`;
  const r = params.repo;
  const info = (ctx.repos || []).find((x) => x.name === r);
  const browse = ctx.caps.has("browse");
  return html`<nav aria-label="sections">${browse ? tab("code", href.tree(r)) : EMPTY}${tab("prs", href.prs(r), info?.open_prs)}${tab(
    "issues",
    href.issues(r),
    info?.open_issues,
  )}${browse ? tab("commits", href.commits(r)) : EMPTY}${tab("branches", href.branches(r))}${ctx.caps.has("stats") ? tab("stats", href.stats(r)) : EMPTY}${tab("settings", href.settings(r))}</nav>`;
}

function helpSheet() {
  return html`<h3>keys</h3><table class="keys">${HELP.map(([k, v]) => html`<tr><td><kbd>${k}</kbd></td><td>${v}</td></tr>`)}</table>`;
}

function settingsSheet(ctx) {
  const p = ctx.prefs;
  const choice = (pref, val) => btn(val, "pref", { "data-pref": pref, "data-val": val, class: p[pref] === val ? "on" : "" });
  return html`<h3>settings</h3>
<div class="set"><span class="m">scheme</span><span>${CHOICES.map((c) => choice("scheme", c))}</span></div>
<div class="set"><span class="m">diff</span><span>${choice("diff", "unified")}${choice("diff", "split")}</span></div>
<label class="set"><span class="m">collapse files over</span><input class="num" type="number" min="20" step="10" data-pref="collapse" value="${p.collapse}"> <span class="m">lines</span></label>
<label class="set"><span class="m">name on comments</span><input class="num wide" type="text" data-pref="actor" value="${p.actor}" autocapitalize="off" spellcheck="false"></label>
<label class="set"><span class="m">pause live after hidden</span><input class="num" type="number" min="0" data-pref="idle" value="${p.idle}"> <span class="m">min (0 never)</span></label>`;
}

// footer: false when the sheet renders its own [cancel] next to its action. cls: extra class.
export function sheet(inner, label, { footer = true, cls = "" } = {}) {
  return html`<div class="scrim" data-act="close-sheet"></div><div class="${cls ? `sheet ${cls}` : "sheet"}" role="dialog" aria-modal="true" aria-label="${label}">${inner}${
    footer ? html`<div class="acts">${btn("close", "close-sheet")}</div>` : EMPTY
  }</div>`;
}

export function shell(ctx, page) {
  const { params } = ctx.route;
  const r = params.repo;
  const crumb = html`<span class="crumb"><a href="${href.repos()}">anvil</a>${
    r ? html` <span class="sep">/</span> <a class="b" href="${href.repo(r)}">${r}</a>` : EMPTY
  }</span>`;
  // Search links into the code browser, so it is offered only where browse is.
  const search = ctx.caps.has("browse");
  const sheets = {
    help: () => sheet(helpSheet(), "keys"),
    settings: () => sheet(settingsSheet(ctx), "settings"),
    ...(search ? { search: () => sheet(searchSheet(ctx), "search", { footer: false, cls: "find" }) } : {}),
  };
  const s = ctx.ui.sheet && sheets[ctx.ui.sheet] ? sheets[ctx.ui.sheet]() : (page.sheet ?? EMPTY);
  return html`<header>${crumb}<span id="dot" class="${ctx.live}" title="${DOT[ctx.live] || ctx.live}" role="status" aria-label="${DOT[ctx.live] || ctx.live}"></span>${search ? btn("/", "search-open", { "aria-label": "search", title: "search (/ or ⌘K)" }) : EMPTY}${btn(
    "?",
    "sheet",
    { "data-arg": "help", "aria-label": "keys" },
  )}${btn("⚙", "sheet", { "data-arg": "settings", "aria-label": "settings" })}</header>${tabs(ctx)}<main>${strip(ctx)}${page.body}</main>${s}`;
}
