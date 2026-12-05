# pkg/baseds/baseds.go
- source_path: `pkg/baseds/baseds.go`
- source_hash: `93b10faad085b401dabd75480d029f32db4dd50742edc17734a9a160517bf120`
- disposition: harden_port → plt:zenterm-rpc
- depth: how

## What
Leaf package of shared plain data types with no dependencies: `LinkId` (int32 router link handle, `NoLinkId` = 0), `RpcInputChType` (raw message bytes + ingress link id, the unit flowing into the router), and badge types (`Badge`, `BadgeEvent`) used by the `badge` pubsub event.
Consumers: wshutil router/proxy/cmdreader, wshremote badge watcher, wps event payloads, tsgen.
No side effects. Risk: `BadgeId` must be a UUIDv7 only by comment; nothing validates it.

## How
- Exists to break import cycles: router, proxy and RPC packages all need the link id and input-envelope types, so they live in a dependency-free leaf — evidence: `pkg/baseds/baseds.go:4`
- Every inbound message carries its ingress link id so the router can attribute and police the sender (trusted vs untrusted link) — evidence: `pkg/baseds/baseds.go:11`, `pkg/wshutil/wshproxy.go:19`
- Zero is reserved as "no link", so a default-initialized envelope is distinguishable from a real link — evidence: `pkg/baseds/baseds.go:9`
- Badge clear has three modes (clear one oref, clear all, clear by id) in one event struct with optional fields — evidence: `pkg/baseds/baseds.go:24`
- `PidLinked` badges are cleared by a remote watcher when the process exits — evidence: `pkg/baseds/baseds.go:21`, `pkg/wshrpc/wshremote/wshremote.go:141`

## Zenterm mapping
- `zenterm-rpc` keeps a dependency-free `types` module: `LinkId(NonZeroU32)` makes "no link" an `Option` instead of a magic 0.
- Inbound envelope carries the verified peer (UID from `SO_PEERCRED`/`LOCAL_PEERCRED`) alongside the link id, so trust is a property of the envelope, not a lookup.
- Badge ids validated as UUIDv7 at decode.
