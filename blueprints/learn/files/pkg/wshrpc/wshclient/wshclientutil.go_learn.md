# pkg/wshrpc/wshclient/wshclientutil.go
- source_path: `pkg/wshrpc/wshclient/wshclientutil.go`
- source_hash: `f395494432e6ec9fe9e3189c9d58617f304fc06f134d171d12bc75a599ca28ab`
- disposition: harden_port → plt:zenterm-rpc
- depth: how

## What
Two generic helpers backing every generated stub. The call helper sends either a fire-and-forget command (no response) or a request, waits for the reply, and re-decodes the untyped JSON value into the typed response. The stream helper starts a complex request, exposes a cancel function back through `opts.StreamCancelFn`, and pumps responses into a buffered typed channel from a goroutine until done or error. Errors from a nil client or send failure are surfaced through the same channel. Panic handlers wrap the goroutines.

## How
- Nil client is an explicit error rather than a panic, so callers in partially-initialised processes fail soft — evidence: `pkg/wshrpc/wshclient/wshclientutil.go:21`
- No-response mode sends the command and returns the zero value immediately (no delivery confirmation) — evidence: `pkg/wshrpc/wshclient/wshclientutil.go:24`
- Responses are decoded twice (JSON into `any`, then re-marshal/unmarshal into `T`), trading CPU for a generic transport — evidence: `pkg/wshrpc/wshclient/wshclientutil.go:35`
- Stream output channel is buffered to 32 items; the pump goroutine blocks when the consumer stalls, giving natural backpressure but no timeout — evidence: `pkg/wshrpc/wshclient/wshclientutil.go:56`
- Cancellation is an output parameter set on the caller's opts so the consumer can abort the remote stream — evidence: `pkg/wshrpc/wshclient/wshclientutil.go:66`
- First decode or transport error terminates the stream and closes the channel; errors are in-band elements — evidence: `pkg/wshrpc/wshclient/wshclientutil.go:80`
- Background goroutines are guarded by the shared panic handler so a bad payload cannot crash the process — evidence: `pkg/wshrpc/wshclient/wshclientutil.go:71`

## Zenterm mapping
- `zenterm-rpc` client: single decode directly into the typed response (serde), bounded `tokio::mpsc` stream channels, and drop-to-cancel semantics on the stream handle instead of an out-parameter cancel fn.
- Fire-and-forget is restricted to idempotent notifications (events, acks); mutating commands always await a typed result.
