// Colour schemes use drover-ui's scheme JSON format. A file is either a single scheme
// ({"color-scheme", tokens}) or a pair ({format:1, schemes:{dark, light}}).

export const TOKENS = ["--bg", "--card", "--edge", "--line", "--scrim", "--fg", "--mute", "--l", "--link", "--g", "--a", "--r", "--p", "--c"];

// Choices offered in settings. "auto" is clean dark/light following the OS setting.
export const CHOICES = ["auto", "clean-dark", "clean-light", "github-dark", "paper"];

// Choice -> [file, variant]. variant is null for single-scheme files.
export function source(choice, prefersDark) {
  if (choice === "auto" || !CHOICES.includes(choice)) return ["clean", prefersDark ? "dark" : "light"];
  if (choice === "clean-dark") return ["clean", "dark"];
  if (choice === "clean-light") return ["clean", "light"];
  return [choice, null];
}

export function pick(json, variant) {
  const s = json && json.schemes ? json.schemes[variant || "dark"] : json;
  if (!s || typeof s.tokens !== "object") return null;
  return { colorScheme: s["color-scheme"] === "light" ? "light" : "dark", tokens: s.tokens };
}

// Only known token names and plain colour values make it into the CSS.
const COLOR = /^#[0-9a-fA-F]{3,8}$/;
export function css({ colorScheme, tokens }) {
  const decl = TOKENS.filter((k) => COLOR.test(tokens[k] ?? "")).map((k) => `${k}:${tokens[k]}`);
  return `:root{color-scheme:${colorScheme};${decl.join(";")}}`;
}

export const next = (choice) => CHOICES[(CHOICES.indexOf(choice) + 1) % CHOICES.length];
