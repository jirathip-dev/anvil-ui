# Contributing

Issues are welcome. Pull requests are by invitation: open an issue first, and a maintainer will ask for a PR
when one fits.

## Where development happens

Primary development runs on a local [anvil](https://github.com/jirathip-dev/anvil), with
[drover](https://github.com/jirathip-dev/drover) driving the agents that work the issues: branches, pull requests,
checks and merges all live there first. [GitHub](https://github.com/jirathip-dev/anvil-ui) is the public mirror
and the release channel: `staging` and `main` are mirrored to it (leak-scanned by `anvil mirror`), and its release
workflow publishes the `anvil-ui-dist.tar.gz` that `anvil self-update --ui-dir` installs. Issues opened on GitHub
are read and carried over.

## Run the gates locally

```sh
./.gatekeeper/run check
```

It runs every gate through the pinned [gatekeeper](https://github.com/jirathip-dev/gatekeeper), which fetches
itself (checked against the sha256 in `.gatekeeper/config.toml`): the core pack (actionlint, docs, hygiene against
a private-names list, and the duplication and test-ratio ratchets) and anvil-ui's own gate in
`.gatekeeper/gates/ui-checks.toml`, which runs `node scripts/check-ui.mjs` (syntax, the layer check in
`.drover/arch.toml`, the HTML-escaping lint, scheme and icon assets, and `dist/@/app.bundle.js` freshness) and
`node --test scripts/ui.test.mjs`. One gate runs alone with `--gate`, e.g. `./.gatekeeper/run check --gate local/ui-checks`;
`./.gatekeeper/run list` lists them. You need Node 22 or newer and nothing else: there is no `npm install`.

After editing any JS module under `dist/@/`, regenerate the committed single-file bundle before serving or testing:

```sh
node scripts/bundle-ui.mjs                              # rebuild dist/@/app.bundle.js from dist/@/app.js
node scripts/bundle-ui.mjs --check                      # verify dist/@/app.bundle.js matches the sources
node scripts/serve.mjs --upstream http://127.0.0.1:7781   # http://127.0.0.1:7790
```

## Pull requests

- Only when invited (see above). Open the PR against `staging`; `main` is reached by promotion.
- New behaviour comes with a test in `scripts/ui.test.mjs` that fails without it.
- Keep it zero-dependency: no npm packages, third-party bundler or transpiler. Source ES modules live under `dist/@/`
  and are concatenated into the committed `dist/@/app.bundle.js` by `node scripts/bundle-ui.mjs` (Node built-ins only;
  `scripts/check-ui.mjs` verifies the bundle matches the sources).
- Keep the layers in `.drover/arch.toml`: `lib` is pure, `api` only does HTTP, `store` holds state, `views`
  render with `html` and only `views/dom.js` touches the DOM, `app.js` wires them.
- Every value from the server goes through the `html` tag, which escapes it; no `innerHTML` with server data.
- Placeholders only in docs, tests and fixtures (`example.com`, `127.0.0.1`, `/home/user`): no real names,
  hostnames, tokens or keys.
- Note user-visible changes under `## [Unreleased]` in [CHANGELOG.md](CHANGELOG.md).

## Releasing a milestone

Every promotion to `main` publishes `build-<sha7>` by itself. For a `v0.x.y` milestone, which the owner picks:

1. Through a normal PR, set `version` under `[workspace.package]` in `Cargo.toml` (and refresh `Cargo.lock`), and turn
   the changelog's `## [Unreleased]` notes into a `## [0.x.y] - <date>` section.
2. Once that is promoted, tag the commit on `main` and push the tag to GitHub: `git tag v0.x.y <sha>`, then
   `git push <github-remote> v0.x.y`.

The release workflow refuses the tag if its commit is not on `main`, the crate version differs or the section is
missing (`scripts/release.sh check v0.x.y` runs the same checks on a checkout of the tag).

By contributing you agree your work is dual-licensed under MIT OR Apache-2.0.
