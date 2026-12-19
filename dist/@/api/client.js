// JSON over same-origin /api/v1. fetch is injected so tests don't need globals.

export class ApiError extends Error {
  constructor(status, message) {
    super(message);
    this.name = "ApiError";
    this.status = status;
  }
}

export function createClient(fetchImpl, base = "/api/v1") {
  return async function request(method, path, body, { signal } = {}) {
    const headers = { Accept: "application/json" };
    const init = { method, headers, signal };
    if (body !== undefined) {
      headers["Content-Type"] = "application/json";
      init.body = JSON.stringify(body);
    }
    let res;
    let text;
    try {
      res = await fetchImpl(base + path, init);
      text = await res.text();
    } catch (err) {
      if (err && err.name === "AbortError") throw err;
      throw new ApiError(0, "network error: anvil unreachable");
    }
    let data = null;
    if (text) {
      try {
        data = JSON.parse(text);
      } catch {
        data = null;
      }
    }
    if (!res.ok) {
      const msg = data && typeof data.error === "string" ? data.error : `${res.status} ${res.statusText || "error"}`.trim();
      throw new ApiError(res.status, msg);
    }
    if (data === null && text) throw new ApiError(res.status, "bad response: not json");
    return data;
  };
}
