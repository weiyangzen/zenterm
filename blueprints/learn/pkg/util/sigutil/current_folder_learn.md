# pkg/util/sigutil
- folder: `pkg/util/sigutil`
- depth: how

## What
Process signal helpers. `sigutil.go`: one-shot graceful shutdown on HUP/TERM/INT; `sigusr1_notwindows.go`: SIGUSR1 goroutine-stack
dump to a fixed `/tmp` file; `sigusr1_windows.go`: no-op stub. Used by the main server and connserver entry points.

## How
- Shutdown callback runs once on the first termination signal — evidence: `pkg/util/sigutil/sigutil.go:22`
- Platform split via build tags with an identically named stub — evidence: `pkg/util/sigutil/sigusr1_windows.go:8`
- Stack dumps go to a predictable `/tmp` path — evidence: `pkg/util/sigutil/sigusr1_notwindows.go:18`

## Zenterm mapping
- `tokio::signal` + `CancellationToken` in `zenterm-core`; debug dumps (if any) go to the 0700 per-user state dir.
