# pkg/util
- folder: `pkg/util`

## What
WaveTerm's grab-bag of low-level helper packages, each a separate Go package:
- Generic and data helpers: `utilfn` (strings, JSON re-marshal, binary detection, atomic copy, templates), `ds` (sync map, expiring map), `iterfn`, `daystr`, `syncbuf`, `readutil`.
- I/O: `iochan` (+ `iochantypes`) for reader-to-channel streaming with ACKs, `packetparser` for the wsh packet framing, and `logview`.
- OS: `unixutil` (signals, pgid, cloexec), `sigutil`, `envutil`, `pamparse`, `fileutil` (mime types, readdir, path checks).
- Persistence: `dbutil` and `migrateutil` for SQLite mapping and migrations.
- Terminal-critical: `shellutil` (shell integration contract) and `procinfo` (OS process metrics).
The sub-folders have their own notes. This note covers the decomposition.

## How
- Most subpackages import nothing from WaveTerm, or only `utilfn`, which keeps them reusable in both the server and the slim `wsh` binary. evidence: `pkg/util/daystr/daystr.go:12`, `pkg/util/procinfo/procinfo.go:6`
- The exception is shellutil, which reaches up into wavebase, waveobj, wconfig and wshrpc because it encodes product policy. evidence: `pkg/util/shellutil/shellutil.go:21`
- OS-specific code is split by filename build constraints (`_unix` files carry a `unix` build tag, and `_windows`/`_darwin`/`_linux` use filename suffixes). evidence: `pkg/util/unixutil/unixutil_unix.go:4`, `pkg/util/procinfo/procinfo_darwin.go:4`
- Terminal processes depend on `unixutil` for signals, pgid and cloexec. evidence: `pkg/jobmanager/jobcmd.go:66`, `pkg/shellexec/conninterface.go:98`

## Why
### Many tiny packages under one util umbrella
- driver: Go's package-per-directory model plus the need to link only small pieces into `wsh` (remote) favour narrow leaf packages over one large util package.
- alternatives: one `util` package. Worse because it drags transitive dependencies such as SQLite (dbutil) and config (shellutil) into every importer, wsh included.
- tradeoff: discoverability suffers, and helpers overlap (two quoting implementations, several binary-detection helpers).
- significance: leaf packages must not import product packages. shellutil breaks this rule and is effectively a product module living under util.
- level: I (likely because of the import survey: most subfolders have zero or only utilfn imports, while shellutil imports wconfig and waveobj `pkg/util/shellutil/shellutil.go:25`)

### Terminal-critical helpers placed in util rather than in term packages
- driver: shellutil and procinfo are needed by both the server (spawning) and remote wsh (rc install, process viewer), so they cannot live in server-only folders such as blockcontroller.
- alternatives: put them in `pkg/wshutil` or in shellexec. Worse because of import cycles with wshrpc and server-only dependencies.
- tradeoff: security-relevant code (quoting, token swap, unsafe FFI) sits in a folder that reads as "misc".
- significance: zenterm moves these into named crates so their audit status is visible.
- level: I (likely because shellutil is imported by shellexec `pkg/shellexec/shellexec.go:28` and by remote rc install `pkg/wshutil/wshutil.go:415`)

## Zenterm mapping
- Generic helpers fold into `zenterm-core` (forbid unsafe) or are replaced by std, tokio and crates (`dashmap`, `tokio::sync::mpsc`, `serde`). dbutil and migrateutil become `zenterm-store` prepared statements over a fresh native schema.
- `shellutil` becomes `zenterm-shell-integration`. `procinfo` and the unixutil signal and pgid shims move into `zenterm-pty`, the audited `unsafe` allowlist, so security-relevant code is no longer in a misc folder.
