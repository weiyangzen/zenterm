# pkg/shellexec
- folder: `pkg/shellexec`

## What
The mechanism layer that turns "start a shell or command for this block on this connection" into a running process handle.
- `shellexec.go`: the five spawn paths (local PTY, SSH with and without wsh, WSL with and without wsh, remote durable job), per-shell integration injection, swap-token export, the Snap/PAM XDG repair and the cwd fallback.
- `conninterface.go`: the `ConnInterface` abstraction with `CmdWrap` (local), `SessionWrap` (SSH) and `WslCmdWrap`, which covers graceful kill, wait, exit code and signal, and resize.

## How
- All transports return the same `ShellProc{Cmd: ConnInterface, DoneCh, WaitErr}`. evidence: `pkg/shellexec/shellexec.go:49`, `pkg/shellexec/conninterface.go:22`
- Integration is injected per shell type at spawn: `--rcfile`, `ZDOTDIR`, `-C source`, `-File`. evidence: `pkg/shellexec/shellexec.go:599`
- Remote SSH sessions are adapted to the PTY interface through os.Pipe pairs. evidence: `pkg/shellexec/shellexec.go:120`
- The durable path produces no handle. It returns a jobId from jobcontroller. evidence: `pkg/shellexec/shellexec.go:575`

## Why
### Transport polymorphism at the process-handle level
- driver: controllers need read, write, resize, kill and wait regardless of whether the process is local, behind SSH, or inside WSL.
- alternatives: transport-specific controllers. Worse because the lifecycle logic would be duplicated.
- tradeoff: lowest common denominator behaviour (no graceful SSH kill, no WSL resize), and value-receiver wrappers lose `WaitErr`.
- significance: the interface boundary is what later allowed the durable-job transport. Zenterm's `PtyHandle` trait plays the same role.
- level: I (likely because of the interface definition `pkg/shellexec/conninterface.go:22` and the identical return shape across Start* functions)

### shellexec depends on shellutil, not the other way round
- driver: shellutil (rc files, quoting, shell detection) is also used by wsh on remote hosts (`InstallRcFiles`), where shellexec's SSH and PTY code is irrelevant.
- alternatives: put rc and quoting in shellexec. Worse because the wsh binary would pull in spawn logic.
- tradeoff: the integration contract (dir names, the `WAVETERM_SWAPTOKEN` name) is split across two packages.
- significance: the shell knowledge base is the shared bottom layer for local and remote binaries, and spawning lives in the server only.
- level: I (likely because shellexec imports shellutil `pkg/shellexec/shellexec.go:28` and remote rc install goes through wshutil, `pkg/wshrpc/wshremote/wshremote.go:93`)

## Zenterm mapping
- `zenterm-pty` provides `PtySpawner` and the `PtyHandle` trait. The local backend is the only `unsafe` (openpty/fork/ioctl with `// SAFETY:` notes), the SSH backend uses a russh channel through `zenterm-conn`, and WSL is Tier-2.
- `zenterm-shell-integration` stays the lower layer shared with `zt`. Secrets (swap token) are never logged, which fixes upstream's Info-level token logging.
