# cmd/wsh/cmd/wshcmd-term.go
- source_path: `cmd/wsh/cmd/wshcmd-term.go`
- source_hash: `b6f60bc4264352d56e1c9d50dc4ade719b7ad466ee1f5518358f86cd03613a75`
- disposition: clean_port → term:zenterm-sh
- depth: how

## What
`wsh term [dir] [-m]` opens a new terminal block in the current tab, rooted at a directory. The directory is the argument (with `~` expanded) or the process cwd, made absolute. The block meta is `view=term`, `cmd:cwd=<abs>`, `controller=shell`, and when the calling shell is on a remote connection (`RpcContext.Conn`), the new terminal inherits that connection. It prints the new ORef.
This is the CLI side of "open a terminal here", and the CWD source must be the caller's real location.

## How
- CWD resolution: argument with home expansion, else `os.Getwd`, always made absolute before it is sent — evidence: `cmd/wsh/cmd/wshcmd-term.go:41`
- The path is absolutized client-side, because the server cannot know the client's cwd — evidence: `cmd/wsh/cmd/wshcmd-term.go:54`
- Connection inheritance: a remote shell spawns a remote terminal on the same host — evidence: `cmd/wsh/cmd/wshcmd-term.go:69`
- The controller is chosen declaratively via meta (`shell`), and the block controller does the spawning — evidence: `cmd/wsh/cmd/wshcmd-term.go:67`

## Zenterm mapping
- `zt term [dir]` sends `(cwd, connection)`, where the connection comes from the authenticated channel identity (UDS means local, a `russh` channel means its host) rather than a client-supplied claim. The server also feeds this as a high-confidence signal into `zenterm-cwd` (hot-CWD bus), honoring the zero-`~/` rule.
