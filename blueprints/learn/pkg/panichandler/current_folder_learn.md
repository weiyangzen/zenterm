# pkg/panichandler
- folder: `pkg/panichandler`
- depth: why

## What
Single file `panichandler.go`: the recover-log-convert helper deferred by essentially every goroutine in wavesrv and wsh, with a late-bound telemetry hook set by `main`.

## How
- Late-bound telemetry function variable set from main — evidence: `pkg/panichandler/panichandler.go:14`
- Converts a recovered value to an error for the caller — evidence: `pkg/panichandler/panichandler.go:39`
- Hook wired at startup after the store exists — evidence: `cmd/server/main-server.go:528`

## Why
### Dependency-free leaf with an injected hook
- driver: nearly every package needs it, including the ones telemetry depends on; any import from here would create cycles.
- alternatives: import telemetry directly — cycle; no telemetry — loses crash counts.
- tradeoff: a global mutable function pointer.
- significance: zenterm's equivalent lives in a bottom crate (`zenterm-core` or `zenterm-srv` util) with no upward deps; observability via `tracing` subscribers, not hooks.
- level: V (`pkg/panichandler/panichandler.go:12` "to log NumPanics into the local telemetry system / gets around import cycles")

### Recover everywhere instead of crash-and-restart
- driver: one daemon multiplexes all terminals; a panic in one handler must not kill every user session.
- alternatives: let it crash and have Electron restart wavesrv — loses all live PTYs.
- tradeoff: state touched by the panicking goroutine may be left inconsistent.
- significance: zenterm-srv isolates tasks with `catch_unwind` at task boundaries and keeps shared state behind types that remain valid (no poisoned invariants across awaits).
- level: I (likely because the daemon hosts all blocks; usage across loops at `cmd/server/main-server.go:122`)

## Zenterm mapping
- `plt:zenterm-srv` task-spawn wrapper with panic isolation; panic payloads go through log redaction; clients receive a generic error.
