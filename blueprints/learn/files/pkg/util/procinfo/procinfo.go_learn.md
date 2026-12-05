# pkg/util/procinfo/procinfo.go
- source_path: `pkg/util/procinfo/procinfo.go`
- source_hash: `88de22bbd8a605187d0c0ec327da6978bd5d3443a018f89c85271119ceff71af`
- disposition: harden_port → term:zenterm-pty
- depth: why

## What
The platform-neutral part of a small process-inspection package: the `ProcInfo` record (pid, ppid, command, status, cumulative user and system CPU seconds, RSS bytes, uid, thread count), the `ErrNotFound` sentinel, and the Linux one-letter state → name table.
The per-OS files implement `MakeGlobalSnapshot()` and `GetProcInfo(ctx, snap, pid)`. Its only consumer is the remote process-viewer widget (`pkg/wshrpc/wshremote/processviewer.go`), which lists processes with CPU and memory usage.
Important for zenterm: this package does not read process cwd. WaveTerm has no OS-level cwd fallback at all. Terminal cwd comes only from OSC 7 sent by the integration scripts; the frontend then sets `cmd:cwd` and `shell:hascurcwd=true`. Without integration, cwd stays stale.
Risks: none at runtime. -1 sentinels must be handled by callers.

## How
- Explicit unavailable sentinel: CPU, RSS and thread fields are -1 when the OS denies access (for example another user's process), so a "0%" reading is never confused with "unknown". evidence: `pkg/util/procinfo/procinfo.go:30`
- Cumulative counters, not rates: callers must diff two samples over a known interval, which keeps the package stateless. evidence: `pkg/util/procinfo/procinfo.go:28`
- A single not-found sentinel lets callers treat races (process exited between list and query) as "skip", not as a failure. evidence: `pkg/util/procinfo/procinfo.go:9`
- Status normalisation: the Linux state letters map to stable words used across OSes. evidence: `pkg/util/procinfo/procinfo.go:12`
- The cwd signal lives elsewhere: `shell:hascurcwd` is set only by the frontend OSC 7 handler, never from procinfo. evidence: `frontend/app/view/term/osc-handlers.ts:271`

## Why
### Stateless per-pid query plus optional global snapshot
- driver: Windows can only enumerate processes cheaply in one Toolhelp snapshot, while Linux and macOS can query a single pid directly.
- alternatives: a gopsutil-style API that hides the snapshot. Worse because listing N processes on Windows would then cost N snapshots.
- tradeoff: an opaque `any` snapshot parameter that is nil on unix and required on Windows, so it is weakly typed.
- significance: the API shape follows the most expensive platform's natural primitive. A Rust port should use a typed `Snapshot` trait instead of `any`.
- level: I (likely because `MakeGlobalSnapshot` returns nil on darwin/linux `pkg/util/procinfo/procinfo_linux.go:29` but builds a Toolhelp snapshot on Windows `pkg/util/procinfo/procinfo_windows.go:46`)

### Process metrics only; cwd left to shell integration
- driver: WaveTerm's cwd model trusts OSC 7 from its own rc scripts and treats remote hosts uniformly through wsh. Local `/proc` or `proc_pidinfo` cwd would not work for SSH panes anyway.
- alternatives: poll the PTY foreground process cwd (`tcgetpgrp` → `/proc/<pid>/cwd` or `PROC_PIDVNODEPATHINFO`). That is better for panes without integration (tmux, where the scripts turn themselves off; plain `sh`; failed wsh install), but local-only.
- tradeoff: no polling cost, but cwd is wrong in every integration-less pane.
- significance: this is the gap zenterm closes. If the hot-CWD files panel follows cwd, a missing fallback means a stale panel in tmux and nested shells.
- level: I (likely because no Go code reads process cwd: procinfo has only task-info and stat fields, `pkg/util/procinfo/procinfo_darwin.go:21`, and `ShellHasCurCwd` is written only from the OSC 7 handler)

## Zenterm mapping
- `zenterm-pty` adds `fg_cwd(pty)`: `tcgetpgrp(master)` gives the foreground pgid, then macOS `proc_pidinfo(PROC_PIDVNODEPATHINFO)` or Linux `readlink /proc/<pid>/cwd`. All FFI sits in the audited unsafe shim with `// SAFETY:` notes. `zenterm-cwd` polls it only while `shell:hascurcwd == false` and stops once OSC 7 is confirmed.
- The process-viewer metrics (`ProcInfo`) are a separate, lower-priority port for side widgets, using a typed snapshot trait.
