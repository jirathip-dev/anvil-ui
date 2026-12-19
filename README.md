# anvil-ui

Fast, minimal local Git forge web UI served by `anvil serve --ui-dir ./dist`.

## Scope
- Repos dashboard (`/`)
- Pull Requests (`/{repo}/pulls`, `/{repo}/pulls/{n}`: conversation, unified/split diff, checks, protected merge)
- Issues (`/{repo}/issues`, `/{repo}/issues/{n}`: filters, markdown, comment thread, create/edit/close)
- Code browser (`/{repo}/tree/{ref}/{path}`, `/{repo}/blob/{ref}/{path}`, rendered `README.md`)
- Commits & Compare (`/{repo}/commits/{ref}`, `/{repo}/commit/{sha}`, `/{repo}/compare/{base}...{head}`)
- Branches & Mirrors (`/{repo}/branches`)

## Checks
```sh
./.gatekeeper/run check
```
