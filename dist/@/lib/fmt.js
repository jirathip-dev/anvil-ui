// Formatting helpers. Anvil timestamps are Unix seconds.

export function ago(ts, nowSecs) {
  if (!Number.isFinite(ts) || ts <= 0) return "";
  const d = Math.max(0, Math.floor(nowSecs - ts));
  if (d < 60) return "now";
  if (d < 3600) return `${Math.floor(d / 60)}m`;
  if (d < 86400) return `${Math.floor(d / 3600)}h`;
  if (d < 86400 * 30) return `${Math.floor(d / 86400)}d`;
  if (d < 86400 * 365) return `${Math.floor(d / (86400 * 30))}mo`;
  return `${Math.floor(d / (86400 * 365))}y`;
}

export const shortSha = (sha) => String(sha ?? "").slice(0, 7);

export const plural = (n, one, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;

export const count = (n) => Number(n || 0).toLocaleString("en-US");

export function size(bytes) {
  const b = Number(bytes);
  if (!Number.isFinite(b) || b < 0) return "";
  if (b < 1024) return `${b} B`;
  if (b < 1024 * 1024) return `${(b / 1024).toFixed(1)} KB`;
  return `${(b / (1024 * 1024)).toFixed(1)} MB`;
}

// "2026-12-19" in UTC, for grouping commit lists by day.
export const day = (ts) => new Date(ts * 1000).toISOString().slice(0, 10);
