// One-click promotion on "/{repo}/compare/main...staging": the button and its confirm sheet.
// app.js "promote-confirm" runs api/promote.js once the protected base name is typed.

import { html, EMPTY } from "../lib/html.js";
import { href } from "../lib/route.js";
import { plural, shortSha } from "../lib/fmt.js";
import { btn, errLine } from "./parts.js";
import { checksMeta, typeToConfirm } from "./pr.js";
import { sheet } from "./shell.js";

export function promoteButton(pair, cmp) {
  if (!pair || !(cmp.ahead_by > 0)) return EMPTY;
  return html`<div class="card warn"><div class="line"><span class="grow wa">⛨ protected</span>${btn(
    `promote ${pair.from} → ${pair.to}…`,
    "sheet",
    { "data-arg": "promote", class: "warn" },
  )}</div></div>`;
}

// pr: the open promotion PR the merge will reuse, if any. runs: checks on the head commit.
export function promoteSheet({ repo, pair, cmp, pr, runs, ui }) {
  const typed = ui.typed || "";
  const s = ui.promote;
  const done = s?.step === "done";
  const busy = ui.busy === "promote";
  const prLink = (n) => html`<a href="${href.pr(repo, n)}">#${n}</a>`;
  const STEPS = {
    find: () => "looking for an open promotion PR…",
    open: () => "opening a promotion PR…",
    merge: () => html`merging ${prLink(s.pr)}…`,
    done: () => html`✓ merged ${prLink(s.pr)}${s.sha ? html` as <span class="sha">${shortSha(s.sha)}</span>` : EMPTY}`,
  };
  // A failed merge after the PR exists: say it is still open instead of "merging…".
  const failed = ui.err?.act === "promote" && !busy && s?.pr;
  if (failed) STEPS[s.step] = () => html`${prLink(s.pr)} still open`;
  const progress = s && STEPS[s.step] ? html`<div class="${done ? "ok" : "m"} small" role="status">${STEPS[s.step]()}</div>` : EMPTY;
  const acts = done
    ? html`<div class="acts">${btn("close", "close-sheet")}</div>`
    : html`<div class="acts">${busy ? html`<span class="m">…</span>` : EMPTY}${btn("cancel", "close-sheet")}${btn(`promote to ${pair.to}`, "promote-confirm", {
        class: "warn",
        disabled: typed !== pair.to || busy,
        "data-confirm": true,
        "data-base": pair.to,
      })}</div>`;
  return sheet(
    html`<h3>promote <span class="sha">${pair.from}</span> → <span class="wa">${pair.to} ⛨</span></h3>
${
      done
        ? EMPTY
        : html`${checksMeta(runs || [])}<div class="m small">${plural(cmp.ahead_by, "commit")} · ${
            pr ? html`merges open ${prLink(pr.number)}` : "opens a promotion PR, then merges it"
          }</div>${typeToConfirm(pair.to, typed)}`
    }
${progress}${ui.err?.act === "promote" ? errLine(ui.err) : EMPTY}
${acts}`,
    "promote",
    { footer: false },
  );
}
