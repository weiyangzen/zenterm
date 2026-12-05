# pkg/service/blockservice
- folder: `pkg/service/blockservice`
- depth: why

## What
Single file `blockservice.go`: the block-scoped frontend service (registered as `block`). Methods: controller runtime status, terminal state snapshot persistence into blockfiles (`cache:term:full|preview` with `ptyoffset`/`termsize` meta), and queueing a `cleanuporphaned` layout action. It is exported as a package-level singleton instance rather than a fresh struct.

## How
- Registered via its singleton instance in the service map — evidence: `pkg/service/service.go:25`, `pkg/service/blockservice/blockservice.go:25`
- Snapshot persistence goes through filestore with the PTY offset recorded as file meta — evidence: `pkg/service/blockservice/blockservice.go:55`, `pkg/service/blockservice/blockservice.go:63`
- Layout effects only via the wcore action queue — evidence: `pkg/service/blockservice/blockservice.go:83`

## Why
### Block runtime concerns kept apart from generic object CRUD
- driver: terminal snapshots and controller status touch `blockcontroller` and `filestore`, not just the object store.
- alternatives: fold into `objectservice` — worse because generic CRUD would then import controller and filestore packages.
- tradeoff: one more tiny package.
- significance: keeps `objectservice` dependency-light; zenterm mirrors this by keeping snapshot logic in the term leaf.
- level: I (likely because this is the only service importing `blockcontroller` and `filestore` together, `pkg/service/blockservice/blockservice.go:12`)

### Snapshot keyed by PTY byte offset
- driver: restore a terminal fast from a serialized screen, then replay only output written after the snapshot.
- alternatives: replay the full PTY log on reload — worse for large scrollback.
- tradeoff: snapshot and log must agree on the offset; mismatches show duplicated or missing output.
- significance: the offset contract is what zenterm's durable-job resume must preserve.
- level: I (likely because `ptyoffset` is stored next to `termsize` for exactly this resume, `pkg/service/blockservice/blockservice.go:60`)

## Zenterm mapping
- Snapshot/offset semantics → `zenterm-durable-job` + `zenterm-term-view` (term leaf), stored via `zenterm-store` blockfiles with a size cap; orphan cleanup → `zenterm-layout` reconciliation; status query → typed `zenterm-rpc` over `0600` UDS + PEERCRED.
