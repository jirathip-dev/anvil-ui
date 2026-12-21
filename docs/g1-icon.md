# G1 app icon — Design (issue #20)

Status: **implemented.** Target branch: `staging`. Logo approved by the owner: **G1 (Clean Git Merge +
Hearth)**, the full-bleed suite-family icon shared with Drover, Beacon and Shed.

In short: swap in the G1 master, re-render the four PNGs with `scripts/icons.sh` on the new `#152336` navy, draw a
simpler favicon, and change the manifest and `index.html` colours. No app code changes.

![G1 at every output size: master, iOS, maskable options, favicon](design/g1-preview.png)

## What the user gets

- **Home Screen / Dock / Android launcher:** the G1 icon, edge to edge. The OS applies its own corner mask.
- **README and docs:** the master with rounded corners (`rx=112` clip), as before.
- **Browser tab:** a simplified G1: navy tile, bold gold merge mark, flat anvil, one hearth glow.
- **Android splash and the instant before the colour scheme loads:** navy `#152336` instead of `#161616`. Once the
  scheme loads, `app.js` still sets the `theme-color` meta to the scheme's `--bg`, so the browser bar keeps matching
  the page.

## Chosen approach

| File | Change |
|---|---|
| `assets/logo/anvil.svg` | replaced with the approved G1 SVG, byte for byte (`<title>Anvil</title>`, `clipPath id="tile"` with `rx="112"`) |
| `scripts/icons.sh` | background `#1e2939` → `#152336`; maskable render gets the two-tone background below; header comment updated |
| `dist/@/icon-180.png`, `icon-192.png`, `icon-512.png`, `icon-maskable-512.png` | re-rendered by `scripts/icons.sh` |
| `dist/@/icon.svg` | the simplified favicon, from the draft in `docs/design/logos/g1-favicon.svg` |
| `dist/@/manifest.webmanifest` | `theme_color` and `background_color` → `#152336` |
| `dist/index.html` | `<meta name="theme-color">` → `#152336` |
| `docs/pwa.md`, `docs/README.md`, `CHANGELOG.md` | point at G1 and the new navy; the #13 proposals stay as history |
| `scripts/check-ui.mjs` | the PWA and asset integrity guards below (historical JS unit suite was retired in #59) |

**Full-bleed PNGs.** Unchanged mechanism: `icons.sh` rewrites `rx="112"` to `rx="0"` and screenshots the square art.
G1's art already fills the square (sky, floor band, glow), so the 180/192/512 PNGs need no padding.

**Maskable: 80% art on a two-tone background (option B in the preview).** G1 can't go into the maskable slot
unscaled: the horn tip (x=24) and the top merge ring sit outside Android's centre 80% safe circle, so a circle mask
cuts them (preview, top right). Scaled to 80%, everything fits. On a flat navy page that leaves a navy strip under the
floor band, so the picture looks framed (option A). Option B fills the page with sky navy down to the floor line and
the floor colours below it (`#3a4c61` edge, `#253242` floor), so the scaled art blends into its margin. This is one
CSS `linear-gradient` in the maskable HTML that `icons.sh` already writes, with stops derived from the 80% scale
(floor line at 51.2 + 424 × 0.8 ≈ 390px).

**Favicon.** The master at 16/32px turns to mush: thin 18-unit merge strokes, four glow rings, coal and embers
(preview, bottom left). The draft keeps the parts that read: the navy tile with `rx=112`, one `#a53f30` hearth glow,
a three-facet anvil (light top face, body, base), and the merge mark with strokes of 40 and rings of 30. It drops
the coal arch, the embers, the highlight ellipse and the extra glow rings. The merge mark stays hollow-ringed at 32px
and becomes a gold glyph at 16px. Colours come only from G1's palette.

**Colour.** `#152336` everywhere the issue lists. App chrome (`--bg #161616` and the schemes) is untouched: that's
the product theme, not the brand tile.

## Alternatives considered

- **Maskable unscaled (full-bleed art as is):** rejected; the circle mask cuts the horn and the top ring.
- **Maskable at 80% on flat navy (option A):** works, but the empty strip under the floor looks like a framed photo.
- **A separate hand-made maskable SVG** with the art scaled inside full-bleed background layers: the cleanest result,
  but it's a second master to keep in sync. Option B gets nearly the same look from the one master.
- **Favicon = the master unchanged:** rejected; unreadable at 16px (preview).
- **Drop the `app.js` theme-color override so the bar stays navy:** rejected; the bar would clash with the light
  schemes, and the issue doesn't ask for it.

## Risks

- **PNGs drift from the master.** The gate checks PNG sizes only. New guard (below) reads the corner pixel.
- **The `rx="112"` sed silently stops matching** if the master is reformatted, and the PNGs get rounded corners
  (black corners on iOS). New guard: the test asserts the master contains exactly one `rx="112"`.
- **Gradient stops off by a pixel** in the maskable render would show a thin seam. Checked by eye in the PR
  screenshots at 512.
- **Installed PWAs cache their icon.** iOS keeps the old icon until it's removed and re-added to the Home Screen.

## Open questions

None blocking. The favicon draft and maskable option B are in-scope details; I picked them. If the owner wants the
favicon closer to the master (e.g. keep the coal arch), it's a one-file change to `dist/@/icon.svg`.

## How acceptance will be checked

| Criterion | Check |
|---|---|
| master, favicon and 4 PNGs show G1 | `diff` of `assets/logo/anvil.svg` against the issue's SVG; new test decodes `icon-512.png` and `icon-maskable-512.png` with `zlib` and asserts the top-left pixel is opaque `#152336` (full-bleed, new navy, really re-rendered); PR shows the PNGs and favicon inline |
| `#152336` in manifest, `index.html`, `icons.sh` | new test: manifest `theme_color`/`background_color`, the `theme-color` meta, the master's tile fill and the `icons.sh` background are all the same colour, so they can't drift apart again |
| tests and gate pass | `cargo nextest run --workspace`, `node scripts/check-ui.mjs`, and `./.gatekeeper/run check`, all green |
| it looks right | headless screenshots of the 180 PNG under an iOS mask, the maskable PNG under a circle mask, and the favicon at 16/32 on dark and light tabs; final check on the owner's phone (remove and re-add to the Home Screen) |
