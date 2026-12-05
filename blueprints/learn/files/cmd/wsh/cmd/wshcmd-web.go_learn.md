# cmd/wsh/cmd/wshcmd-web.go
- source_path: `cmd/wsh/cmd/wshcmd-web.go`
- source_hash: `c0a5be5911ee0fe10ba01614a0028ac4f5715fcd877d4858d118bf0bdc0e8e3b`
- disposition: clean_port → term:zenterm-sh
- depth: how

## What
`wsh web` command group (RPC setup in a persistent pre-run). `web open <url> [-m] [-r ref]` creates a `web` (embedded browser) block for the URL, or replaces an existing block in place with `-r` (create action `replace` on a target block id). Combining `-r` and `-m` is rejected. The hidden `web get [--inner] [--all] [--json] <css-selector>` checks that the target block is a web view and asks the Electron process to run a DOM selector query in that webview, returning the outer or inner HTML of the matches (5 s timeout). In effect this is scripted scraping of a live, possibly logged-in page.
Risk: `web get` exposes page DOM (including authenticated content) to any token holder, and `web open` takes any URL scheme without validation.

## How
- Replace-in-place is a create-block action with a target id, not a delete followed by a create, which keeps the layout slot — evidence: `cmd/wsh/cmd/wshcmd-web.go:132`
- Conflicting flags are rejected early — evidence: `cmd/wsh/cmd/wshcmd-web.go:111`
- The selector query requires a web view, checked via `blockinfo` before routing — evidence: `cmd/wsh/cmd/wshcmd-web.go:64`
- DOM access is routed to the Electron peer, which owns the webview, with tab and workspace ids for addressing — evidence: `cmd/wsh/cmd/wshcmd-web.go:77`
- No URL validation in `open`: the raw argument becomes block meta — evidence: `cmd/wsh/cmd/wshcmd-web.go:125`

## Zenterm mapping
- Dropped. Zenterm has no embedded web view (zero-JS, DEC-03 cuts webview), so `zt web` is not implemented. URLs go to the system browser after scheme allowlisting (`http`/`https`), and DOM scraping has no equivalent.
