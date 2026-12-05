# pkg/util/logutil/logutil.go
- source_path: `pkg/util/logutil/logutil.go`
- source_hash: `e6a53cbcc949ccf14aab209f2013792258f1af8c23b529395cfbbe53a758bfb5`
- disposition: port_p1 → plt:zenterm-core
- depth: how

## What
One function: a printf-style logger that emits through the standard `log` package only when the process runs in dev mode (as
reported by `wavebase`). Used for verbose diagnostics that should be silent in release builds. Side effect: writes to the global
log sink. Risk: callers may pass sensitive values assuming dev-only output.

## How
- Gate is a runtime check of the dev-mode flag on every call, not a compile-time switch — evidence: `pkg/util/logutil/logutil.go:14`
- Output goes to the process-global standard logger (whatever sink `log` is configured with) — evidence: `pkg/util/logutil/logutil.go:15`
- Arguments are still evaluated by the caller even when logging is disabled (no lazy formatting) — evidence: `pkg/util/logutil/logutil.go:13`

## Zenterm mapping
- Disappears into `tracing`: `debug!`/`trace!` with an `EnvFilter` (and `cfg(debug_assertions)` defaults) in `zenterm-core`; formatting is lazy when the level is disabled.
- Hardening: secrets (tokens, passwords, env values, key material) are never logged at any level; sensitive types get redacting `Debug` impls.
