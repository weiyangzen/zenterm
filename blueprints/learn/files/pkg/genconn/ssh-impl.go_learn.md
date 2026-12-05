# pkg/genconn/ssh-impl.go
- source_path: `pkg/genconn/ssh-impl.go`
- source_hash: `f02651153d755a0c3639e2240bf3a9a00d655aa781285a9efa8957db67a969d6`
- disposition: harden_port → plt:zenterm-conn
- depth: how

## What
The SSH implementation of `genconn.ShellClient`. `SSHShellClient` wraps an `*ssh.Client`. Each `MakeProcessController` opens a new `ssh.Session` and returns an `SSHProcessController`, which runs `BuildShellCommand(spec)` via `session.Start`. Used by `remote.GetClientPlatform` and `remote.CpWshToRemote`. Each command costs one SSH channel.

## How
- The session is opened eagerly in the constructor, so channel exhaustion (sshd MaxSessions) shows up before Start. evidence: `pkg/genconn/ssh-impl.go:46`
- Single start: a mutex-guarded `started` flag rejects a second Start, and all pipe requests after Start fail. evidence: `pkg/genconn/ssh-impl.go:64`, `pkg/genconn/ssh-impl.go:105`
- Unpiped streams are safe: x/crypto discards nil stdout/stderr and gives nil stdin an immediate EOF, so a command cannot hang waiting on input. evidence: `pkg/genconn/ssh-impl.go:72`
- Wait is idempotent through `sync.Once` and caches the error. Kill closes the session (no signal is sent), which unblocks Wait. evidence: `pkg/genconn/ssh-impl.go:86`, `pkg/genconn/ssh-impl.go:93`

## Zenterm mapping
- The `zenterm-conn` russh `Channel` exec backend opens one channel per command and limits concurrency to stay under MaxSessions. Kill means channel close, with an optional `signal` request. The exit status is cached in a `OnceCell`.
