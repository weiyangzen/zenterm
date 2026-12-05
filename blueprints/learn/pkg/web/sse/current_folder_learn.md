# pkg/web/sse
- folder: `pkg/web/sse`
- depth: why

## What
Single file `ssehandler.go`: a channel-backed Server-Sent Events writer that emits the Vercel AI-SDK UI message stream (text/reasoning/tool deltas, finish, error, `[DONE]`). Consumed by the AI chat handlers in `pkg/aiusechat` through the HTTP route `/api/post-chat-message`.

## How
- Single writer goroutine serializes all writes plus 1 s keepalives — evidence: `pkg/web/sse/ssehandler.go:134`
- Bounded 10-slot queue with fail-fast enqueue — evidence: `pkg/web/sse/ssehandler.go:88`
- Write deadline cleared to allow long-lived streams — evidence: `pkg/web/sse/ssehandler.go:108`

## Why
### Standalone package below `web`
- driver: the AI package needs SSE writing but `web` already imports the AI package; a leaf package avoids the cycle.
- alternatives: put the writer inside `aiusechat` — would couple a generic transport helper to one feature.
- tradeoff: a package with a single feature consumer and AI-specific message helpers mixed with generic SSE.
- significance: zenterm drops AI and HTTP; the reusable idea (one writer task, bounded queue, terminal frame) lives in `zenterm-rpc` streams.
- level: I (likely because of the import cycle implied by `pkg/web/web.go:23`)

### Channel + writer goroutine rather than direct writes
- driver: `http.ResponseWriter` is not safe for concurrent use and keepalives must interleave with producer writes.
- alternatives: mutex around direct writes — keepalives would need their own timer goroutine anyway.
- tradeoff: a full queue fails the producer instead of slowing it.
- significance: every zenterm connection has exactly one writer task owning the socket half.
- level: V (`pkg/web/sse/ssehandler.go:133` "writerLoop handles all writes and keepalives in a single goroutine")

## Zenterm mapping
- Dropped (AI out of scope, no HTTP). Pattern absorbed by `plt:zenterm-rpc` writer tasks with an explicit queue-full policy.
