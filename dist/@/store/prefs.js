// Settings in localStorage under "anvil.*". Each value goes through a schema, so a missing or
// corrupt value falls back to its default. There is deliberately no setting for allow_main.

import { CHOICES } from "../lib/scheme.js";

const int = (min, max) => (v) => {
  const n = Number(v);
  return Number.isInteger(n) && n >= min && n <= max ? n : undefined;
};
const oneOf = (...xs) => (v) => (xs.includes(v) ? v : undefined);

export const SCHEMA = {
  scheme: { def: "auto", parse: oneOf(...CHOICES) },
  diff: { def: "unified", parse: oneOf("unified", "split") },
  collapse: { def: 400, parse: int(20, 100000) },
  actor: { def: "ui", parse: (v) => (typeof v === "string" && /^[\w.@/ -]{1,64}$/.test(v.trim()) ? v.trim() : undefined) },
  debounce: { def: 300, parse: int(0, 5000) },
  // ms to wait after the last keystroke before searching.
  searchDelay: { def: 200, parse: int(0, 5000) },
  cache: { def: 200, parse: int(20, 5000) },
  idle: { def: 5, parse: int(0, 1440) },
};

export function createPrefs(storage) {
  const read = (k) => {
    let raw;
    try {
      raw = storage?.getItem(`anvil.${k}`);
    } catch {
      raw = null;
    }
    if (raw === null || raw === undefined) return SCHEMA[k].def;
    let v;
    try {
      v = JSON.parse(raw);
    } catch {
      v = raw;
    }
    const parsed = SCHEMA[k].parse(v);
    return parsed === undefined ? SCHEMA[k].def : parsed;
  };
  return {
    get: (k) => {
      if (!(k in SCHEMA)) throw new Error(`unknown pref ${k}`);
      return read(k);
    },
    set(k, v) {
      if (!(k in SCHEMA)) throw new Error(`unknown pref ${k}`);
      const parsed = SCHEMA[k].parse(v);
      if (parsed === undefined) return false;
      try {
        storage?.setItem(`anvil.${k}`, JSON.stringify(parsed));
      } catch {
        return false;
      }
      return true;
    },
    all: () => Object.fromEntries(Object.keys(SCHEMA).map((k) => [k, read(k)])),
  };
}
