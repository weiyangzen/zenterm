# pkg/util/procinfo
- folder: `pkg/util/procinfo`

## What
Cross-platform per-process metrics for the remote process-viewer widget: ppid, command, status, CPU seconds, RSS, uid and threads.
- `procinfo.go`: the shared types and sentinels.
- `procinfo_darwin.go`: sysctl plus `proc_pidinfo(PROC_PIDTASKINFO)` through purego.
- `procinfo_linux.go`: `/proc/<pid>/stat` and `/proc/<pid>/status`.
- `procinfo_windows.go`: a Toolhelp snapshot plus `GetProcessTimes` and `GetProcessMemoryInfo`.
It does not provide cwd. WaveTerm has no OS process-cwd fallback, and terminal cwd comes only from OSC 7.

## How
- Common API with per-OS files selected by Go filename suffix build constraints. evidence: `pkg/util/procinfo/procinfo_darwin.go:74`, `pkg/util/procinfo/procinfo_linux.go:35`, `pkg/util/procinfo/procinfo_windows.go:82`
- The snapshot parameter is used only by Windows, and unix returns nil. evidence: `pkg/util/procinfo/procinfo_linux.go:29`, `pkg/util/procinfo/procinfo_windows.go:46`
- Unavailable fields are -1, and a vanished process is `ErrNotFound`. evidence: `pkg/util/procinfo/procinfo.go:30`, `pkg/util/procinfo/procinfo.go:9`
- The sole consumer is the process viewer. evidence: `pkg/wshrpc/wshremote/processviewer.go:272`

## Why
### Leaf utility with no WaveTerm imports
- driver: it runs inside the remote `wsh` (process viewer on SSH hosts), so it must be dependency-free and cross-compilable.
- alternatives: gopsutil, which is already a dependency elsewhere (jobmanager uses it for create time). Worse because it is heavier and its per-call overhead is higher than one Windows snapshot.
- tradeoff: three hand-written OS backends, including unsafe FFI on darwin and Windows.
- significance: OS introspection is isolated in one leaf folder, which is the same quarantine idea as zenterm's unsafe allowlist.
- level: I (likely because the package has no waveterm imports and darwin uses purego to avoid cgo `pkg/util/procinfo/procinfo_darwin.go:13`)

### Cwd deliberately absent
- driver: the cwd strategy is shell-integration-first and uniform across local and remote hosts.
- alternatives: add `PROC_PIDVNODEPATHINFO` / `/proc/<pid>/cwd` here. That is better for integration-less panes (tmux, where the scripts turn themselves off, or a failed wsh install).
- tradeoff: zero polling, but stale cwd without OSC 7.
- significance: this is the gap zenterm's foreground-process cwd fallback fills.
- level: I (likely because `ProcInfo` has no cwd field `pkg/util/procinfo/procinfo.go:32` and `shell:hascurcwd` is set only by the OSC 7 handler)

## Zenterm mapping
- `zenterm-pty` absorbs the OS shims (one of the two crates allowed `unsafe`) and adds `fg_cwd`: `tcgetpgrp`, then `proc_pidinfo(PROC_PIDVNODEPATHINFO)` or `readlink /proc/<pid>/cwd`. `zenterm-cwd` polls it only while `shell:hascurcwd == false`.
- Process-viewer metrics are a later side-widget port behind a typed `ProcSnapshot` trait.
