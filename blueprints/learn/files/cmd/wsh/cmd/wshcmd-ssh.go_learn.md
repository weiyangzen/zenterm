# cmd/wsh/cmd/wshcmd-ssh.go
- source_path: `cmd/wsh/cmd/wshcmd-ssh.go`
- source_hash: `74e537b92b4d859b62d96bfc311af50740c10f257012effb011005f565fbeaba`
- disposition: clean_port → term:zenterm-sh
- depth: how

## What
`wsh ssh [-i identity]... [-l login] [-p port] [-n] <target>` connects a terminal to a remote host. The target string is rewritten with any login/port overrides (`applySSHOverrides`, which parses with `remote.ParseOpts`). It then asks the server to establish the connection (`connconnect`, 60 s timeout, logging progress into the current block). Without `-n` it switches the current block by setting meta `connection=<target>` and clearing `cmd:cwd`, so the controller restarts the shell remotely. With `-n` it creates a new terminal block on that connection instead.
Bugs worth recording: the `connconnect` error is ignored, so auth failures surface only later via the block. In `-n` mode, when the caller is already remote, the new block's connection is overwritten with the caller's current connection, which silently discards the requested target.

## How
- Overrides parse into structured opts only when needed. A bare target passes through untouched — evidence: `cmd/wsh/cmd/wshcmd-ssh.go:113`
- Connecting is a server responsibility: identity files are passed as connection keywords and progress goes to the block log — evidence: `cmd/wsh/cmd/wshcmd-ssh.go:57`
- A long timeout (60 s) covers interactive auth/host-key prompts surfaced in the GUI — evidence: `cmd/wsh/cmd/wshcmd-ssh.go:64`
- The return value of the connect RPC is discarded (error swallowed) — evidence: `cmd/wsh/cmd/wshcmd-ssh.go:64`
- In-place switch is declarative: set `connection` and null out `cmd:cwd` so a stale local path is not reused remotely — evidence: `cmd/wsh/cmd/wshcmd-ssh.go:101`
- In new-block mode the caller's `RpcContext.Conn` overrides the requested target (bug) — evidence: `cmd/wsh/cmd/wshcmd-ssh.go:79`

## Zenterm mapping
- `zt ssh <target>` sends a typed `Connect{host, user, port, identity_files}` to `zenterm-conn`, which uses `russh` with **strict `known_hosts`** (no TOFU auto-accept; unknown keys need GUI confirmation). Connect errors are returned and give a non-zero exit.
- In-place switching keeps the "declare the connection, clear the cwd" semantics. `--new` always uses the requested target (regression test for the upstream override bug). Identity file paths are resolved on the local side only and never sent to remote `zt`.
