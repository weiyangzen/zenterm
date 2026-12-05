# pkg/wshrpc/wshclient/barerpcclient.go
- source_path: `pkg/wshrpc/wshclient/barerpcclient.go`
- source_hash: `e7a157d11082a6d601ccc5670136f4f225683836a2d7818627ffdcfb102b970b`
- disposition: harden_port → plt:zenterm-rpc
- depth: how

## What
Lazily creates a process-wide "bare" RPC client: an in-process `WshRpc` with an empty server implementation, registered on the default router as a trusted leaf under a random `bare:<uuid>` route, and wires the WPS broker to publish through the router. Used by in-process code (e.g. the local remote-server impl, job controller) that needs to issue RPCs without being a real peer. `GetBareRpcClientRouteId` returns its route so replies and events can be addressed back.

## How
- Created once via `sync.Once`; all in-process callers share one client and one route — evidence: `pkg/wshrpc/wshclient/barerpcclient.go:27`
- Route id is a fresh random uuid with a `bare:` prefix, so it is unguessable but unannounced to external peers — evidence: `pkg/wshrpc/wshclient/barerpcclient.go:29`
- Registered as a trusted leaf directly (no authentication step) because it lives in the server process — evidence: `pkg/wshrpc/wshclient/barerpcclient.go:31`
- The registration error is deliberately ignored on the reasoning that the route is always valid — evidence: `pkg/wshrpc/wshclient/barerpcclient.go:30`
- Its server impl is an empty struct satisfying the marker interface, so incoming commands to this route find no handler — evidence: `pkg/wshrpc/wshclient/barerpcclient.go:16`
- Side effect: (re)binds the WPS broker's outbound client to the default router — evidence: `pkg/wshrpc/wshclient/barerpcclient.go:32`

## Zenterm mapping
- `zenterm-srv` in-process callers use direct async function calls into service objects rather than a loopback RPC peer; where a route identity is needed it is an internal `RouteId::Internal(kind)` that cannot be claimed by any socket peer.
- Trust for in-process routes is a type-level fact (constructed only inside the daemon), never a runtime flag a link could acquire.
