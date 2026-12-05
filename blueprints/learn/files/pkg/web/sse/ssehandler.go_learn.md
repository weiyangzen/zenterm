# pkg/web/sse/ssehandler.go
- source_path: `pkg/web/sse/ssehandler.go`
- source_hash: `504f925a5575a498c4865df8b29d8d23685b595191557b7e83a6be78d16f0b98`
- disposition: harden_port → plt:zenterm-rpc
- depth: how

## What
Server-Sent Events writer used by the AI chat endpoint (`/api/post-chat-message`) to stream Vercel AI-SDK "UI message stream v1" JSON events (`start`, `text-delta`, `reasoning-*`, `tool-input-*`, `finish`, `error`, `data-*`). `SetupSSE` clears the write deadline, sets SSE + anti-buffering headers, writes a stream-start comment, flushes, and starts one writer goroutine; producers enqueue messages; `Close` closes the queue, which makes the writer emit `data: [DONE]` and exit; on-close callbacks run exactly once.
Risks: non-blocking enqueue returns "write channel is full" (drops/errs the producer) at 10 queued messages; programmer errors (write before setup, bad `data-` type) panic.

## How
- Single writer goroutine owns the response writer, serializing data, events, and 1 s keepalive comments — evidence: `pkg/web/sse/ssehandler.go:134`
- Bounded 10-slot queue; enqueue is non-blocking and fails fast when full or when the request context is done — evidence: `pkg/web/sse/ssehandler.go:261`
- Write deadline cleared so long streams outlive the server's 21 s write timeout — evidence: `pkg/web/sse/ssehandler.go:108`
- `X-Accel-Buffering: no` and no-transform cache headers defeat proxy buffering — evidence: `pkg/web/sse/ssehandler.go:114`
- First error is sticky; request-context cancellation is folded into `Err` — evidence: `pkg/web/sse/ssehandler.go:309`
- Close is idempotent and waits for the writer outside the lock; on-close handlers guarded by a run-once flag — evidence: `pkg/web/sse/ssehandler.go:350`

## Zenterm mapping
- Dropped: AI chat and SSE are out of scope (`DEC-03`), and there is no HTTP transport.
- Pattern kept for `zenterm-rpc` server-push streams: one writer task per connection, bounded queue with explicit full-policy, sticky first error, idempotent close with a terminal frame, run-once close hooks.
