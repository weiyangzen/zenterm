# pkg/util/procinfo/procinfo_linux.go
- source_path: `pkg/util/procinfo/procinfo_linux.go`
- source_hash: `444b5c4fd141a6312dc3b8959bd45dd0f49e0a2db9e1a2a5bd6f18b65e429d9f`
- disposition: harden_port → term:zenterm-pty
- depth: how

## What
The Linux `GetProcInfo`, pure Go with no syscalls beyond file reads. It parses `/proc/<pid>/stat` for pid, comm, state, ppid, utime, stime, num_threads and rss pages, and `/proc/<pid>/status` for the real uid. USER_HZ is assumed to be 100. Page size is cached at init with a 4096 fallback. The snapshot is unused.
A missing `/proc` entry maps to `ErrNotFound`. It does not read `/proc/<pid>/cwd`.
Risks: hard-coded USER_HZ (correct on mainstream kernels) and dependence on the stat field order.

## How
- comm-safe parsing: the comm field may contain spaces and parentheses, so it is taken between the first "(" and the last ")", and the remaining fields are split after that. evidence: `pkg/util/procinfo/procinfo_linux.go:50`, `pkg/util/procinfo/procinfo_linux.go:66`
- Field indexing is documented relative to the post-comm slice (state=rest[0], ppid=rest[1], utime=rest[11], stime=rest[12], threads=rest[17], rss=rest[21]), and short lines are rejected. evidence: `pkg/util/procinfo/procinfo_linux.go:75`, `pkg/util/procinfo/procinfo_linux.go:84`
- Per-field tolerance: each numeric parse failure leaves that field at -1 instead of failing the whole record. evidence: `pkg/util/procinfo/procinfo_linux.go:109`
- Vanish race: a stat that succeeds followed by a status file that is gone still yields `ErrNotFound`. evidence: `pkg/util/procinfo/procinfo_linux.go:42`
- Unit conversion: ticks / 100 gives seconds, and rss pages times page size gives bytes. evidence: `pkg/util/procinfo/procinfo_linux.go:17`, `pkg/util/procinfo/procinfo_linux.go:122`

## Zenterm mapping
- `zenterm-pty`'s Linux cwd fallback is `readlink("/proc/<fg_pgid>/cwd")`. It needs no unsafe; only the `tcgetpgrp` call stays in the shim. The comm parse trick is reused for showing the foreground process name in pane headers and CLI agent badges.
- `sysconf(_SC_CLK_TCK)` is used instead of assuming 100, if metrics are ported.
