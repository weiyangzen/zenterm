# cmd/wsh/cmd/wshcmd-version.go
- source_path: `cmd/wsh/cmd/wshcmd-version.go`
- source_hash: `9745db84de3f2bfc06f6ffc82d2ee8304f625c3472f96731df58044942ab6d9e`
- disposition: clean_port → term:zenterm-sh
- depth: how

## What
`wsh version [-v] [--json]` prints the CLI version. The plain form is offline: it prints the compiled-in `wavebase.WaveVersion` with no RPC. The verbose and JSON forms set up RPC lazily, query `waveinfo` from the server (version, build time, client id, config/data dirs) and the update channel from the Electron route, and then print text or indented JSON.
Risk: verbose output exposes the client id and local data/config paths to anything that can run `wsh`, including remote shells.

## How
- Lazy authentication: RPC is only set up when verbose/JSON output needs server data, so `wsh version` works anywhere — evidence: `cmd/wsh/cmd/wshcmd-version.go:34`
- The RPC pre-run is invoked manually, not via `PreRunE`, which is what enables the offline path — evidence: `cmd/wsh/cmd/wshcmd-version.go:39`
- Two different peers are asked: the backend for build info, the Electron route for the update channel — evidence: `cmd/wsh/cmd/wshcmd-version.go:49`
- Machine-readable mode marshals a map to JSON (safe escaping, unlike `workspace list`) — evidence: `cmd/wsh/cmd/wshcmd-version.go:63`

## Zenterm mapping
- `zt version` is offline by default and prints the crate version and git hash. `zt version --server` queries `zenterm-srv` over `zenterm-rpc`. This version string is the key `zenterm-conn` checks before reinstalling the remote `musl` binary. No client id is emitted, since there is no telemetry.
