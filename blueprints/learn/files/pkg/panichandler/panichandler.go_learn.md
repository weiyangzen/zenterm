# pkg/panichandler/panichandler.go
- source_path: `pkg/panichandler/panichandler.go`
- source_hash: `f615bfa86255cadd0f62bd58a4f6fb79965514703d2a156ff8272cbdc061381d`
- disposition: harden_port → plt:zenterm-srv
- depth: how

## What
Uniform panic-recovery helper: every goroutine in wavesrv defers a call passing a context string and `recover()`. On a non-nil value it logs `[panic] in <ctx>: <value>`, prints the full stack to stderr, optionally fires a telemetry hook in its own goroutine, and returns an `error` wrapping the panic so callers (e.g. `web.WebFnWrap`, `processWSCommand`) can turn it into an HTTP/RPC error. A no-telemetry variant exists for use inside the telemetry hook itself.
Risks: the panic value and stack are logged verbatim; if the panic value embeds request data (paths, RPC payloads, secrets) it reaches the log unredacted. The returned error string is sent back to the client (HTTP 500 body / WS error).

## How
- Telemetry hook is an injectable function variable to break an import cycle (telemetry depends on things that depend on panichandler) — evidence: `pkg/panichandler/panichandler.go:14`
- Nil recover value is a no-op, so the helper can be deferred unconditionally — evidence: `pkg/panichandler/panichandler.go:26`
- Logs value and full stack via `debug.PrintStack` — evidence: `pkg/panichandler/panichandler.go:29`
- Telemetry call runs in a separate goroutine that itself recovers with the no-telemetry variant (no recursive panic loop) — evidence: `pkg/panichandler/panichandler.go:32`
- Error wrapping preserves `error` panics with `%w` for `errors.Is` — evidence: `pkg/panichandler/panichandler.go:39`

## Zenterm mapping
- `zenterm-srv`: a task-spawn helper wraps futures with `catch_unwind`, logs via `tracing` with the task name, and converts to a typed RPC error; workspace uses `panic = "unwind"` for the daemon so one task cannot kill the process.
- Hardens: panic payloads pass through the same redaction layer as all logs (`SecretString` never Debug-prints); error strings returned to clients are generic, details stay in local logs; no telemetry hook.
