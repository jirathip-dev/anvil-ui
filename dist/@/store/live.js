// Anvil's /api/v1/stream: SSE event "update" with data "init" (on connect) or "tick" (after any
// write). State drives the header dot: live | retry | down | off.

const CLOSED = 2;

export function createLive({ EventSourceImpl, url = "/api/v1/stream", onUpdate, onState, timers, maxBackoff = 30000 }) {
  let es = null;
  let state = "off";
  let backoff = 1000;
  let timer = null;
  let stopped = true;

  const set = (s) => {
    if (s === state) return;
    state = s;
    onState?.(s);
  };

  function connect() {
    timer = null;
    if (stopped) return;
    es = new EventSourceImpl(url);
    es.addEventListener("open", () => {
      backoff = 1000;
      set("live");
    });
    es.addEventListener("update", (ev) => {
      set("live");
      onUpdate?.(ev.data === "init" ? "init" : "tick");
    });
    es.addEventListener("error", () => {
      if (es.readyState === CLOSED) {
        es.close();
        es = null;
        set("down");
        timer = timers.set(connect, backoff);
        backoff = Math.min(backoff * 2, maxBackoff);
      } else {
        set("retry");
      }
    });
  }

  return {
    start() {
      if (!stopped) return;
      stopped = false;
      set("retry");
      connect();
    },
    stop() {
      stopped = true;
      if (timer !== null) timers.clear(timer);
      timer = null;
      es?.close();
      es = null;
      set("off");
    },
    state: () => state,
  };
}
