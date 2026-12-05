# pkg/util/logutil
- folder: `pkg/util/logutil`
- depth: how

## What
Single-file package (`logutil.go`) providing a dev-mode-only printf logger. Depends on `wavebase` for the dev-mode flag.

## How
- Logging is conditional on a runtime dev-mode check — evidence: `pkg/util/logutil/logutil.go:14`
- Delegates to the global standard logger — evidence: `pkg/util/logutil/logutil.go:15`

## Zenterm mapping
- Replaced by `tracing` level filtering in `zenterm-core`; secrets are never logged.
