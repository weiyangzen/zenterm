# pkg/wps/wps.go
- source_path: `pkg/wps/wps.go`
- source_hash: `6f33d2f3c18788eb2d661bbc43920c931d71cb73530f5a1d847657ba37252adf`
- disposition: harden_port → plt:zenterm-wps
- depth: why

## What
The Wave PubSub broker: a single process-global `Broker` that maps event name → subscriber route ids, with three subscription kinds (all-scopes, exact scope, wildcard scope), plus an in-memory per-(event, scope) history ("persist") used for late readers.
Entry points: `Subscribe`, `Unsubscribe`, `UnsubscribeAll`, `Publish`, `ReadEventHistory`, `SendUpdateEvents` (fans out store updates as `waveobj:update` scoped by ORef), and `SetClient` which injects the delivery sink (the RPC router).
Data flow: wshserver `EventSubCommand`/`EventPublishCommand` (keyed by the authenticated RPC source route) → broker maps → `Client.SendEvent(routeId, event)` → router delivers to that route.
Dependencies: `utilfn` (slice helpers, `StarMatchString`), `waveobj` (ORef). No I/O itself.
Risks: no authorization on what a route may subscribe to (any route may take `AllScopes` on any event); history bounded per key but the number of keys is unbounded and publisher-controlled; event `Sender` is only defaulted, not enforced.

## How
- One coarse mutex guards subscriptions, the client pointer and persisted history; delivery happens after the lock is released (route ids are collected under lock, then `SendEvent` is called outside), so a slow sink cannot deadlock the broker — evidence: `pkg/wps/wps.go:231`, `pkg/wps/wps.go:251`
- Subscribe is replace-not-merge: an existing subscription of the same route to the same event is removed first, so re-subscribing with different scopes is idempotent — evidence: `pkg/wps/wps.go:74`, `pkg/wps/wps.go:82`
- Scopes containing a `*` or `**` colon-segment go into a separate `StarSubs` map and are matched by linear scan per published scope; exact scopes are a direct map lookup — evidence: `pkg/wps/wps.go:52`, `pkg/wps/wps.go:266`
- Wildcard grammar (in utilfn): segments split on `:`; `*` matches exactly one segment, `**` matches the remainder but only when it is the last pattern segment, otherwise lengths must be equal — evidence: `pkg/util/utilfn/utilfn.go:799`, `pkg/util/utilfn/utilfn.go:805`
- Fan-out deduplicates route ids through a set so a route matched by several scopes receives one copy — evidence: `pkg/wps/wps.go:258`
- Persist is a per-(event, scope) sliding window: the publisher asks for N, clamped to `MaxPersist` = 4096, and each event is also recorded under the empty scope `""` (the "all" history) — evidence: `pkg/wps/wps.go:18`, `pkg/wps/wps.go:200`, `pkg/wps/wps.go:207`
- Window trimming re-slices the tail rather than using a true ring, so the backing array is retained until reallocation; reads return a fresh copy of the last `maxItems` — evidence: `pkg/wps/wps.go:220`, `pkg/wps/wps.go:190`
- Empty subscription records are garbage-collected when the last route leaves, and router link-down calls `UnsubscribeAll` for the dead route — evidence: `pkg/wps/wps.go:156`, `pkg/wshutil/wshrouter.go:843`

## Why
### Delivery sink injected as a `Client` interface
- driver: the broker must deliver over the RPC router, but the router (wshutil) also needs to call into wps on link-down; a direct import would create a cycle.
- alternatives: put the broker inside the router package — worse because pubsub semantics would be welded to transport and unusable in tests without a router.
- tradeoff: a nil client silently drops events (Publish returns early), so startup ordering matters (`SetClient` in main-server).
- significance: dependency direction is transport → wps, never wps → transport; zenterm must keep `zenterm-wps` free of socket code so it can be fuzzed in isolation.
- level: V (`pkg/wps/wps.go:15` "this broker interface is mostly generic; strong typing and event types can be defined elsewhere")

### Scopes as colon-separated strings with `*`/`**` wildcards
- driver: events are naturally scoped by ORef (`block:<uuid>`, `tab:<uuid>`) or connection name, and the UI wants both precise and "all blocks" subscriptions.
- alternatives: topic trees with typed keys or regex patterns — worse because regexes are costly and unbounded, and typed trees need schema per event.
- tradeoff: star subscriptions are matched by O(#star patterns × #scopes) scans on every publish; there is no index and no cap on pattern count.
- significance: the wildcard grammar is an access-scope boundary — a `**` subscription sees every scope for that event; zenterm must authorize subscriptions against the caller's PEERCRED identity/role instead of trusting the pattern.
- level: I (likely because ORef strings are already colon-delimited, so reusing the delimiter made matching trivial)

### Bounded in-memory history instead of durable event log
- driver: late-joining widgets (e.g. sysinfo graphs persist 1024 points) need recent history without a database round-trip.
- alternatives: write events to the SQLite store — worse because high-rate telemetry would thrash the WAL; unbounded lists — worse because memory grows forever.
- tradeoff: the per-key cap (4096) is enforced, but keys are created by publishers (arbitrary event name × every scope + `""`), so total memory is still unbounded; history is lost on restart.
- significance: any bounded-buffer claim must bound keys too; zenterm's ringbuffer needs a global key budget and a fixed event-name allowlist.
- level: V (`pkg/wps/wps.go:18` `MaxPersist` clamp; `pkg/wshrpc/wshremote/sysinfo.go:59` Persist 1024)

### Route id as the subscriber identity
- driver: the router already gives every peer a stable route id, and the server reads it from context (`GetRpcSourceFromContext`), so subscriptions follow the link lifecycle.
- alternatives: per-subscription handles returned to the caller — worse because cleanup on disconnect would require tracking handles separately.
- tradeoff: whoever controls a route controls all its subscriptions; publish `Sender` is caller-supplied and only defaulted to the source, so it is spoofable.
- significance: identity for pubsub equals transport identity; zenterm must derive it from the kernel-verified UDS peer, and overwrite `Sender` unconditionally.
- level: V (`pkg/wshrpc/wshserver/wshserver.go:515` sender only defaulted when empty)

## Zenterm mapping
- `zenterm-wps` keeps the event/scope model and `*`/`**` segment grammar (with `**` terminal-only) but adds a per-subscriber authorization check and a closed enum of event names.
- Replace slice-trim history with a true fixed-capacity ringbuffer per key plus a global cap on (event, scope) keys; reject `Persist` from untrusted peers.
- Delivery stays lock-free-after-collect; per-subscriber bounded queues with drop/disconnect policy so one slow GPUI view cannot back-pressure the daemon.
- Subscriber identity comes from the `0600` UDS + `SO_PEERCRED`/`LOCAL_PEERCRED` verified connection; `Sender` is always server-stamped. Zero TCP.
