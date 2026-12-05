# pkg/web/webvdomproto.go
- source_path: `pkg/web/webvdomproto.go`
- source_hash: `234aed62af83e3ce5570bbec4ecb39a4aa2d1ed93d4d822d2b132fee3bc6791d`
- disposition: harden_port → plt:zenterm-rpc
- depth: how

## What
HTTP-to-RPC bridge for `/vdom/{uuid}/{path}`: the renderer fetches assets/endpoints served by a VDOM app process (tsunami/waveapp) and wavesrv forwards the request as a `VDomUrlRequestCommand` streaming RPC to that process's route (`proc:<uuid>`), copying status, headers, and body chunks back. Behind `WebFnWrap` (auth key) and the 21 s TimeoutHandler.
Risks: unbounded request body read; first-value-only header flattening; response headers set after `WriteHeader`, so upstream headers are effectively lost; the UUID check is length-only.

## How
- Path split after `/vdom/`; first segment must be 36 chars (length-only UUID check) — evidence: `pkg/web/webvdomproto.go:30`
- Remaining path + raw query reconstructed and forwarded verbatim — evidence: `pkg/web/webvdomproto.go:36`
- Whole request body read into memory without a cap — evidence: `pkg/web/webvdomproto.go:45`
- Routed to the process route id derived from the UUID via the main RPC client — evidence: `pkg/web/webvdomproto.go:73`
- Streaming response: first chunk sets status, later chunks append body; RPC error mid-stream turns into a 500 — evidence: `pkg/web/webvdomproto.go:80`
- Headers are copied after `WriteHeader` is called, so they do not reach the client (ordering bug) — evidence: `pkg/web/webvdomproto.go:91`

## Zenterm mapping
- Dropped: VDOM/tsunami apps are out of scope (`DEC-03`); no HTTP proxy to child processes.
- Lesson kept for `zenterm-rpc` streaming responses: header/metadata frame must precede data frames, and request bodies are bounded by the frame limit.
