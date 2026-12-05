# pkg/wps
- folder: `pkg/wps`
- depth: why

## What
Wave PubSub: the in-process event broker that every backend component and every connected RPC route uses for push notifications.
- `wps.go` — the broker (subscriptions by event → all/exact/wildcard scopes, fan-out through an injected `Client`, bounded per-(event, scope) history).
- `wpstypes.go` — wire types (`WaveEvent`, `SubscriptionRequest`, `WSFileEventData`) and the event-name registry.
Upstream collaborators: wshserver exposes publish/subscribe/history RPCs; the router implements `Client` and calls `UnsubscribeAll` on link-down; store, blockcontroller, wconfig, wshremote publish.

## How
- Broker is a single global guarded by one mutex; subscriber ids are router route ids — evidence: `pkg/wps/wps.go:46`, `pkg/wshrpc/wshserver/wshserver.go:527`
- Wildcard scopes use colon segments with `*` (one segment) and terminal `**` (rest) — evidence: `pkg/wps/wps.go:52`, `pkg/util/utilfn/utilfn.go:805`
- History capped at 4096 per key, keys unbounded — evidence: `pkg/wps/wps.go:18`, `pkg/wps/wps.go:210`
- Delivery is through the `Client` interface set at server start — evidence: `pkg/wps/wps.go:20`, `cmd/server/main-server.go:388`
- Event payloads are typed only by convention comments plus a codegen registry — evidence: `pkg/wps/wpstypes.go:10`

## Why
### Separate package for pubsub, below the RPC transport
- driver: both the server handlers and the router need the broker, and the router must not depend on handler code.
- alternatives: embed pubsub in wshutil router — worse because the router would carry event semantics and wps could not be unit-tested without links.
- tradeoff: a global singleton (`Broker`) rather than an injected instance makes tests share state.
- significance: dependency direction wshutil/wshserver → wps is what lets zenterm make `zenterm-wps` a leaf crate under `zenterm-rpc`.
- level: V (`pkg/wps/wps.go:15` "this broker interface is mostly generic")

### Types split from broker logic
- driver: event constants and payload types are consumed by codegen (tsgen) and many publishers that do not need broker internals.
- alternatives: one file — workable, but codegen and publishers would import mutex-bearing code for constants.
- tradeoff: three-place manual registration (constant, list, tsgen) can drift.
- significance: zenterm collapses the three places into one Rust enum so drift becomes a compile error.
- level: V (`pkg/wps/wpstypes.go:10` "IMPORTANT: When adding a new event constant, you MUST also ...")

### No authorization in the broker
- driver: all peers were assumed to be trusted local components after RPC auth.
- alternatives: per-event ACLs keyed by route kind — not implemented upstream.
- tradeoff: any authenticated route can `AllScopes`-subscribe to any event or publish any event with arbitrary persist.
- significance: in zenterm the broker is a trust boundary; authorization keyed by verified peer identity is required.
- level: I (likely because the only external peers were wsh processes holding the auth key)

## Zenterm mapping
- `zenterm-wps`: typed event enum, `*`/`**` grammar preserved, fixed-capacity ringbuffers plus global key cap, per-subscriber bounded queues.
- Subscribe/publish authorized against the `0600` UDS + `SO_PEERCRED`/`LOCAL_PEERCRED` peer; `Sender` server-stamped; zero TCP.
