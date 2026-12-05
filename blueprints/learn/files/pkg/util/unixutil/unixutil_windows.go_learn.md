# pkg/util/unixutil/unixutil_windows.go
- source_path: `pkg/util/unixutil/unixutil_windows.go`
- source_hash: `6d356153cb0522fb35cd9417f541db3d713e6b9072770e7066bc44279782bda5`
- disposition: port_p1 → plt:zenterm-core
- depth: how

## What
Windows counterpart giving the same API surface with degraded semantics so cross-platform callers compile: process groups and named
signals unsupported (error/nil), close-on-exec a no-op, "terminate" implemented as a hard kill, hangup a no-op, and pid liveness
always false. No side effects except the hard kill.

## How
- Build tag selects Windows only — evidence: `pkg/util/unixutil/unixutil_windows.go:4`
- SIGTERM equivalent is an immediate process kill (no graceful phase) — evidence: `pkg/util/unixutil/unixutil_windows.go:36`
- Hangup is documented as a no-op — evidence: `pkg/util/unixutil/unixutil_windows.go:39`
- Liveness always reports false, so callers relying on it treat processes as gone — evidence: `pkg/util/unixutil/unixutil_windows.go:45`

## Zenterm mapping
- zenterm targets Unix first; any Windows path lives behind `#[cfg(windows)]` in `zenterm-core` with explicit `Unsupported` errors instead of silent no-ops/false.
