# pkg/baseds
- folder: `pkg/baseds`
- depth: why

## What
Single-file leaf package (`baseds.go`) of dependency-free shared data structures: router `LinkId`, the router input envelope `RpcInputChType` (bytes + ingress link), and badge event types.

## How
- No imports; consumed by wshutil (router, proxy, PTY command reader) and wps payloads — evidence: `pkg/baseds/baseds.go:5`, `pkg/wshutil/wshcmdreader.go:30`
- Ingress link id travels with every inbound message — evidence: `pkg/baseds/baseds.go:13`

## Why
### Dependency-free leaf for cross-cutting types
- driver: Go forbids import cycles; router, proxy, RPC and remote packages all need `LinkId` and the input envelope.
- alternatives: define them in wshutil — would force wps/wshremote/badge publishers to import the router.
- tradeoff: a grab-bag package whose contents (link ids next to badge UI types) have no common theme.
- significance: zenterm keeps a tiny `types` module at the bottom of `zenterm-rpc` and keeps UI payload types (badges) in `zenterm-wps` instead.
- level: V (`pkg/baseds/baseds.go:4` "used for shared datastructures")

### Ingress link id on the envelope
- driver: the router decides trust and source routes per link, so the link must be known for each message.
- alternatives: one goroutine/channel per link with implicit identity — loses the ability to merge inputs into one router loop.
- tradeoff: zero as sentinel needs care.
- significance: in zenterm the envelope carries the kernel-verified peer UID as well, making trust a property of the message.
- level: I (likely because the router multiplexes all links into one input channel)

## Zenterm mapping
- `zenterm-rpc::types`: `LinkId(NonZeroU32)`, envelope `{link, peer_uid, frame}`; badge types move to `zenterm-wps`.
