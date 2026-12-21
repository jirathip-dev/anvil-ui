#!/usr/bin/env node
// Dev server for anvil-ui (Node built-ins only, not shipped in dist/). Serves dist/ with the same
// SPA fallback as `anvil serve --ui-dir`, and proxies /api, /git and /mcp (SSE included) to Anvil.
//
//   node scripts/serve.mjs [--bind 127.0.0.1:7790] [--upstream http://127.0.0.1:7781] [--dist dist]
//
// Use --bind 0.0.0.0:7790 to open it from a phone on the same network.

import http from "node:http";
import fs from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

const TYPES = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".mjs": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".wasm": "application/wasm",
  ".json": "application/json",
  ".webmanifest": "application/manifest+json",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".ico": "image/x-icon",
  ".txt": "text/plain; charset=utf-8",
};

export const isBackend = (p) => /^\/(api|git|mcp)(\/|$)/.test(p);

// URL path -> file under root, or null if it could escape root.
export function assetPath(root, urlPath) {
  let decoded;
  try {
    decoded = decodeURIComponent(urlPath);
  } catch {
    return null;
  }
  const segs = decoded.split("/").filter(Boolean);
  if (segs.some((s) => s === "." || s === ".." || s.includes("\\") || s.includes("\0") || s.includes(":"))) return null;
  return path.join(root, ...segs);
}

async function readInside(root, file) {
  try {
    const realRoot = await fs.realpath(root);
    const real = await fs.realpath(file);
    if (real !== realRoot && !real.startsWith(realRoot + path.sep)) return null;
    const st = await fs.stat(real);
    if (!st.isFile()) return null;
    return { body: await fs.readFile(real), type: TYPES[path.extname(real).toLowerCase()] || "application/octet-stream" };
  } catch {
    return null;
  }
}

// Only origin-form request targets ("/path?query"). "//host/x" or "/\\host/x" would make
// new URL(target, base) switch hosts, so the proxy could be aimed anywhere.
export const isOriginForm = (u) => typeof u === "string" && /^\/(?![\/\\])/.test(u);

// Upstream origin + the request's own path and query; the request never picks the host.
export const proxyTarget = (upstream, reqUrl) => {
  const u = new URL(reqUrl, "http://x");
  return new URL(u.pathname + u.search, new URL(upstream).origin);
};

function proxy(req, res, upstream) {
  const target = proxyTarget(upstream, req.url);
  const headers = { ...req.headers, host: target.host };
  const up = http.request(target, { method: req.method, headers }, (ur) => {
    res.writeHead(ur.statusCode || 502, ur.headers);
    ur.pipe(res);
  });
  up.on("error", (err) => {
    if (!res.headersSent) res.writeHead(502, { "content-type": "application/json" });
    res.end(JSON.stringify({ error: `anvil unreachable at ${upstream}: ${err.code || err.message}` }));
  });
  // Client went away (e.g. closed an SSE stream): drop the upstream request too.
  res.on("close", () => up.destroy());
  req.pipe(up);
}

export function createServer({ dist, upstream }) {
  return http.createServer(async (req, res) => {
    if (!isOriginForm(req.url)) {
      res.writeHead(400, { "content-type": "text/plain; charset=utf-8" }).end("bad request target");
      return undefined;
    }
    const urlPath = new URL(req.url, "http://x").pathname;
    if (isBackend(urlPath)) return proxy(req, res, upstream);
    if (req.method !== "GET" && req.method !== "HEAD") {
      res.writeHead(405).end();
      return undefined;
    }
    const file = assetPath(dist, urlPath);
    let found = file ? await readInside(dist, file) : null;
    // Missing assets under /@/ are real 404s; any other path is a client route.
    if (!found && !urlPath.startsWith("/@/")) found = await readInside(dist, path.join(dist, "index.html"));
    if (!found) {
      res.writeHead(404, { "content-type": "text/plain; charset=utf-8" }).end("not found");
      return undefined;
    }
    res.writeHead(200, { "content-type": found.type, "cache-control": "no-store", "x-content-type-options": "nosniff" });
    res.end(req.method === "HEAD" ? undefined : found.body);
    return undefined;
  });
}

function args(argv) {
  const out = { bind: "127.0.0.1:7790", upstream: "http://127.0.0.1:7781", dist: "dist" };
  for (let i = 0; i < argv.length; i += 2) {
    const k = argv[i].replace(/^--/, "");
    if (!(k in out) || argv[i + 1] === undefined) throw new Error(`usage: serve.mjs [--bind host:port] [--upstream url] [--dist dir] (bad ${argv[i]})`);
    out[k] = argv[i + 1];
  }
  return out;
}

if (process.argv[1] && fileURLToPath(import.meta.url) === path.resolve(process.argv[1])) {
  const o = args(process.argv.slice(2));
  const i = o.bind.lastIndexOf(":");
  const host = o.bind.slice(0, i);
  const port = Number(o.bind.slice(i + 1));
  createServer({ dist: path.resolve(o.dist), upstream: o.upstream }).listen(port, host, () => {
    console.log(`anvil-ui on http://${o.bind} -> ${o.upstream}`);
  });
}
