# cmd/wsh/cmd/wshcmd-workspace.go
- source_path: `cmd/wsh/cmd/wshcmd-workspace.go`
- source_hash: `d3e1d1985c2bf28d804457dfe3214dfa99bfc0cadd05e6910fed76e430a08150`
- disposition: clean_port → term:zenterm-sh
- depth: how

## What
`wsh workspace list` prints every open workspace (window id, workspace id, name, icon, color) as JSON-looking text. The parent `workspace` command has no action of its own and only groups subcommands. Data comes from `workspacelistall` with a 2 s timeout.
Risk: the JSON is assembled with format strings and no escaping, so a workspace name containing a double quote or backslash produces invalid JSON (or injected fields) for scripts that parse it. It errors to stderr but exits 0.

## How
- Command-group pattern: a parent verb with no RunE, plus a `list` child — evidence: `cmd/wsh/cmd/wshcmd-workspace.go:19`
- A single RPC returns window-workspace pairs. The CLI only formats them — evidence: `cmd/wsh/cmd/wshcmd-workspace.go:31`
- The output is hand-built JSON via printf with no string escaping (correctness/injection weakness) — evidence: `cmd/wsh/cmd/wshcmd-workspace.go:41`
- Failure prints to stderr from `Run`, so the exit status stays 0 — evidence: `cmd/wsh/cmd/wshcmd-workspace.go:33`

## Zenterm mapping
- `zt workspace list [--json]` serializes with `serde_json`. Human-readable output is the default and sanitizes control characters, and errors produce a non-zero exit. The workspace model comes from `zenterm-workspace` via a typed RPC.
