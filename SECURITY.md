# Security

Please report a vulnerability privately through
[GitHub's private vulnerability reporting](https://github.com/jirathip-dev/anvil-ui/security/advisories/new), not
in a public issue. Include what you found, how to reproduce it, the release (`build-<sha7>` or `v0.x.y`, also in the
`.anvil-ui-release` file of an `anvil self-update --ui-dir` install) and the browser.

You get an answer within a week. Only the newest build of `main` gets fixes.

## The security model

anvil-ui is static files served by anvil for one owner and their agents on machines they control. It has no
server, account or secret of its own: what it can do is what anvil's API allows. Know what that means.

### Network: localhost or a private network only

- anvil-ui talks only to the anvil that serves it, on the same origin (`/api/v1`), and sends no credentials.
  It loads nothing from other hosts: no CDN, fonts, analytics or trackers.
- anvil's REST API has **no authentication**. Anyone who can open the UI can do what the UI does: read every
  repo, file and close issues, comment and merge pull requests.
- So serve it only on loopback (`anvil serve` binds `127.0.0.1:7781` by default) or on a private network you
  trust, such as a tailnet or a VPN restricted to your own devices. Never bind it to a public interface or put it
  behind a public reverse proxy. The same goes for `scripts/serve.mjs --bind 0.0.0.0:…`, the dev proxy.

### Branch protection

- Protection is enforced by anvil, not by the UI: each repo's `pre-receive` hook refuses force-pushes, deletions
  and direct pushes to protected branches, and a merge needs every required check to pass on the pull request's
  live head.
- anvil refuses a merge into `main` or `master` unless the request says `allow_main`. The UI sends it only after
  you type the base branch's name in the merge sheet; there is no setting or shortcut that skips the prompt, and
  no shortcut merges (`m` only opens the sheet).
- The UI shows checks and protection as anvil reports them; a hidden button is a convenience, not a guard.

### Untrusted content

- Issues, comments, commit messages, file contents and diffs can be written by agents or pulled from other
  remotes, so the UI treats them as hostile. Every value is escaped by the `html` template tag, markdown is
  rendered by a small allowlisting renderer, and links are limited to safe schemes. `scripts/check-ui.mjs` fails
  on raw HTML sinks (`innerHTML` outside `views/dom.js`, `eval`, `document.write`), and the tests render each view
  from hostile data against a tag and attribute allowlist.
- The browser keeps only preferences and the last repo list (`localStorage`) and unsent drafts (`sessionStorage`),
  all under `anvil.*`. The iOS and macOS apps keep the same repo list. It holds no token, issue text or code.
