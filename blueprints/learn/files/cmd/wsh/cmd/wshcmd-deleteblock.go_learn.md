# cmd/wsh/cmd/wshcmd-deleteblock.go
- source_path: `cmd/wsh/cmd/wshcmd-deleteblock.go`
- source_hash: `8fc8d6c86cdb98f53fce7c94ed574ec8fe883319aa310fe8eadecd1355b600df`
- disposition: clean_port → term:zenterm-sh
- depth: how

## What
`wsh deleteblock [block-ref]` closes a block. The target comes from the positional argument, else `--block`, else `this` (the block the shell lives in). It resolves to a full ORef, checks that the object type is `block`, and sends `deleteblock` with a 2 s timeout. Side effect: destroys a block (and its terminal/process) in the GUI layout. There is no confirmation.

## How
- Target precedence: positional, then `--block`, then implicit `this`, via `resolveBlockArgWithOverride` — evidence: `cmd/wsh/cmd/wshcmd-deleteblock.go:35`
- Type guard: refuses ORefs that are not blocks (e.g. tab/workspace ids) so a resolver mistake cannot delete a tab — evidence: `cmd/wsh/cmd/wshcmd-deleteblock.go:39`
- Deletion is server-authoritative. The CLI only sends the block id — evidence: `cmd/wsh/cmd/wshcmd-deleteblock.go:45`

## Zenterm mapping
- `zt blocks close [ref]` keeps the same precedence and type guard. The server additionally refuses to close blocks outside the caller's own window/workspace unless the user passes `--force`, and a remote `zt` may close only blocks bound to its own connection.
