# anvil logo + installable PWA — Design (issue #13)

Status: **implemented; the logo is now G1** (issue #20, see [G1 app icon](g1-icon.md)). The five proposals below are
kept as history. Brand navy is `#152336`; the manifest colours and `theme-color` below were changed to it in #20.

To switch logos: put the chosen SVG in `assets/logo/anvil.svg`, redraw `dist/@/icon.svg` (the simplified favicon), then run `scripts/icons.sh`.

## Pick a logo

![5 logo proposals at 512, 180 iOS and 32/16 favicon](design/logo-proposals.png)

Sources: `docs/design/logos/*.svg`. Sheet source: `docs/design/logo-proposals.html`, rendered with headless Chrome.

| # | Proposal | 512 / 180 | 16px favicon | Note |
|---|---|---|---|---|
| 1 | classic anvil + spark | strong | anvil reads, spark becomes a dot | safest "forge" mark |
| 2 | anvil + git merge | strong, says "git forge" | merge glyph smears | most on-message for the product |
| 3 | brass anvil + hammer | warmest, closest to drover's palette | hammer smears | busiest of the five |
| 4 | monogram A | crisp | **best: still a clear A** | least pictorial |
| 5 | ember horizon | most atmospheric | glow is lost, flat anvil only | only one using a gradient |

**My pick: 1.** It's closest to the drover horse: one object, flat facets, one warm accent. It also reads at every size. Close second: **4** if favicon crispness matters most.

All five use drover's exact tile from drover-ui (its drover.svg logo): `#1e2939` slate (between the issue's `#1c2b39` and `#1f2a38`), 512 viewBox, `rx=112`. They also share drover's warm accents (`#e6dcbf` cream, `#c8995a` tan) plus amber `#f0a640` for sparks. Corner details such as proposal 1's embers reach past the centre 80% circle, so the maskable icon is a separate render with the art scaled to 80%.

## What the user gets

- **iPhone/iPad:** Safari → Share → Add to Home Screen gives an `anvil` icon. It opens full screen with no Safari bars. iOS draws its own status bar above the app header.
- **macOS:** Safari → File → Add to Dock, or Chrome's install button, gives a Dock app with its own window.
- **Android/desktop Chrome:** an install prompt. Long-pressing the icon shows two shortcuts: **Repos** (`/`) and **Activity** (`/?view=events`).
- **Browser tab:** the logo appears as the favicon. It is an SVG, so it stays sharp on any display.
- No offline mode. Without the server the app shows its normal "down" state.

## Chosen approach

**Files** (the impl stage writes the chosen logo into these; `N` is the pick):

| File | What |
|---|---|
| `assets/logo/anvil.svg` | master, rounded tile, same layout as drover-ui's drover.svg logo |
| `dist/@/icon.svg` | favicon: a hand-drawn crop of the master, with the anvil scaled up and the highlight and embers removed so it reads at 16px |
| `dist/@/icon-180.png` | apple-touch-icon |
| `dist/@/icon-192.png`, `dist/@/icon-512.png` | manifest icons |
| `dist/@/icon-maskable-512.png` | manifest maskable icon: the art at 80% on a full-bleed tile |
| `dist/@/manifest.webmanifest` | manifest |
| icons.sh in `scripts/` (new) | re-renders the PNGs from the master with the local headless Chrome. Dev-only, not part of the gate |

**Everything lives under `/@/`, not at the `dist/` root as the issue text says.** Anvil's `--ui-dir` serves real files before client routes. `@` can't appear in a repo name, but `.` and `-` can, so a repo named icon-180.png or manifest.webmanifest would be shadowed by a root-level file. `check-ui.mjs` already fails any `index.html` asset outside `/@/` (architecture.md §2, "Asset prefix"). I decided this myself because it's an in-scope detail.

**PNGs are full-bleed** (square, no rounded corners). iOS, macOS Safari, Android and Chrome on macOS each apply their own squircle mask. If the PNG were already rounded, iOS would show black corners. Only the SVG favicon keeps the rounded tile. Android's maskable crop can be a circle as small as the centre 80%, so `"maskable"` gets its own padded 512 PNG rather than reusing the `"any"` one. The gate rejects a maskable entry that shares a file with an `"any"` icon.

**Favicon at 16px:** if 1, 2, 3 or 5 is picked, `icon.svg` becomes a simplified crop with the anvil scaled up and small details removed. The master stays as drawn. Proposal 4 needs no crop.

**Manifest:**

```json
{
  "id": "/", "name": "anvil", "short_name": "anvil",
  "start_url": "/", "scope": "/", "display": "standalone",
  "background_color": "#161616", "theme_color": "#161616",
  "icons": [
    {"src": "/@/icon-192.png", "sizes": "192x192", "type": "image/png", "purpose": "any"},
    {"src": "/@/icon-512.png", "sizes": "512x512", "type": "image/png", "purpose": "any"},
    {"src": "/@/icon-maskable-512.png", "sizes": "512x512", "type": "image/png", "purpose": "maskable"},
    {"src": "/@/icon.svg", "sizes": "any", "type": "image/svg+xml", "purpose": "any"}
  ],
  "shortcuts": [
    {"name": "Repos", "url": "/", "icons": [{"src": "/@/icon-192.png", "sizes": "192x192"}]},
    {"name": "Activity", "url": "/?view=events", "icons": [{"src": "/@/icon-192.png", "sizes": "192x192"}]}
  ]
}
```

`#161616` is the `clean` dark background, so the launch splash doesn't flash white. Shortcuts can't name repos because the manifest is static.

**`index.html` head**, added next to the existing tags. The existing `theme-color` meta stays and `app.js` keeps updating it per scheme.

```html
<link rel="manifest" href="/@/manifest.webmanifest">
<link rel="icon" href="/@/icon.svg" type="image/svg+xml">
<link rel="icon" href="/@/icon-192.png" type="image/png" sizes="192x192">
<link rel="apple-touch-icon" href="/@/icon-180.png" sizes="180x180">
<meta name="mobile-web-app-capable" content="yes">
<meta name="apple-mobile-web-app-capable" content="yes">
<meta name="apple-mobile-web-app-title" content="anvil">
<meta name="apple-mobile-web-app-status-bar-style" content="default">
```

**Status bar is `default`, not `black-translucent`.** `black-translucent` draws white status-bar text over the page, which is unreadable on the light schemes (`paper`, `clean` in light mode), and iOS fixes the style at install, so it can't follow the scheme. The gate requires `default`. The header and the bars stuck under it (`nav` and `.fh`, on phone and wide layouts) still add `env(safe-area-inset-top)`, which is 0 when nothing draws under a bar. A test checks every sticky `top:` rule, including media-query overrides.

**Dev server:** `scripts/serve.mjs` adds `.webmanifest → application/manifest+json`. Anvil's `ui.rs` on `staging` already maps it, so no anvil change is needed.

**Service worker: none.** Current iOS, macOS Safari and Chrome install a site that has a manifest and icons without one. A caching worker would fight the `no-store` serving and the live stream, and would show stale forge data.

## Alternatives considered

- **Root paths as the issue wrote them** (icon-180.png and manifest.webmanifest directly in `dist/`): rejected. They shadow valid repo names and fail the existing gate.
- **A pass-through service worker** for older installability rules: rejected. It's extra code with no gain on the owner's devices. It's easy to add later if a target needs it.
- **An offline app shell:** rejected. The data is live, and the shell alone has nothing to show.
- **Commit only the SVG and rasterize at build time:** rejected. There is no build step, and iOS needs a PNG apple-touch-icon.
- **Rounded PNGs:** rejected because of the black corners on iOS (above).

## Risks

- **PNGs drift from the SVG.** The gate checks PNG presence and size from the IHDR header, not pixels. The new icons.sh is the one way to regenerate them, and the PR shows them inline.
- **Shortcuts are ignored by iOS and macOS Safari.** They are a Chrome/Edge/Android extra.
- **Installed web apps on iOS keep their own storage.** Prefs such as the scheme start fresh in the installed app.
- **Square corners on Windows/Linux Chrome**, because the PNGs are full-bleed. That's acceptable; the owner uses iOS and macOS.

## Open questions

1. **Which logo, 1–5?** Proposal 1 ships as the default. Switching later takes the three steps under Status.

Anvil itself could later use the same mark. That belongs to the anvil repo and isn't part of this issue.

## How acceptance will be checked

- **Gate:** `./.gatekeeper/run check` green. New checks in `check-ui.mjs`:
  - the manifest parses and `display` is `standalone`, with `start_url`/`scope` set to `/`
  - every icon `src` exists under `/@/`, and each PNG's IHDR width × height matches its `sizes`
  - `index.html` has `rel=manifest`, `rel=icon` and a 180×180 `rel=apple-touch-icon`
  - `assets/logo/anvil.svg` exists
- **Tests:** `ui.test.mjs` covers the same assertions, plus `serve.mjs` serving `/@/manifest.webmanifest` as `application/manifest+json`.
- **Headless:** run `playwright-core` + Chrome against `serve.mjs` with a stub upstream. CDP `Page.getInstallabilityErrors` must return none, and `Page.getAppManifest` must have no errors. This check is local only; no new dependency is committed.
- **Screenshots** in the PR: the iOS home-screen and favicon renders of the chosen icon.
- **Owner's phone (final acceptance):** Add to Home Screen on iPhone. Check the icon, that it launches full screen, and that the header clears the status bar.
