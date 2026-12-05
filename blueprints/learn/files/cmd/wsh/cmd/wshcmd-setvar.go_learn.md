# cmd/wsh/cmd/wshcmd-setvar.go
- source_path: `cmd/wsh/cmd/wshcmd-setvar.go`
- source_hash: `dd03969d8b5d5ce8ef3bf2fbabe048f61331eac748a1b7968add75743a0d0c74`
- disposition: clean_port → term:zenterm-sh
- depth: how

## What
`wsh setvar [--varfile f] [-l] [-r] KEY=VALUE...` stores small string variables in a server-side "var file" (default `var`) attached to a zone. The zone is the client-global object by default, or the current block with `-l`/`--local`, or anything given via `--block`. With `-r` the arguments are keys to delete. Each variable is one `setvar` RPC (2 s timeout). The whole command stops at the first failure, so a partial write is possible. Together with `getvar` this gives shells a persistent cross-session KV store.
Bug: the scope default checks `getVarLocal` (the getvar flag) instead of `setVarLocal`, so `setvar -l` still writes to the client scope.

## How
- Splits on the first equals sign only, so values may contain equals signs. Empty keys are rejected — evidence: `cmd/wsh/cmd/wshcmd-setvar.go:48`
- Scope selection by pseudo-ref: `client` (global) or `this` (block), resolved by the server like any other id — evidence: `cmd/wsh/cmd/wshcmd-setvar.go:65`
- The scope check reads the wrong flag variable (`getVarLocal`) — evidence: `cmd/wsh/cmd/wshcmd-setvar.go:66`
- One RPC per key, sequential, fail-fast. Not atomic across keys — evidence: `cmd/wsh/cmd/wshcmd-setvar.go:95`
- Removal is a flag on the same RPC, not a separate verb — evidence: `cmd/wsh/cmd/wshcmd-setvar.go:88`

## Zenterm mapping
- If kept (low priority), `zt var set` sends one batched `SetVars{scope, entries}` RPC, applied atomically in `zenterm-store`. The scope is an explicit enum (`global` | `block`), not a magic string. The local flag bug becomes a typed-arg unit test.
