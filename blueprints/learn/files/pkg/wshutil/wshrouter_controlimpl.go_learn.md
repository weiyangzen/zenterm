# pkg/wshutil/wshrouter_controlimpl.go
- source_path: `pkg/wshutil/wshrouter_controlimpl.go`
- source_hash: `3b495fc8d9ac59ea5276b08c90992a338f300091adac707a41001c329d5a3514`
- disposition: harden_port → plt:zenterm-rpc
- depth: how

## What
The router's control-plane command set: the `$control` route served by `WshRouterControlImpl`. Commands:
- route management: `routeannounce` / `routeunannounce` (a downstream router binds or unbinds a route on its link), `controlgetrouteid`, `setpeerinfo`.
- authentication, which is what turns an untrusted link into a trusted leaf or router: `authenticate` (a signed JWT carrying the RpcContext), `authenticatetoken` (a one-shot swap token from the shell-integration token table), and `authenticatejobmanager` (job id plus a per-job secret stored in the DB).
- verify variants (`…verify`), which non-root routers forward to `$control:root`, so only the root router holds the JWT key, the token table and the DB.
It depends on `wavejwt`, `shellutil`'s token swap store, and `wstore`.

## How
- Every authenticate path uses the ingress link id from the response handler, never a claim in the payload, to decide which link becomes trusted — evidence: `pkg/wshutil/wshrouter_controlimpl.go:95`, `pkg/wshutil/wshrouter_controlimpl.go:113`
- JWT auth: the root checks the signature (in `wavejwt`), then a consistency rule. A router must have no route id and no proc route, and a leaf must have one of them. A leaf's route id is derived from the context (`GenerateRouteId`), so the peer cannot pick an arbitrary string — evidence: `pkg/wshutil/wshrouter_controlimpl.go:100`, `pkg/wshutil/wshrouter_controlimpl.go:292`
- Swap tokens are consumed on first use (get-and-remove) and cannot authenticate routers. The response returns the env and init script bound to the token — evidence: `pkg/wshutil/wshrouter_controlimpl.go:124`, `pkg/wshutil/wshrouter_controlimpl.go:132`
- Delegated verification: a non-root router forwards token or job checks to `$control:root` over its own upstream rpc, so secrets never leave the root — evidence: `pkg/wshutil/wshrouter_controlimpl.go:193`, `pkg/wshutil/wshrouter_controlimpl.go:277`
- Job manager auth compares the presented token to the stored one with plain string inequality, which is not constant-time — evidence: `pkg/wshutil/wshrouter_controlimpl.go:268`
- `routeannounce` binds the request's Source to the ingress link as a non-source route. That succeeds only if the link is trusted and of router kind (enforced in `bindRouteLocally`) — evidence: `pkg/wshutil/wshrouter_controlimpl.go:38`
- `setpeerinfo` finds the link by the claimed Source. An untrusted link has no Source stamping, so it can relabel another proxy's peer info (debug label only) — evidence: `pkg/wshutil/wshrouter_controlimpl.go:75`
- The trust then bind sequence ignores the error that `bindRoute` returns, so a failed bind still leaves the link trusted — evidence: `pkg/wshutil/wshrouter_controlimpl.go:117`

## Zenterm mapping
- `zenterm-rpc::control` keeps a small explicit control route. Local peers authenticate through the kernel (`0600` UDS + `LOCAL_PEERCRED` / `SO_PEERCRED` UID equal to the daemon UID), with zero TCP, so the JWT path disappears locally. Remote peers authenticate inside the already host-key-verified russh channel.
- One-shot tokens are compared in constant time (`subtle::ConstantTimeEq`) and held as `SecretString`. A failed bind rolls back trust atomically. `setpeerinfo` applies only to the caller's own link.
