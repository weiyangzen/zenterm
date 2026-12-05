# pkg/wshrpc/wshserver/wshserverutil.go
- source_path: `pkg/wshrpc/wshserver/wshserverutil.go`
- source_hash: `1d4b114a905b7a19f05f8704dd2666419a3edfe4c7fd74f5fa4669a1dfef2f89`
- disposition: harden_port → plt:zenterm-rpc
- depth: how

## What
Holds default channel sizes (32 in/out) and the lazily created main wavesrv RPC client: a `WshRpc` whose server impl is `WshServerImpl`. At startup `cmd/server` registers this client on the default router as a trusted leaf under the default `wavesrv` route, making it the handler of all unrouted commands. Small, but it is the hinge between the router and the full privileged command set.

## How
- Main client is a `sync.Once` singleton so exactly one wavesrv handler exists per process — evidence: `pkg/wshrpc/wshserver/wshserverutil.go:23`
- Constructed with an empty `RpcContext` (no route, no block): its identity comes purely from the router registration — evidence: `pkg/wshrpc/wshserver/wshserverutil.go:24`
- Default in/out channel capacity is 32 messages, the bounded queue between router and handler — evidence: `pkg/wshrpc/wshserver/wshserverutil.go:14`
- Registered as a trusted leaf at the default route during server boot — evidence: `cmd/server/main-server.go:387`

## Zenterm mapping
- `zenterm-srv` constructs its root service once at boot and hands it to the UDS acceptor; queue depths are explicit bounded channels with backpressure metrics.
- The root handler never shares a trust tier with socket peers: socket peers get a capability-filtered view of it.
