# anvil-ui

Fast, minimal local Git forge web UI served by `anvil serve --ui-dir ./dist`.

## Scope
- Repos dashboard (`/`)
- Pull Requests (`/{repo}/pulls`, `/{repo}/pulls/{n}`: conversation, unified/split diff, checks, protected merge)
- Issues (`/{repo}/issues`, `/{repo}/issues/{n}`: filters, markdown, comment thread, create/edit/close)
- Code browser (`/{repo}/tree/{ref}/{path}`, `/{repo}/blob/{ref}/{path}`, rendered `README.md`)
- Commits & Compare (`/{repo}/commits/{ref}`, `/{repo}/commit/{sha}`, `/{repo}/compare/{base}...{head}`)
- Branches (`/{repo}/branches`)
- Code & file search (`/` or ⌘K modal, `/{repo}/search?q=`, `/?view=search&q=` across all repos)

Code, Commits, Compare and branch details need Anvil's read-only git-browse API (anvil PR #6). The UI detects it at load and hides those views when the server doesn't have it. Search also needs Anvil's search API (anvil #13); without it the search page says so. Mirror status waits on Anvil too.

## Run
```sh
anvil serve --ui-dir ./dist                                   # once Anvil has --ui-dir
node scripts/serve.mjs --bind 0.0.0.0:7790 --upstream http://127.0.0.1:7781   # dev: proxies an existing anvil serve
```
Zero build: `dist/` is what the browser loads. No npm packages.

## Checks
```sh
./.gatekeeper/run check
```
