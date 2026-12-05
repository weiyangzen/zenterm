# pkg/wshutil/wshrouter.go
- source_path: `pkg/wshutil/wshrouter.go`
- source_hash: `467bd92393840335f9a9555b4a5905d3cf07aca3e5a610735d29f065a266582e`
- disposition: harden_port → plt:zenterm-rpc
- depth: why

## What
The message switch behind every wsh RPC hop. `WshRouter` keeps three maps under one mutex: links (one per connected peer: a local `WshRpc`, a socket proxy, a stdio proxy, an upstream router), route ids to links (`wavesrv`, `electron`, `conn:<id>`, `controller:<blockid>`, `proc:<uuid>`, `tab:`, `feblock:`, `builder:`, `job:`, `bare:`, synthetic `link:<n>`, control `$control` / `$control:root`), and in-flight request ids to the route a request came from. One goroutine per link reads frames, checks trust, stamps `Source`, and pushes them onto a shared input channel. `runServer` then routes: a new command goes to its route (or upstream), and later packets for the same request follow the `rpcMap` entry. Routers form a tree. Leaf-bound routes are announced upstream through `$control`, and the root router turns bind/unbind into `route:up` / `route:down` WPS events. A process-wide `DefaultRouter` singleton holds it all. Side effects: logs link and route changes, publishes broker events, and starts background goroutines for the backlog and the upstream queue.

## How
- New links start untrusted. An untrusted link may only send requests to `$control` / `$control:root` (that is how it authenticates). Its other requests get an "unauthenticated" error, and its responses are dropped unless they answer an rpc the router is tracking — evidence: `pkg/wshutil/wshrouter.go:571`, `pkg/wshutil/wshrouter.go:584`
- Source cannot be spoofed by a leaf: if the link has a bound source route, the router overwrites `Source` on every request before forwarding. A missing `Route` defaults to `wavesrv`. Router links (no sourceRouteId) keep whatever Source they claim — evidence: `pkg/wshutil/wshrouter.go:561`, `pkg/wshutil/wshrouter.go:565`
- Bind rules: route ids that start with `$` or `link:` can never be bound. Only trusted links can bind. A source route goes only to a leaf, and only one per leaf. A non-source (announced) route goes only to a router link. A later bind silently overwrites an earlier owner in `routeMap` — evidence: `pkg/wshutil/wshrouter.go:732`, `pkg/wshutil/wshrouter.go:780`, `pkg/wshutil/wshrouter.go:796`
- Resolution order: `link:<n>` is addressed straight to that link id. Next comes the local routeMap, then the upstream link. Otherwise the router logs and synthesises a no-route error (as a response if the request has a ReqId, else as a `message` back to the source, never in reply to a `message`, which avoids loops) — evidence: `pkg/wshutil/wshrouter.go:282`, `pkg/wshutil/wshrouter.go:226`
- Request/response correlation: when a command with a ReqId is forwarded, the router records `(ingress link, dest route)`. Responses go back to the ingress link and the entry is deleted unless `Cont` is set. Entries for requests that never get answered are never reaped — evidence: `pkg/wshutil/wshrouter.go:368`, `pkg/wshutil/wshrouter.go:387`
- Backpressure never blocks the switch. A send is a non-blocking try. On failure, or when a backlog already exists (to keep FIFO order), the frame is appended to a per-link backlog that a 50 ms ticker drains. The backlog has no size limit: it only logs at thresholds 1..1000 and is dropped only when the link disappears — evidence: `pkg/wshutil/wshrouter.go:338`, `pkg/wshutil/wshrouter.go:45`, `pkg/wshutil/wshrouter.go:500`
- Upstream announces go through a separate unbounded slice and cond-var loop, so `bindRoute` can be called while other locks are held without deadlocking — evidence: `pkg/wshutil/wshrouter.go:413`, `pkg/wshutil/wshrouter.go:421`
- The control plane is a `WshRpc` registered as a trusted leaf on `$control`. `SetAsRootRouter` aliases `$control:root` to it. The root router alone mirrors route bind/unbind into the WPS broker and runs `UnsubscribeAll` on route-down — evidence: `pkg/wshutil/wshrouter.go:665`, `pkg/wshutil/wshrouter.go:184`, `pkg/wshutil/wshrouter.go:839`

## Why
### Router as an in-process network switch with string route ids
- driver: One RPC fabric has to join the Electron frontend, wavesrv, a local wsh in every terminal block, remote wsh over SSH/WSL, and job managers. The callers need to address "the controller of block X" without knowing which transport carries it.
- alternatives: point-to-point clients per transport, each with its own dispatch — worse because every new peer kind (builder, job, tab) would need n² plumbing, and requests could not cross hops (frontend → wavesrv → remote wsh).
- tradeoff: there is one global mutex and one JSON unmarshal per hop, and every frame is decoded twice (in the link recv loop and again in runServer). In exchange, any peer can name any other peer.
- significance: route ids are the security principals of the whole system. Whoever owns `controller:<blockid>` receives that block's commands. Changing the id grammar or the bind rules changes who can impersonate whom.
- level: V (`pkg/wshutil/wshrouter.go:47` "this works like a network switch")

### Trust-on-authenticate links with a control-route escape hatch
- driver: Any process that can connect to the domain socket must first prove it holds a JWT, swap token, or job auth token. The authentication RPC itself has to be reachable before the link is trusted.
- alternatives: authenticate at accept time with a handshake outside the RPC protocol (or kernel peer credentials) — worse for upstream because remote wsh reaches the server through multiplexed SSH channels, so the protocol has to authenticate in-band.
- tradeoff: unauthenticated peers can still reach the whole control surface (authenticate, setpeerinfo, the token verify commands) and can fill the router's input queue. Trust is per link and never revoked short of disconnect.
- significance: the router's line 571 check is the only gate between an arbitrary local process and every wavesrv command (file write, run command). Any bug there means local code execution.
- level: V (`pkg/wshutil/wshrouter.go:571` "allow control routes even for untrusted links (for authentication)")

### Leaf vs router link kinds; source-route stamping
- driver: A leaf (one wsh) must be pinned to exactly one identity. A router (a remote connserver) legitimately forwards traffic for many routes behind it.
- alternatives: let every link announce arbitrary routes — worse because a compromised leaf could steal `wavesrv` or another block's route. Alternatively, stamp Source on router links too — not possible, since routers relay traffic from many sources.
- tradeoff: a router link is trusted wholesale. It can announce any bindable route, overwriting a local owner, and it can claim any Source. Remote-host compromise therefore equals routing compromise.
- significance: the zenterm threat model must treat a remote router link as untrusted for anything outside its own `conn:` namespace.
- level: I (likely because remote connservers aggregate many block routes, as the separate LinkKind_Router path and the `RegisterUpstream` trust call suggest)

### Never block the switch: try-send plus unbounded backlog
- driver: One slow consumer (a frozen frontend tab, a stalled SSH channel) must not stall routing for every other peer, and the per-link FIFO order must hold.
- alternatives: a blocking send with a timeout — worse because one stuck link freezes runServer for everyone. Drop on full — worse because RPC responses would be lost silently.
- tradeoff: memory is unbounded. A peer that stops reading makes the server buffer without limit, so a slow-reader peer becomes a DoS vector.
- significance: zenterm must keep non-blocking routing but put a byte/frame cap on each link's backlog, then disconnect the link on overflow.
- level: I (likely because the threshold-only logging at `pkg/wshutil/wshrouter.go:45` shows that observability was chosen over enforcement)

## Zenterm mapping
- `zenterm-rpc::router` keeps the switch model and route-id grammar (with `link:` and `$`-prefixed ids reserved, one source route per leaf, Source stamping). Trust moves to accept time: the only listener is a `0600` UDS, the kernel checks peer UID with `LOCAL_PEERCRED` / `SO_PEERCRED` before a link is created, and there is zero TCP, so there is no unauthenticated control surface.
- Hardening: the per-link backlog and the upstream queue are bounded (frame count plus bytes), with disconnect on overflow. `rpcMap` entries get a TTL equal to the request timeout. An existing route owner is never overwritten silently: rebinding needs an unbind first or fails.
- Router links (remote hosts over SSH) may only announce routes inside their own `conn:<name>/…` namespace and cannot claim a Source outside it.
- Route up/down events are kept as typed `zenterm-wps` events. The global `DefaultRouter` singleton is dropped in favor of an explicitly owned router handle.
