# pkg/util/sigutil/sigutil.go
- source_path: `pkg/util/sigutil/sigutil.go`
- source_hash: `c214462621168dd077e632e30a65027aa6ee887d477e0a526bf332fc318aa520`
- disposition: port_p1 → plt:zenterm-core
- depth: how

## What
Installs process shutdown signal handling: subscribes to SIGHUP, SIGTERM and SIGINT and, on the first one, invokes a caller-supplied
shutdown callback with a reason string. Used by the main server and the remote connserver. Side effect: registers global signal
notification and starts a goroutine.

## How
- Signal channel has capacity 1 (Go's recommended minimum so a signal is not dropped while the handler is busy) — evidence: `pkg/util/sigutil/sigutil.go:16`
- Hangup, terminate and interrupt are all treated as graceful-shutdown triggers — evidence: `pkg/util/sigutil/sigutil.go:17`
- Only the first signal is acted on; the loop breaks after one callback, so later signals are still captured by `Notify` but ignored (no "second Ctrl-C forces exit") — evidence: `pkg/util/sigutil/sigutil.go:24`
- Handler goroutine is wrapped with the shared panic handler — evidence: `pkg/util/sigutil/sigutil.go:20`

## Zenterm mapping
- Disappears into `tokio::signal::unix` (`SignalKind::hangup/terminate/interrupt`) + `tokio::select!` driving a `CancellationToken` in `zenterm-core`; zenterm may add escalation on a second signal.
