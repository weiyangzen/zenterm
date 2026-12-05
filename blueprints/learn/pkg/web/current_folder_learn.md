# pkg/web
- folder: `pkg/web`
- depth: why

## What
The network edge of wavesrv. `web.go`: listener factories (loopback TCP on an ephemeral port, the `wave.sock` UDS) and the authenticated HTTP server (service dispatch, filestore reads, local/remote file streaming, AI chat, VDOM proxy, unauthenticated schema). `ws.go`: the WebSocket server on a second loopback port carrying frontend RPC + events. `webvdomproto.go`: HTTP→RPC bridge for VDOM app processes. `web_test.go`: handler tests. Subfolders: `sse/` (SSE writer for AI streaming) and `webcmd/` (WS command union).
Security inventory of this folder: TCP listener #1 (HTTP, `127.0.0.1:0`, `X-AuthKey` on all wrapped routes, OPTIONS and `/schema/` unauthenticated, dev-mode reflective CORS); TCP listener #2 (WS `/ws`, `X-AuthKey` + `stableid`, CheckOrigin always true, 10 MiB message cap); UDS `wave.sock` (chmod 0700 after bind, no peer-cred check, JWT-authenticated at the RPC layer in `wshutil`).

## How
- One wrapper applies panic recovery, cache headers and auth to every HTTP handler — evidence: `pkg/web/web.go:388`
- WS upgrade authenticated before upgrade, then the socket becomes a trusted router link in the RPC mesh — evidence: `pkg/web/ws.go:258`
- WS per-message read limit 10 MiB with read deadline refresh — evidence: `pkg/web/ws.go:132`
- Listener factory: loopback-only port 0 — evidence: `pkg/web/web.go:427`
- UDS permission applied after bind with ignored error — evidence: `pkg/web/web.go:443`

## Why
### Edge package isolated from domain packages
- driver: keep HTTP/WS concerns (headers, CORS, upgrade, timeouts) out of RPC/service code; domain logic is reached only via `service.CallService` and the RPC router.
- alternatives: handlers inside each domain package — would scatter auth checks and HTTP types everywhere.
- tradeoff: `web` imports many packages (aiusechat, filestore, wshfs, service), so it is a high fan-in sink coupled to features.
- significance: in zenterm the edge is the UDS accept loop in `zenterm-rpc` (auth = PEERCRED); domain crates never see transport types.
- level: I (likely because of the classic adapter-at-the-edge layering; evidence of delegation at `pkg/web/web.go:125`)

### WS for RPC/events, HTTP for bulk and streaming
- driver: RPC and pushed events need a duplex channel; file bytes and media need HTTP semantics (ranges, `src=` URLs) the renderer understands.
- alternatives: everything over WS — loses browser-native media loading; everything over HTTP — no server push.
- tradeoff: two TCP ports, two servers, two auth paths to keep in sync.
- significance: zenterm has one transport (length-prefixed frames on UDS, or in-process channels for GPUI) with typed streams for bulk data.
- level: I (likely because the renderer consumes files via URLs; inferred from route set at `pkg/web/web.go:456`)

### Subpackages for SSE and WS command types
- driver: `webcmd` types are exported to TypeScript generation and must not pull in the HTTP server; `sse` is reused by the AI package without importing `web`.
- alternatives: keep them in `web` — would create an import cycle (`aiusechat` ↔ `web`).
- tradeoff: tiny packages whose only purpose is cycle avoidance.
- significance: Rust crates avoid cycles by construction; zenterm keeps wire types in a leaf `zenterm-rpc::proto` module.
- level: I (likely because `web` imports `aiusechat` at `pkg/web/web.go:23`, so `sse` must live below it)

## Zenterm mapping
- Whole folder dropped as transport; `plt:zenterm-rpc` absorbs: auth-at-a-single-choke-point, bounded message size, bounded queues with back-pressure, liveness pings, stream windows. Hardened: zero TCP, UDS `0600` in `0700` dir with umask-before-bind, PEERCRED UID check, no unauthenticated endpoints, no CORS, no arbitrary-path file server.
