# cmd/wsh/cmd/wshcmd-run.go
- source_path: `cmd/wsh/cmd/wshcmd-run.go`
- source_hash: `5542b9a954bc20553495d222003de52842e6b2be49b22d1ab3ddad7c91b7772f`
- disposition: clean_port → term:zenterm-sh
- depth: how

## What
`wsh run [-m] [-x|-X] [--delay ms] [-p] [--cwd dir] [-a] (-c "shell string" | -- cmd args...)` runs a command in a **new terminal block** controlled by the `cmd` controller (not the interactive `shell` controller). It captures the caller's cwd (or `--cwd`, made absolute) and the caller's **whole environment**, then creates a block whose meta describes the command (`cmd`, `cmd:args`, `cmd:shell` when `-c` is used, run-once/run-on-start, clear-on-start unless `-a`, close-on-exit when `-x` (success only) or `-X` (always), with a delay) and whose `env` blockfile holds the NUL-separated environment. A remote shell's connection is inherited.
Risk: the full env, including `WAVETERM_JWT` and any secrets in the shell, is persisted as a blockfile in the server's store.

## How
- `--` handling scans raw `os.Args` instead of cobra's parsed args, so flags after `--` belong to the child command (with `TraverseChildren`) — evidence: `cmd/wsh/cmd/wshcmd-run.go:59`
- `-c` and `--` are mutually exclusive, and one of them is required — evidence: `cmd/wsh/cmd/wshcmd-run.go:70`
- The caller's cwd and environment are snapshotted so the command runs as if typed in the calling shell — evidence: `cmd/wsh/cmd/wshcmd-run.go:98`
- The env travels as a block *file* (NUL-terminated), not as meta, keeping large or binary-ish values out of the meta map — evidence: `cmd/wsh/cmd/wshcmd-run.go:145`
- Lifecycle is declarative: paused means no run-on-start, otherwise run-once plus run-on-start, and the close-on-exit policy has success-only and force variants — evidence: `cmd/wsh/cmd/wshcmd-run.go:116`
- The close delay is always recorded (default 2000 ms), so the user can see the final output before the block closes — evidence: `cmd/wsh/cmd/wshcmd-run.go:127`

## Zenterm mapping
- `zt run` creates a `zenterm-durable-job` command block with a typed `RunSpec{argv | shell_string, cwd, env, close_policy, delay}`. The env is filtered: `ZENTERM_*` session identifiers and an allow/deny list (`*TOKEN*`, `*SECRET*`, `AWS_*` by default) are stripped before it is stored, and it is kept in memory or `0600` storage only.
- argv is passed as a vector (no shell re-quoting). `-c` is the only path that invokes a shell.
