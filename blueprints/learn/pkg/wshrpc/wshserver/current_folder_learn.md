# pkg/wshrpc/wshserver
- folder: `pkg/wshrpc/wshserver`
- depth: why

## What
wavesrv's handler for the wsh RPC interface. `wshserver.go` implements most commands as thin adapters onto domain packages (store, layout/core, block controllers, file system abstraction, events, config, connections, secrets, jobs, builder, telemetry). `resolvers.go` turns friendly ids (`this`, `tab:2`, block number, view instance, short uuid) into ORefs. `wshserverutil.go` creates the singleton main client that `cmd/server` registers as a trusted leaf on the default route. Every command here is reachable by any link the router has marked trusted; there is no per-command authorization and only spot input validation (temp-file names, telemetry keys, term debug size).

## How
- Main handler is one singleton registered at boot under the default route — evidence: `cmd/server/main-server.go:387`
- Event subscribe/publish use the router-stamped rpc source from context as identity — evidence: `pkg/wshrpc/wshserver/wshserver.go:511`
- Secrets, config and exec handlers forward caller data without caller checks — evidence: `pkg/wshrpc/wshserver/wshserver.go:1467`
- Relative id resolution uses the request's claimed block id — evidence: `pkg/wshrpc/wshserver/resolvers.go:83`
- Full meta maps are logged on update — evidence: `pkg/wshrpc/wshserver/wshserver.go:179`

## Why
### Thin adapter layer over domain packages
- driver: keep RPC concerns (decode, context, error wrapping) out of domain code so the same domain functions serve HTTP services, RPC and internal callers.
- alternatives: domain packages implement RPC methods directly — worse because domain packages would import wshrpc/wshutil and form cycles.
- tradeoff: a 1.5k-line file of mostly forwarding code versus clean domain packages.
- significance: the adapter is the natural place for authorization, yet it has none; zenterm puts capability checks exactly at this seam.
- level: I (likely because the handlers are mostly one-line delegations to `wcore`, `wshfs`, `wconfig`, `secretstore`)
### Resolvers split from the handler file
- driver: id grammar is CLI-facing and grows independently (views, short uuids) from command handlers.
- alternatives: resolve ids client-side in wsh — worse because layout and DB state live in wavesrv.
- tradeoff: a server round-trip per resolution versus authoritative answers.
- significance: resolution must be anchored to authenticated identity; anchoring to a claimed block id lets a caller act "as" another block.
- level: I (likely because `ResolveIdsCommand` is the only consumer and needs `wstore` layout access)
### Trust delegated entirely to router link state
- driver: one place (router) decides trusted vs untrusted links; handlers stay simple.
- alternatives: per-handler checks of caller route/UID — worse for them because remote wsh callers have no OS identity on the wavesrv host.
- tradeoff: simplicity versus all-or-nothing access: a leaked token yields secrets, config and exec.
- significance: zenterm must add a second gate (capability tier per command) after link authentication.
- level: V (`pkg/wshutil/wshrouter.go:571` "allow control routes even for untrusted links (for authentication)")

## Zenterm mapping
- `zenterm-srv` handler crate: thin adapters kept, each registered with a capability; dispatcher enforces PEERCRED UID (`0600` UDS, zero TCP) + route + capability before calling.
- Identity-relative resolution (`this`) uses the authenticated route only.
- Redacting log formatter for meta/config; secrets never logged or returned in bulk; exec via validated argv only.
