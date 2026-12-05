# pkg/util/unixutil
- folder: `pkg/util/unixutil`
- depth: how

## What
Cross-platform process/signal helper package split by build tag: `unixutil_unix.go` (real pgid, signal parse/name, kill, liveness,
close-on-exec) and `unixutil_windows.go` (same API, stubs/degraded behavior). Used by job manager, shellexec and remote process viewer.

## How
- Identical exported API per platform selected by build tags — evidence: `pkg/util/unixutil/unixutil_unix.go:4`
- Signal-0 liveness probe with EPERM-as-alive — evidence: `pkg/util/unixutil/unixutil_unix.go:78`
- Windows terminate is a hard kill — evidence: `pkg/util/unixutil/unixutil_windows.go:31`

## Zenterm mapping
- `nix`/`rustix` wrappers in `zenterm-core` (no unsafe in core), `cfg`-gated, targeting only zenterm-owned pids.
