# pkg/util/procinfo/procinfo_darwin.go
- source_path: `pkg/util/procinfo/procinfo_darwin.go`
- source_hash: `27c18409a02f56108c942b769d249eaca678bd67e0150ccb637d13657919ef41`
- disposition: harden_port → term:zenterm-pty
- depth: how

## What
The macOS `GetProcInfo`. Core fields (pid, ppid, comm, uid) come from the `kern.proc.pid` sysctl (`SysctlKinfoProc`). CPU times, RSS and thread count come from `proc_pidinfo(PROC_PIDTASKINFO)` in libSystem, called without cgo through purego (`Dlopen` + `RegisterLibFunc`). CPU ticks are mach absolute time and are converted to nanoseconds with `mach_timebase_info` (numer/denom).
Library init happens once (`sync.Once`), and an init error is cached. The snapshot is unused (nil).
Risks: unsafe pointer passing into a dlopen'd C function, and a hand-mirrored struct layout that must match the `proc_info.h` field order exactly.

## How
- ESRCH from sysctl maps to `ErrNotFound`, so callers can tell a vanished process from a real error. evidence: `pkg/util/procinfo/procinfo_darwin.go:77`
- Partial success: if task info fails (for example permission denied on another user's process), the core fields are still returned with -1 sentinels. evidence: `pkg/util/procinfo/procinfo_darwin.go:90`, `pkg/util/procinfo/procinfo_darwin.go:94`
- cgo-free FFI via purego, with a lazy one-time dlopen of `/usr/lib/libSystem.B.dylib` and symbol binding. evidence: `pkg/util/procinfo/procinfo_darwin.go:106`
- Timebase sanity: denom=0 is rejected, and the scale factor is cached for converting to seconds. evidence: `pkg/util/procinfo/procinfo_darwin.go:123`
- ABI guard: the return value of `proc_pidinfo` must equal `sizeof(procTaskInfo)`, so a short read is an error. This catches struct-layout drift. evidence: `pkg/util/procinfo/procinfo_darwin.go:149`
- Struct mirrors the C layout, with a comment insisting on exact field order. evidence: `pkg/util/procinfo/procinfo_darwin.go:31`

## Zenterm mapping
- `zenterm-pty` (one of only two crates allowed `unsafe`) calls `proc_pidinfo` through `libc`/`libproc` bindings rather than dlopen, keeping the size-equality ABI check, with a `// SAFETY:` note on buffer size and alignment.
- Zenterm adds the `PROC_PIDVNODEPATHINFO` flavor for the foreground-process cwd fallback, which WaveTerm never used.
