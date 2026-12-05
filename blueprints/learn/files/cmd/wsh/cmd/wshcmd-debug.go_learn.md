# cmd/wsh/cmd/wshcmd-debug.go
- source_path: `cmd/wsh/cmd/wshcmd-debug.go`
- source_hash: `199ad3036fc9d224bda71e946f58deae3defdadc3dfd52bbca2136899dd01ffc`
- disposition: clean_port → term:zenterm-sh
- depth: how

## What
Hidden `wsh debug` command group. It has two children: `debug block`, which dumps `blockinfo` for the resolved block as indented JSON, and `debug send-telemetry`, which forces a telemetry flush. The parent uses `PersistentPreRunE`, so the RPC setup runs once for every child. Developer-only.

## How
- Persistent pre-run on the parent: every debug child inherits authenticated RPC setup — evidence: `cmd/wsh/cmd/wshcmd-debug.go:16`
- `debug block` resolves the target via the global `--block` (default `this`) and prints the server's view of it — evidence: `cmd/wsh/cmd/wshcmd-debug.go:46`
- A telemetry trigger is reachable from any shell (a privacy-relevant surface) — evidence: `cmd/wsh/cmd/wshcmd-debug.go:41`

## Zenterm mapping
- Telemetry is dropped (DEC-03). Block introspection becomes `zt blocks info [ref] --json` (typed, documented), and there is no hidden debug tree in the release binary. Debug verbs, if needed, sit behind a `debug` cargo feature that release builds exclude, to stay within the `<= 6 MB` budget.
