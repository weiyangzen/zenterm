# pkg/jobmanager/jobcmd.go
- source_path: `pkg/jobmanager/jobcmd.go`
- source_hash: `a5e7742075da13f91c68361b20baf6f20e58d2c2f88afbe52ba444e5c6fdf965`
- disposition: harden_port → term:zenterm-durable-job
- depth: how

## What
The PTY-owning child process inside the remote job manager. `MakeJobCmd` validates the term size (0 becomes 25x80, negative is an error) and builds an `exec.Cmd`. The env is exactly the provided map: the manager's own env is not inherited when a map is given. It starts the command under a creack PTY with `StartWithSize`, marks the master fd close-on-exec, and begins `waitForProcess`.
When the process exits, the code records exit code or signal, error and timestamp under a lock, then notifies the attached client (`sendJobExited`). `HandleInput` decodes base64 input into the PTY, sends named signals, and resizes. `TerminateByClosingPtyMaster` hangs up the session by closing the master.
Risks: input handling holds the lock across PTY writes (noted in a TODO). The exact-env policy can drop the PATH or HOME the shell expects.

## How
- Exit classification: WaitStatus is split into a signal name, an exit code, or "invalid status". An exit code of nil means killed by signal. evidence: `pkg/jobmanager/jobcmd.go:86`
- Exit notification happens asynchronously after state is recorded, so a reconnecting client can also fetch it later via `GetExitInfo` in PrepareConnect. evidence: `pkg/jobmanager/jobcmd.go:109`, `pkg/jobmanager/jobcmd.go:137`
- Master fd is close-on-exec, so other processes the manager spawns do not inherit the PTY master (which would keep the session alive or let them read it). evidence: `pkg/jobmanager/jobcmd.go:66`
- Resize is a no-op when the size is unchanged, which avoids SIGWINCH storms on reattach. evidence: `pkg/jobmanager/jobcmd.go:159`
- Hangup via master close: closing the PTY master delivers SIGHUP to the session the way a real terminal disconnect does. It is guarded so it runs only once. evidence: `pkg/jobmanager/jobcmd.go:220`
- Explicit env: when an env map is given, `cmd.Env` is built only from that map. evidence: `pkg/jobmanager/jobcmd.go:56`

## Zenterm mapping
- `zenterm-durable-job` holds the exit-state record and the input, signal and resize dispatch (safe Rust). The actual `openpty`, `ioctl(TIOCSWINSZ)`, `FD_CLOEXEC` and `kill` calls live in `zenterm-pty`'s audited unsafe shim.
- Input goes through a single-consumer channel so no lock is held across writes. The env starts from a minimal allowlist (HOME, USER, SHELL, PATH, LANG, TERM) plus the explicit additions, instead of all-or-nothing.
