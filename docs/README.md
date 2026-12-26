# anvil-ui docs

The focused docs behind the [README](../README.md): how anvil-ui looks, how it is built, and how it installs.
They are reviewed in pull requests like the code; there is no separate wiki.

## Start here

- [Client parity](parity.md) describes the current web, GPUI and Apple review workflow.
- [Architecture](architecture.md) covers the Rust client, Leptos build, router and Anvil API.
- [Original design](design.md) preserves the early layouts, mockups and screenshots.
- [Logo, app icons and installing](pwa.md) covers the icon on each platform and how to change it.
- [Native iPhone & iPad app](../apple/README.md): the thin SwiftUI (`@Observable`) client over `anvil-ffi`,
  local tests, simulator builds, and TestFlight archiving.

## Original design files

- [Mockups](design/mockups.html), rendered to the PNGs in [design/](design/), and screenshots of the built UI in
  [design/impl/](design/impl/).

## Elsewhere

- Every route and keyboard shortcut: the [README's tour](../README.md#a-short-tour) and `?` in the UI.
- Serving and self-update: anvil's own docs, in the anvil repository (`anvil serve --ui-dir`,
  `anvil self-update --ui-dir`).
- Contributing, security and changes: [CONTRIBUTING.md](../CONTRIBUTING.md), [SECURITY.md](../SECURITY.md),
  [CHANGELOG.md](../CHANGELOG.md).
