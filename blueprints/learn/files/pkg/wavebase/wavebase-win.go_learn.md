# pkg/wavebase/wavebase-win.go
- source_path: `pkg/wavebase/wavebase-win.go`
- source_hash: `4854a157e8f87b7b6ee9b631f1a2180fe8f60b5c126be1ee3f77b6ce1cbf52f2`
- disposition: harden_port → plt:zenterm-config
- depth: how

## What
Windows implementation of the single-instance lock, using the third-party `go-filemutex` (LockFileEx under the hood) on `wave.lock` in the data dir. Same `FDLock` contract as the POSIX file: a non-blocking try-lock whose handle is closed to release. Errors are wrapped with the failing step. Side effects: creates the lock file, logs the path. Risks: none notable beyond advisory semantics; no explicit ACL on the file.

## How
- Uses a file-mutex abstraction instead of `flock`, since Windows has no flock — evidence: `pkg/wavebase/wavebase-win.go:20`
- Non-blocking `TryLock`; contention returns an error immediately rather than waiting — evidence: `pkg/wavebase/wavebase-win.go:24`
- Errors wrapped with step context (new vs trylock) for diagnosis — evidence: `pkg/wavebase/wavebase-win.go:22`
- Selected by the `windows` build tag, mirroring the POSIX file's interface — evidence: `pkg/wavebase/wavebase-win.go:4`

## Zenterm mapping
- zenterm targets macOS/Linux first; if Windows is added, the same single-instance lock is implemented with a cross-platform crate (`fs4`) behind the `zenterm-config` path API, plus a restrictive DACL on the data dir and named-pipe ACL instead of UDS perms.
