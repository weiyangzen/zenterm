# cmd/wsh/cmd/wshcmd-editor.go
- source_path: `cmd/wsh/cmd/wshcmd-editor.go`
- source_hash: `29494393872eb45c40ca96ca33cf9a950c2dcd4ba855f2373f64f0d2f4ac83e2`
- disposition: clean_port → term:zenterm-sh
- depth: how

## What
`wsh editor <file> [-m]` opens a file in an editable preview block and blocks until the user closes it, so it can serve as `$EDITOR` / `GIT_EDITOR`. It absolutizes and stats the path, creates a `preview` block with `edit=true` (inheriting the remote connection when there is one), subscribes to `blockclose` scoped to that block's ORef, and waits on a channel closed by the event handler.
Risks: there is no timeout or signal handling (Ctrl-C kills `wsh` but leaves the block open). The not-exist check compares an error with `==` against `fs.ErrNotExist`, which never matches a wrapped error, so missing files report a generic stat error.

## How
- Exactly one argument. Arity errors print help and return an error — evidence: `cmd/wsh/cmd/wshcmd-editor.go:37`
- Pre-flight existence check before a block is created (no editor opens on a typo path) — evidence: `cmd/wsh/cmd/wshcmd-editor.go:50`
- The listener is registered before subscribing, which avoids missing a close that happens immediately — evidence: `cmd/wsh/cmd/wshcmd-editor.go:83`
- The event subscription is scoped to the single block ORef, so the server only pushes the relevant close — evidence: `cmd/wsh/cmd/wshcmd-editor.go:88`
- Blocking-editor semantics: the process waits on the done channel indefinitely — evidence: `cmd/wsh/cmd/wshcmd-editor.go:89`

## Zenterm mapping
- `zt edit <file>` keeps the blocking `$EDITOR` contract. It subscribes to `BlockClosed{block}` on `zenterm-wps` before the create is acknowledged, handles SIGINT/SIGHUP by closing the editor block, and exits 0 only when the save/close succeeded.
- The file is opened in the native code editor block over the same connection (local, or remote via `zenterm-conn` SFTP), not in a web preview.
