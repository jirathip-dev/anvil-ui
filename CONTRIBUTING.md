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
`.drover/arch.toml`, the HTML-escaping lint, scheme and icon assets) and `node --test scripts/ui.test.mjs`. One
gate runs alone with `--gate`, e.g. `./.gatekeeper/run check --gate local/ui-checks`; `./.gatekeeper/run list`
lists them. You need Node 22 or newer and nothing else: there is no `npm install`.

To see a change, serve `dist/` against a running anvil:

```sh
node scripts/serve.mjs --upstream http://127.0.0.1:7781   # http://127.0.0.1:7790
```

## Pull requests

- Only when invited (see above). Open the PR against `staging`; `main` is reached by promotion.
- New behaviour comes with a test in `scripts/ui.test.mjs` that fails without it.
- Keep it zero-build: no npm packages, bundler or transpiler. Files in `dist/` are what the browser loads.
- Keep the layers in `.drover/arch.toml`: `lib` is pure, `api` only does HTTP, `store` holds state, `views`
  render with `html` and only `views/dom.js` touches the DOM, `app.js` wires them.
- Every value from the server goes through the `html` tag, which escapes it; no `innerHTML` with server data.
- Placeholders only in docs, tests and fixtures (`example.com`, `127.0.0.1`, `/home/user`): no real names,
  hostnames, tokens or keys.
- Note user-visible changes under `## [Unreleased]` in [CHANGELOG.md](CHANGELOG.md).

By contributing you agree your work is dual-licensed under MIT OR Apache-2.0.
