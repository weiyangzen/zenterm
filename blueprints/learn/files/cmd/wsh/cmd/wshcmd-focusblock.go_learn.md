# cmd/wsh/cmd/wshcmd-focusblock.go
- source_path: `cmd/wsh/cmd/wshcmd-focusblock.go`
- source_hash: `e9d8badd15538b3b472d0e96f4a9f80d8f8107285086b07e911feea9afc47089`
- disposition: clean_port → term:zenterm-sh
- depth: how

## What
`wsh focusblock [-b ref]` moves keyboard focus to a block in the current tab. It requires `WAVETERM_TABID`, resolves the block via the global `--block` flag (default `this`), and sends `setblockfocus` routed to `tab:<tabid>`. The tab's frontend peer handles it, not the backend. Side effect: a UI focus change.

## How
- Takes no positional arguments. The target comes only from the global `-b` flag — evidence: `cmd/wsh/cmd/wshcmd-focusblock.go:18`
- Hard requirement on the tab env var, with an actionable error message — evidence: `cmd/wsh/cmd/wshcmd-focusblock.go:32`
- Route-addressed RPC (`tab:<id>`), so the router delivers the command to the frontend that owns that tab — evidence: `cmd/wsh/cmd/wshcmd-focusblock.go:42`
- 2 s timeout bounds the wait when the tab is not open — evidence: `cmd/wsh/cmd/wshcmd-focusblock.go:45`

## Zenterm mapping
- `zt focus [ref]` sends a `FocusBlock` command over `zenterm-rpc` to the GPUI window that owns the tab, which `zenterm-wps` addresses by `(window, tab)`. The tab is derived from the authenticated block identity on the server, not from a client env var, so a process cannot focus another workspace by setting a fake tab id.
