// Promotion of staging into a protected base (main/master): which compares offer it, which open PR
// it reuses, and the PR it opens when there is none. api/promote.js runs the steps.

import { isProtected } from "./merge.js";

export const PROMOTE = Object.freeze({ from: "staging", to: "main" });

// Offered for base...staging when base is protected; null for any other compare.
export function promotionPair(base, head) {
  return head === PROMOTE.from && isProtected(base) ? { from: head, to: base } : null;
}

// The oldest open PR from -> to, so repeated clicks never open a second one.
export function openPromotion(prs, pair = PROMOTE) {
  const open = (prs || []).filter((p) => p.state === "open" && p.head_branch === pair.from && p.base_branch === pair.to);
  return open.sort((a, b) => a.number - b.number)[0] || null;
}

const LISTED = 50;

// Title and body for a new promotion PR, listing the commits it carries (newest first, as compare
// returns them).
export function promotionPr(commits, pair = PROMOTE) {
  const list = commits || [];
  const lines = list.slice(0, LISTED).map((c) => `- ${String(c.sha || "").slice(0, 7)} ${c.summary || ""}`.trimEnd());
  if (list.length > LISTED) lines.push(`- … and ${list.length - LISTED} more`);
  return {
    head_branch: pair.from,
    base_branch: pair.to,
    title: `release: promote ${pair.from} to ${pair.to}`,
    body: lines.length ? `Promotes ${list.length} commit${list.length === 1 ? "" : "s"}:\n\n${lines.join("\n")}` : "",
  };
}
