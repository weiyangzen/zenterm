# cmd/server
- folder: `cmd/server`
- depth: why

## What
Holds exactly one file, `main-server.go`: the `wavesrv` binary entry point. It contains no domain logic of its own — it sequences the packages (`wavebase` dirs/lock, `filestore`/`wstore` storage, `wcore` initial data + JWT keys, `wshutil` router, `wshserver`/`wshremote` RPC impls, `wconfig` watcher, `web` listeners) and owns process lifecycle (stdin-EOF/signal shutdown, telemetry loops, optional pprof). It is the only place where all three network endpoints (HTTP TCP, WS TCP, wsh UDS) are opened.

## How
- Composition-root pattern: globals like the default router are constructed here and injected into packages, not created at import time — evidence: `cmd/server/main-server.go:464`
- Fail-fast startup: each init step logs and returns on error, so a partially initialized daemon never serves — evidence: `cmd/server/main-server.go:518`
- Endpoint creation centralized at the end, after store/router/watchers exist — evidence: `cmd/server/main-server.go:590`
- Build metadata injected at link time into package vars then copied into `wavebase` — evidence: `cmd/server/main-server.go:55`

## Why
### Thin main as composition root
- driver: many packages hold singletons (router, broker, watcher) that must be wired in a specific order; one file makes the order explicit.
- alternatives: `init()`-driven self-registration in each package — worse because ordering becomes implicit and test binaries pull in side effects.
- tradeoff: `main-server.go` imports ~30 packages, so it is the dependency sink and grows with every subsystem (telemetry, AI, backups).
- significance: `zenterm-srv` keeps a single explicit bootstrap function returning a handle with ordered `shutdown()`; crates expose constructors, never globals initialized on import.
- level: I (likely because Go package `init` cannot express cross-package ordering; inferred from explicit sequencing at `cmd/server/main-server.go:459`)

### Separate binary from the UI process
- driver: Go backend vs Electron/Node frontend — different runtimes require a process boundary, hence listeners and an auth key.
- alternatives: in-process via N-API/cgo — impractical across Go and Node.
- tradeoff: needs IPC endpoints, port discovery, env-passed secrets, and lifecycle coupling.
- significance: zenterm is pure Rust end to end, so `zenterm-srv` can be linked into the desktop binary and the IPC endpoint exists only for external `wsh` clients (UDS + PEERCRED), not for the UI.
- level: I (likely because of the Go/Electron language split described in `ARCHITECTURE_SPEC.md`)

## Zenterm mapping
- `plt:zenterm-srv` absorbs the startup ordering, single-instance lock, once-guarded shutdown, and panic-isolated background tasks; telemetry, diagnostic ping, pprof and TCP listeners are dropped; the UDS becomes the only socket and is PEERCRED-gated.
