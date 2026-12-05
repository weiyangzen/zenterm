# pkg/web/ws.go
- source_path: `pkg/web/ws.go`
- source_hash: `06bb48aaba607ce877f28397591d9ea18f658bc264c73da03617f1626e2a9a45`
- disposition: harden_port → plt:zenterm-rpc
- depth: how

## What
The second loopback TCP listener: a WebSocket server with a single route `/ws` that carries the frontend's RPC traffic and eventbus events. `HandleWsInternal` requires a `stableid` query param (per-tab/window identity), validates `X-AuthKey`, upgrades (origin check disabled), registers the connection's output channel with `eventbus`, wraps it in a `WshRpcProxy`, and registers that proxy with the default router as a TRUSTED router link keyed by stableid (replacing any previous link for the same id). A read loop parses JSON text frames (ping/pong or `wscommand: rpc`), a write loop marshals outgoing messages and pings.
Risks: `CheckOrigin` always true (cross-site WS hijack blocked only by the header Electron injects, which browsers cannot set cross-origin); 10 MiB per-message read limit; the WS peer is a trusted router so it can address any route; reconnection with a known stableid evicts the current link.

## How
- Separate `http.Server` with keepalives disabled and the same timeouts/header cap as the web server — evidence: `pkg/web/ws.go:46`
- Upgrader: 4 KiB read / 32 KiB write buffers, 1 s handshake timeout, origin check returns true — evidence: `pkg/web/ws.go:60`
- Auth: missing `stableid` rejected, then `X-AuthKey` validated before upgrade — evidence: `pkg/web/ws.go:254`
- Frame bound: read limit 10 MiB per message and a 15 s read deadline refreshed on every message — evidence: `pkg/web/ws.go:132`
- Liveness: first ping after 1 s, then every 10 s, 10 s write deadline on pings — evidence: `pkg/web/ws.go:180`
- Bounded queues: 128-slot output channel and proxy channels; producers block when full (back-pressure, not drop) — evidence: `pkg/web/ws.go:271`
- Link registration is trusted-router and stableid-unique; unregister only if the conn id still matches (prevents a stale close from removing the newer link) — evidence: `pkg/web/ws.go:243`
- Malformed JSON terminates the read loop and the connection — evidence: `pkg/web/ws.go:143`

## Zenterm mapping
- Dropped: no WebSocket, no TCP. The GPUI front end calls `zenterm-rpc`/`zenterm-wps` in-process via channels; external clients use the `0600` UDS.
- Keep the invariants: bounded per-frame size (enforced from the length prefix before reading the body), bounded per-connection queues with back-pressure, liveness pings with deadlines, unique identity per connection with compare-before-unregister.
- Harden: no client is "trusted router" by default — trust is derived from PEERCRED UID plus an explicit role, and routing scope is checked per message.
