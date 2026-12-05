# pkg/util/sigutil/sigusr1_windows.go
- source_path: `pkg/util/sigutil/sigusr1_windows.go`
- source_hash: `bff377cd742e54648292d64eb76c37e5e89df0271cdb7512ce8da580207316c1`
- disposition: port_p1 → plt:zenterm-core
- depth: how

## What
Windows stub for the SIGUSR1 stack-dump hook: same function name, empty body, so callers can install the hook unconditionally
without platform checks. No side effects.

## How
- Build constraint selects this file only on Windows — evidence: `pkg/util/sigutil/sigusr1_windows.go:1`
- The installer is a deliberate no-op (Windows has no SIGUSR1) — evidence: `pkg/util/sigutil/sigusr1_windows.go:9`

## Zenterm mapping
- In Rust this is a `#[cfg(unix)]` gate on the debug-dump task in `zenterm-core`; no stub file needed.
