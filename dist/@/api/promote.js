// One-click promotion: reuse the open from -> to PR or open one, then merge it.
// merge is a body from lib/merge.js mergeBody(), built after the user typed the base name.
// onStep({ step: "find" | "open" | "merge" | "done", pr, sha }) reports progress.

import { PROMOTE, openPromotion, promotionPr } from "../lib/promote.js";

export async function promote(api, repo, { merge, commits, pair = PROMOTE, onStep = () => {} }) {
  onStep({ step: "find", pr: null });
  let pr = openPromotion(await api.prs(repo, true), pair);
  if (!pr) {
    onStep({ step: "open", pr: null });
    pr = await api.createPr(repo, promotionPr(commits, pair));
  }
  // The merge body was made for pair.to; never send it to a PR with another base.
  if (pr.base_branch !== pair.to || pr.head_branch !== pair.from) throw new Error(`PR #${pr.number} is ${pr.head_branch} → ${pr.base_branch}, not ${pair.from} → ${pair.to}`);
  onStep({ step: "merge", pr: pr.number });
  const merged = await api.merge(repo, pr.number, merge);
  onStep({ step: "done", pr: pr.number, sha: merged?.merge_sha || null });
  return merged;
}
