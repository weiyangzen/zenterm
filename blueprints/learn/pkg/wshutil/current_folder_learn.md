# pkg/wshutil
- folder: `pkg/wshutil`
- depth: why

## What
The runtime of the wsh RPC fabric. `pkg/wshrpc` declares the API (types, command constants, the generated client); this package moves frames and decides who may talk to whom.
- Endpoint engine: `wshrpc.go`, the `WshRpc` envelope, request/response handlers, timeouts, cancel.
- Dispatch: `wshadapter.go`, reflection from command name to ServerImpl method.
- Switch: `wshrouter.go` (links, routes, trust, backlog, upstream tree) and `wshrouter_controlimpl.go` (`$control` route: authenticate, route announce).
- Transports: `wshrpcio.go` (JSON lines, OSC writer), `wshcmdreader.go` (OSC demux from pty output), `wshproxy.go` (channel-pair link for socket/stdio peers), and `wshutil.go` (OSC encoder, socket/stdio server and client setup, JWT helpers).
- Satellites: `wshevent.go` (local event callbacks) and `wshstreamadapter.go` (outbound sink for the stream broker).
Consumers are `cmd/server` (root router, socket listener), `cmd/wsh` (client setup, OSC), `pkg/web` (websocket links), `pkg/remote` / `pkg/wslconn` (stdio router links), and `pkg/wshrpc/wshserver` (the ServerImpl).

## How
- A single abstraction, `AbstractRpcClient` (peer info, try-send, blocking recv), lets the router treat local endpoints, socket proxies and upstream routers the same way — evidence: `pkg/wshutil/wshrpc.go:44`
- The trust boundary sits in one place: the per-link receive loop in the router lets untrusted links reach only control routes — evidence: `pkg/wshutil/wshrouter.go:571`
- Identity comes from the auth artifact, not from the payload. JWT, swap token or job token become a derived route id bound to the ingress link — evidence: `pkg/wshutil/wshrouter_controlimpl.go:105`, `pkg/wshutil/wshrouter_controlimpl.go:117`
- Every transport converges on JSON frames on channels: newline JSON over sockets, `##N{…}` packet lines over stdio, OSC 23198 over a pty — evidence: `pkg/wshutil/wshrpcio.go:14`, `pkg/wshutil/wshutil.go:49`
- Frame limits are inconsistent: 64 MiB for line splitting and for the OSC encoder, no limit in the OSC demux and none in the stdio packet reader — evidence: `pkg/wshutil/wshutil.go:78`, `pkg/wshutil/wshcmdreader.go:106`, `pkg/wshutil/wshutil.go:142`
- Non-blocking send plus unbounded per-link backlog in the router, and bounded 32-slot channels at the endpoints — evidence: `pkg/wshutil/wshrouter.go:338`, `pkg/wshutil/wshrpc.go:29`

## Why
### Separate API declaration (wshrpc) from fabric runtime (wshutil)
- driver: The command surface (about 200 commands) is code-generated into TS and Go clients from one interface. The transport and routing logic must not change when commands are added.
- alternatives: put the runtime next to the types in one package — worse because the generated client and every consumer of the types would pull in router, JWT and socket code, which creates import cycles with `wps` / `streamclient`.
- tradeoff: the reflection bridge (`wshadapter.go`) connects the declared map to implementations at runtime, so a missing method is found when it is called, not at compile time.
- significance: it keeps the API declaration as the single source for codegen. Zenterm keeps the split (crate `zenterm-rpc-api` for types and commands, `zenterm-rpc` for runtime) but replaces reflection with generated typed dispatch.
- level: I (likely because `WshCommandDeclMap` at `pkg/wshutil/wshadapter.go:16` is generated from `wshrpc`, and the dependency runs only from wshutil to wshrpc)

### Router and endpoint as distinct layers
- driver: Several peers (frontend, block controllers, remote connservers, job managers) need multi-hop addressing, and each hop is just another endpoint.
- alternatives: a full-mesh of direct endpoints — worse because remote wsh reaches the frontend only through wavesrv and an SSH stdio channel. Routing inside each endpoint — worse because every client would carry routing tables.
- tradeoff: there is an extra JSON decode/encode per hop and a global mutex. In return, a remote host can be a nested router that announces its leaves upstream.
- significance: the router tree is what makes `conn:` routes reachable. Zenterm keeps the tree but limits a remote router to its own namespace.
- level: V (`pkg/wshutil/wshrouter.go:47` "this works like a network switch")

### In-band authentication over the RPC protocol
- driver: The same trust ladder must work for local sockets, pty OSC, SSH stdio and websocket, and some of these transports carry no OS-level peer identity.
- alternatives: per-transport authentication (peer credentials on a UDS, mutual TLS on TCP) — worse for upstream's multi-transport reach, better for local-only security.
- tradeoff: unauthenticated peers can reach the control route and the router queue. Security depends on JWT key secrecy (the key travels in env vars) and on a single check in the link loop.
- significance: zenterm swaps the order. The kernel authenticates first (`0600` UDS + PEERCRED UID match, zero TCP), and in-band tokens are used only for remote peers that sit behind strict known_hosts SSH.
- level: V (`pkg/wshutil/wshrouter.go:571` "allow control routes even for untrusted links (for authentication)")

### Terminal OSC as an RPC transport
- driver: A `wsh` running inside any shell, including nested SSH with no socket forwarding, can always reach its terminal through stdout.
- alternatives: require a socket in every environment — worse for upstream's zero-config remote use.
- tradeoff: any byte source in the pty can forge frames, and the demux has no frame limit. A hostile `cat` can inject commands or exhaust memory.
- significance: zenterm drops pty-OSC as a command channel and keeps OSC only for inert terminal semantics (7/8/52 with hardening). RPC uses the UDS.
- level: I (likely because `wshcmdreader.go` and `AdaptMsgChToPty` exist to support wsh where no socket is reachable, given the `WaveOSC` / `WaveServerOSC` pair at `pkg/wshutil/wshutil.go:32`)

## Zenterm mapping
- `zenterm-rpc` absorbs the endpoint semantics, the route-id grammar, the leaf/router link kinds, Source stamping, and non-blocking switching. Hardening covers zero TCP, a `0600` UDS with `LOCAL_PEERCRED` / `SO_PEERCRED`, length-prefixed frames with a fixed cap, a bounded backlog with disconnect, and rpcMap TTLs.
- `zenterm-wps` takes route up/down and local event fan-out (`wshevent.go`) over bounded broadcast channels.
- Dropped: TCP-first dialing, unverified JWT parsing, pty-OSC RPC ingestion, and the `DefaultRouter` global singleton.
