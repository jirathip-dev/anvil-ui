// The only way to build a merge request body. `allow_main: true` is produced only when the user has
// typed the protected base branch name exactly. api/anvil.js refuses bodies not made here.

const made = new WeakSet();

// Mirrors anvil core service.rs merge_pr: only these base names are protected.
export const isProtected = (base) => base === "main" || base === "master";

export function mergeBody({ base, typed = "", actor }) {
  const body = isProtected(base) ? (typed === base ? { allow_main: true } : null) : {};
  if (!body) return null;
  if (actor) body.actor = actor;
  Object.freeze(body);
  made.add(body);
  return body;
}

export const isMergeBody = (b) => typeof b === "object" && b !== null && made.has(b);
