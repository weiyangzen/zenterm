# cmd/wsh/cmd/wshcmd-blocks.go
- source_path: `cmd/wsh/cmd/wshcmd-blocks.go`
- source_hash: `7a064f1ab8127cf8d7cf4b1432fb4070a3e88cfb926bc97469e3538e729d8a62`
- disposition: clean_port → term:zenterm-sh
- depth: how

## What
`wsh blocks list|ls|get [--window id | --workspace id] [--tab id] [--view type] [--json] [--timeout ms]` enumerates blocks across workspaces. It lists every workspace (with window bindings), narrows the set by workspace or window (the two are mutually exclusive), then runs `blockslist` per workspace and filters client-side by tab and view. The view filter accepts aliases (`terminal`/`shell`/`console` for `term`, `browser`/`url` for `web`, `edit` for `preview`, and others), and unknown filter values are rejected up front. Results are sorted stably by (workspace, tab, block) and printed as JSON (including the full meta) or as a table whose CONTENT column depends on the view (file for preview, URL for web, cwd for term). Per-workspace failures are warnings, and it errors only when every workspace failed.
Risk: the JSON output exposes the full meta of every block in every workspace (cwds, files, URLs, commands) to any token holder.

## How
- Registration is idempotent: the command attaches to an existing `blocks` parent if another file created it, otherwise creates it (init order is independent) — evidence: `cmd/wsh/cmd/wshcmd-blocks.go:81`
- The filter enum is validated before any RPC, with a helpful list of accepted values — evidence: `cmd/wsh/cmd/wshcmd-blocks.go:102`
- Window is resolved to a workspace via the workspace list (one window, one workspace) — evidence: `cmd/wsh/cmd/wshcmd-blocks.go:130`
- Partial-failure semantics: warn per workspace, and error only if none succeeded — evidence: `cmd/wsh/cmd/wshcmd-blocks.go:189`
- Deterministic output order for scripting (stable sort on a composite key) — evidence: `cmd/wsh/cmd/wshcmd-blocks.go:197`
- View aliasing is centralized in one matcher — evidence: `cmd/wsh/cmd/wshcmd-blocks.go:259`
- The RPC timeout is user-tunable (default 5 s) for large sessions — evidence: `cmd/wsh/cmd/wshcmd-blocks.go:79`

## Zenterm mapping
- `zt blocks list` sends one RPC with server-side filtering by `(window|workspace, tab, kind)`, where `kind` is a typed enum (no alias strings on the wire, aliases only in the CLI parser). Output is sorted deterministically. `--json` emits a curated public shape, not the raw meta map.
- A remote `zt` sees only the blocks bound to its own connection. A local `zt` sees all blocks of the user, which PEERCRED guarantees is the same uid.
