# pkg/wavebase/wavebase-posix.go
- source_path: `pkg/wavebase/wavebase-posix.go`
- source_hash: `c3929ebc95fa02b89dce8ff8e713e7ab9e70d420d7ed0d87f7822e43f07fdbb5`
- disposition: harden_port → plt:zenterm-config
- depth: how

## What
Non-Windows implementation of the single-instance lock. `AcquireWaveLock` opens (creating if needed) `wave.lock` in the data dir and takes a non-blocking exclusive `flock`. The returned file handle is the lock token; closing it (or process exit) releases the lock. Caller (main-server) exits if the lock is held, preventing two wavesrv processes from sharing one SQLite store and socket. Side effects: creates the lock file, logs its path. Risks: advisory lock only; relies on the data dir being private.

## How
- Lock file opened read-write, created with mode 0600 — evidence: `pkg/wavebase/wavebase-posix.go:20`
- Exclusive non-blocking `flock` (fail fast instead of waiting behind a running instance) — evidence: `pkg/wavebase/wavebase-posix.go:24`
- On lock failure the fd is closed before returning the error, so no descriptor leaks — evidence: `pkg/wavebase/wavebase-posix.go:26`
- The `*os.File` itself satisfies the `FDLock` interface (`Close`), keeping the API identical to the Windows variant — evidence: `pkg/wavebase/wavebase-posix.go:29`
- Build-tag split selects this file on every non-Windows OS — evidence: `pkg/wavebase/wavebase-posix.go:4`

## Zenterm mapping
- `zenterm-config` (or `zenterm-srv` startup) keeps a single-instance `flock` on `<data>/zenterm.lock` created 0600 inside the 0700 data dir, held for daemon lifetime.
- Lock acquisition happens before UDS bind and SQLite open, so a second instance never unlinks the live socket; use `fs4`/`rustix` flock (no `unsafe` in our crate).
