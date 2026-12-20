// Repo settings "/{repo}/settings": branch protection (GET/PATCH /protection, when the server has
// it) and mirror push (POST /mirror, leak check always on).

import { html, EMPTY } from "../lib/html.js";
import { ago, shortSha } from "../lib/fmt.js";
import { showList, leakHits } from "../lib/settings.js";
import { gate, btn, errLine, empty, repoDefaultBranch } from "./parts.js";

// Draft keys for the inputs; app.js reads the same keys when saving or pushing.
export const settingKeys = (repo) => ({
  branches: `prot:${repo}:branches`,
  checks: `prot:${repo}:checks`,
  url: `mirror:${repo}:url`,
  branch: `mirror:${repo}:branch`,
});

const field = (label, key, value, attrs = "") =>
  html`<label class="set"><span class="m">${label}</span><input class="num wide" type="text" data-draft="${key}" data-key="${key}" value="${value}" aria-label="${label}" autocomplete="off" autocapitalize="off" autocorrect="off" spellcheck="false"${attrs}></label>`;

// The draft wins whenever there is one, even an empty one: a cleared field must stay cleared.
const shown = (drafts, key, fallback) => (drafts.has(key) ? drafts.get(key) : fallback);

const busyDots = (ui, act) => (ui.busy === act ? html`<span class="m">…</span>` : EMPTY);
const errFor = (ui, act) => (ui.err?.act === act ? errLine(ui.err) : EMPTY);

function protection(ctx, repo, k) {
  if (!ctx.caps.has("protection")) return html`<h3>branch protection</h3>${empty("not available on this server")}`;
  const e = ctx.data(`protection:${repo}`, (api, signal) => api.protection(repo, { signal }));
  const g = gate(e);
  if (g) return html`<h3>branch protection</h3>${g}`;
  const p = e.data;
  const { ui, drafts } = ctx;
  const saved = ui.done?.act === "protection-save";
  return html`<h3>branch protection</h3>
<div class="m small">${p.updated_at ? `updated ${ago(p.updated_at, ctx.now)}` : "defaults"} · ${p.owner_token_set ? "owner token set" : "no owner token"}</div>
${field("protected branches", k.branches, shown(drafts, k.branches, showList(p.protected_branches)), html` placeholder="main, release/*"`)}
${field("required checks", k.checks, shown(drafts, k.checks, showList(p.require_checks)), html` placeholder="none"`)}
${errFor(ui, "protection-save")}<div class="acts">${saved ? html`<span class="ok">✓ saved</span>` : EMPTY}${busyDots(ui, "protection-save")}${btn("save", "protection-save", {
    "data-repo": repo,
    disabled: Boolean(ui.busy),
  })}</div>`;
}

function mirrorResult(ui) {
  if (ui.done?.act === "mirror-push") {
    return html`<div class="card"><span class="ok">✓ leak check passed</span> · pushed <span class="sha">${ui.done.branch}</span> at <span class="sha">${shortSha(ui.done.sha)}</span></div>`;
  }
  if (ui.err?.act !== "mirror-push") return EMPTY;
  const hits = leakHits(ui.err.message);
  if (!hits) return errLine(ui.err);
  return html`<div class="card warn" role="alert"><div><span class="ba">✕ leak check refused the push</span></div>${hits.map((h) => html`<div class="m small">${h}</div>`)}</div>`;
}

function mirror(ctx, repo, k) {
  const { ui, drafts } = ctx;
  const { branch: def, loading } = repoDefaultBranch(ctx, repo);
  return html`<h3>mirror</h3>
${field("remote URL", k.url, drafts.get(k.url), html` placeholder="git@host:owner/repo.git"`)}
${field("branch", k.branch, shown(drafts, k.branch, def), html` placeholder="${loading ? "…" : def || "branch"}"`)}
<div class="m small">secret leak check runs before every push</div>
${mirrorResult(ui)}<div class="acts">${busyDots(ui, "mirror-push")}${btn("push", "mirror-push", { "data-repo": repo, disabled: Boolean(ui.busy) })}</div>`;
}

export function render(ctx) {
  const { repo } = ctx.route.params;
  const k = settingKeys(repo);
  return { title: `${repo} settings`, body: html`<section class="settings">${protection(ctx, repo, k)}${mirror(ctx, repo, k)}</section>` };
}
