# pkg/shellexec/conninterface.go
- source_path: `pkg/shellexec/conninterface.go`
- source_hash: `5b8c07390767c6cc31d30f7b14a83f5829260bec3afa31e2b3e467219890145a`
- disposition: harden_port → term:zenterm-pty
- depth: how

## What
Defines `ConnInterface`, the transport-neutral process handle used by `ShellProc`: Kill, KillGraceful, Wait, Start, ExitCode, ExitSignal, std pipes and SetSize, plus the embedded `pty.Pty` read/write/close. There are three implementations:
- `CmdWrap`: a local `exec.Cmd` with a creack PTY.
- `SessionWrap`: an x/crypto/ssh `Session` with a pipe-backed fake PTY.
- `WslCmdWrap`: a WSL command.
Graceful kill on local unix sends SIGHUP for interactive shells and SIGTERM for commands, then force-kills after a timeout. On Windows it kills immediately. SSH sessions just close. WSL sends an interrupt, then kills.
Risks: all wrappers use value receivers, so `WaitErr` written inside `Wait()` lands on a copy. `SessionWrap.ExitCode()` and `ExitSignal()` read a field that is never set, which likely makes remote exit codes come out as -1.

## How
- Signal choice by role: an interactive shell gets SIGHUP (the convention for "terminal went away", so shells forward it to jobs) and a plain command gets SIGTERM. A force-kill goroutine runs after the grace period if the process is still alive. evidence: `pkg/shellexec/conninterface.go:97`, `pkg/shellexec/conninterface.go:102`
- Wait is once-guarded per wrapper with a shared `*sync.Once`, so double waits are safe. But the receiver is a value, so the stored `WaitErr` is not visible to later copies. evidence: `pkg/shellexec/conninterface.go:57`, `pkg/shellexec/conninterface.go:193`
- Remote exit status comes from the `ssh.ExitError` signal and status. Exit code -1 means unknown. evidence: `pkg/shellexec/conninterface.go:172`, `pkg/shellexec/conninterface.go:184`
- SSH resize maps to an RFC 4254 `window-change` request. Local resize uses the `TIOCSWINSZ` ioctl via `pty.Setsize`. evidence: `pkg/shellexec/conninterface.go:224`, `pkg/shellexec/conninterface.go:136`
- Start closes any `ExtraFiles` after fork, so inherited fds do not leak in the parent. evidence: `pkg/shellexec/conninterface.go:113`
- WSL has no resize: `SetSize` does nothing (comment: no pty to manage). evidence: `pkg/shellexec/conninterface.go:262`

## Zenterm mapping
- `zenterm-pty::PtyHandle` is a trait with `&self`/`&mut self` methods (no copy semantics). Exit status lives in a shared `Arc<OnceLock<ExitStatus>>`, which removes the lost-`WaitErr` bug. Remote exit codes come from russh `exit-status` / `exit-signal` channel requests.
- The SIGHUP-vs-SIGTERM policy and the grace-then-SIGKILL timer carry over. Signals go to the foreground process group (`tcgetpgrp`) inside the audited unsafe shim.
