# pkg/jobmanager/jobmanager_unix.go
- source_path: `pkg/jobmanager/jobmanager_unix.go`
- source_hash: `ea88605fb6d3a14b6e3c52e841165dfc1654d3aca34d99f9bf83f8bfa746fd20`
- disposition: harden_port → term:zenterm-durable-job
- depth: how

## What
The unix `daemonize` implementation for the remote job manager. It detaches the already-running process from its SSH session instead of double-forking: `setsid` gives it a new session with no controlling tty, stdin is pointed at `/dev/null`, and stdout/stderr go to a per-job log file (0600, in a 0700 dir). The Go logger moves to that file, the owning client id is logged, and SIGHUP is ignored.
Called from `SetupJobManager` after the ready handshake. Risks: there is no fork, so this assumes the launcher already backgrounded the process. The log file holds job metadata.

## How
- Session detach: `unix.Setsid` drops the controlling terminal, so closing the SSH session does not send SIGHUP to the manager. evidence: `pkg/jobmanager/jobmanager_unix.go:21`
- Std streams rebound with dup2: stdin from `/dev/null`, stdout and stderr to the job log. Writes to the dead SSH pipes can no longer raise SIGPIPE. evidence: `pkg/jobmanager/jobmanager_unix.go:30`, `pkg/jobmanager/jobmanager_unix.go:47`
- Owner-only logs: directory 0700, file 0600 in append mode. evidence: `pkg/jobmanager/jobmanager_unix.go:38`, `pkg/jobmanager/jobmanager_unix.go:43`
- Belt and braces: SIGHUP is explicitly ignored after setsid. evidence: `pkg/jobmanager/jobmanager_unix.go:60`

## Zenterm mapping
- The `zt jobmanager` remote daemon calls the same sequence through `zenterm-pty`'s audited shim (`setsid`, `dup2`). The child PTY session for the shell is created separately, so the manager itself never gets a controlling tty.
- Logs are 0600 and redacted (no env, no tokens), with size-capped rotation. The log path lives under the per-uid runtime dir that the socket uses.
