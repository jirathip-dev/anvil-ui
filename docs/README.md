# anvil-ui docs

The focused docs behind the [README](../README.md): how anvil-ui looks, how it is built, and how it installs.
They are reviewed in pull requests like the code; there is no separate wiki.

## Start here

- [Architecture](architecture.md): the zero-dependency ES-module layout and single-file bundle workflow, the layers in
  `.drover/arch.toml`, the router and the `/@/` asset prefix, the API contract with anvil, state and caching, and the tests.
- [Design](design.md): what each view shows on the phone and the desktop, with the mockups and screenshots of the
  built UI.
- [Logo and installable PWA](pwa.md): the logo proposals, the icons, the manifest and how to add anvil-ui to a
  Home Screen or the Dock.
- [G1 app icon](g1-icon.md): the approved G1 icon, the maskable and favicon renders, and the `#152336` navy.
- [Native iPhone & iPad app](../apple/README.md): the thin SwiftUI (`@Observable`) client over `anvil-ffi`,
  local tests, simulator builds, and TestFlight archiving.

## Design files

- [Mockups](design/mockups.html), rendered to the PNGs in [design/](design/), and screenshots of the built UI in
  [design/impl/](design/impl/).
- [Logo proposals](design/logo-proposals.html) and their sources in [design/logos/](design/logos/). The chosen logo
  is [assets/logo/anvil.svg](../assets/logo/anvil.svg).

## Elsewhere

- Every route and keyboard shortcut: the [README's tour](../README.md#a-short-tour) and `?` in the UI.
- Serving and self-update: anvil's own docs, in the anvil repository (`anvil serve --ui-dir`,
  `anvil self-update --ui-dir`).
- Contributing, security and changes: [CONTRIBUTING.md](../CONTRIBUTING.md), [SECURITY.md](../SECURITY.md),
  [CHANGELOG.md](../CHANGELOG.md).
