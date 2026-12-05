# pkg/wavebase
- folder: `pkg/wavebase`
- depth: why

## What
Lowest-level wavesrv package: the env/paths contract and platform probes. `wavebase.go` holds env-var names and caches, well-known file and socket names, dir creation (0700), home expansion, locale and OS/version detection, remote path conventions. `wavebase-posix.go` and `wavebase-win.go` provide the single-instance lock (`flock` vs file mutex) behind one `FDLock` interface. Imported by almost every other package (config, store, RPC, secret store, remote).

## How
- Electron passes config/data dirs via env; wavesrv caches then unsets them — evidence: `pkg/wavebase/wavebase.go:90`
- Directories created 0700 but existing ones are not permission-checked — evidence: `pkg/wavebase/wavebase.go:270`
- Fixed IPC socket name under the data dir — evidence: `pkg/wavebase/wavebase.go:182`
- Single-instance lock: exclusive non-blocking `flock` on a 0600 lock file — evidence: `pkg/wavebase/wavebase-posix.go:24`
- Windows variant swaps the mechanism behind the same interface via build tags — evidence: `pkg/wavebase/wavebase-win.go:4`

## Why
### A dependency-free base package at the bottom of the graph
- driver: every package needs paths and version info; keeping them in a leaf avoids import cycles.
- alternatives: put paths in `wconfig` — worse because `wconfig` itself depends on `wps` and would cycle with low-level packages.
- tradeoff: the package becomes a grab bag (locale, OS probes, remote job paths) with mixed concerns.
- significance: zenterm keeps a leaf path/env module but limits it to paths and permissions; OS probes move to the crates that use them.
- level: I (likely because `wavebase` imports only `utilfn` from the repo)

### Env-var handoff from the Electron parent
- driver: Electron decides dev vs prod dirs and app paths, then spawns wavesrv.
- alternatives: CLI flags — visible in `ps` output; a config file — needs a path anyway.
- tradeoff: correct scrubbing is required so shells do not inherit internal vars.
- significance: zenterm runs the daemon in-process with GPUI, so path resolution is a direct function call; no handoff, nothing to scrub.
- level: I (likely because `CacheAndRemoveEnvVars` explicitly unsets each var after reading)

### Build-tag split for the instance lock only
- driver: lock semantics are the only truly OS-specific piece needed at this layer.
- alternatives: a runtime switch — would still need OS-specific imports to compile.
- tradeoff: two tiny files to keep in sync.
- significance: zenterm uses a cross-platform lock crate, so no split is needed; the invariant kept is "acquire the lock before binding the socket or opening the DB".
- level: I (likely because both files expose the identical `AcquireWaveLock` signature)

## Zenterm mapping
- `zenterm-config` path module: platform dirs, 0700 dirs with owner and mode verification (fail closed), 0600 UDS path inside the data dir, single-instance lock before bind.
- Fix: home expansion via component-wise containment; remote runtime sockets out of shared `/tmp`.
