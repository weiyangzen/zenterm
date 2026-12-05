# cmd/wsh/cmd/wshcmd-wsl.go
- source_path: `cmd/wsh/cmd/wshcmd-wsl.go`
- source_hash: `d4b183b826b225974780ebc8fb7d4ef6318922cd557d0181b03a66a95fd09049`
- disposition: clean_port → term:zenterm-sh
- depth: how

## What
`wsh wsl [-d distro]` switches the current terminal block's connection to a local WSL distribution. Without `-d` it asks the host for the default distro, normalizes the name to a `wsl://` connection URI, and sets block meta `connection=<uri>` on the block id taken from the JWT rpc context. The block controller then restarts the shell on that connection. Windows-only in practice.

## How
- Default distro discovery is delegated to the host via RPC — evidence: `cmd/wsh/cmd/wshcmd-wsl.go:39`
- Connection names are scheme-prefixed URIs (`wsl://`), the same namespace as ssh connections — evidence: `cmd/wsh/cmd/wshcmd-wsl.go:44`
- Targets its own block via `RpcContext.BlockId` from the token, not via `--block` — evidence: `cmd/wsh/cmd/wshcmd-wsl.go:47`
- Switching connection is just a meta write. The controller reacts to the meta change (declarative control) — evidence: `cmd/wsh/cmd/wshcmd-wsl.go:57`

## Zenterm mapping
- Dropped: zenterm ships macOS + Linux only, so there is no WSL. The pattern of switching a connection by declaring it in block state and letting the controller reconcile carries over to `zt ssh` (see `wshcmd-ssh.go` note).
