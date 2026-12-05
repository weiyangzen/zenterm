# pkg/wstore/wstore.go
- source_path: `pkg/wstore/wstore.go`
- source_hash: `c9ce0514e051ce666b9ba10a3e54b2884458e77d5528c843469caa540b7955ec`
- disposition: redesign_clean → plt:zenterm-store
- depth: why

## What
Package entry for the object store. On package init it registers every wave object type with the `waveobj` registry, so any binary linking `wstore` can (de)serialize objects. Holds the process-wide cached client id (`SetClientId`/`GetClientId`, panics in dev mode if read before set). Provides two transactional domain helpers: `UpdateTabName` (load tab, set name, update) and `UpdateObjectMeta` (load any object by ORef, apply `waveobj.MergeMeta`, write back). `UpdateObjectMeta` is the backend half of every `SetMeta` RPC and UI meta change; its writes go through `DBUpdate`, which bumps version and records a context update.

## How
- Type registration is a side effect of importing the store package (Go `init`), iterating the canonical list from `waveobj` — evidence: `pkg/wstore/wstore.go:15`, `pkg/waveobj/wtype.go:357`
- Client id is a mutex-guarded global; empty value is tolerated outside dev mode because `wsh` links the package but must not use it — evidence: `pkg/wstore/wstore.go:32`, `pkg/wstore/wstore.go:37`
- Meta update is a single read-modify-write inside `WithTx`, so concurrent meta patches serialize on the one SQLite connection and none is lost — evidence: `pkg/wstore/wstore.go:58`, `pkg/wstore/wstore_dbsetup.go:55`
- Missing object returns the package sentinel `ErrNotFound`; empty ORef is rejected up front — evidence: `pkg/wstore/wstore.go:59`, `pkg/wstore/wstore.go:64`
- A nil meta is normalized to an empty map before merging, so the merge never sees nil — evidence: `pkg/wstore/wstore.go:67`
- Tab rename reports not-found as an error but performs no name validation (any string, any length) — evidence: `pkg/wstore/wstore.go:46`, `pkg/wstore/wstore.go:50`

## Why
### Server-side read-modify-write merge instead of client-sent full objects
- driver: many writers (UI, `wsh setmeta`, controllers) patch disjoint meta keys of the same block concurrently.
- alternatives: client sends whole object with its meta (the `UpdateObject` path) — worse because the last writer clobbers keys written by others since the client copy may be stale.
- tradeoff: patch semantics (`MergeMeta`) must be learned by every caller (null deletes, `ns:*` clears, `display:*` gated by `mergeSpecial`).
- significance: zenterm-store must keep patch-based meta updates as the primary write path; fixtures compare merge results.
- level: I (likely because `UpdateObjectMeta` loads the current object inside the transaction before merging, `pkg/wstore/wstore.go:62`, while the service exposes it as a separate RPC from whole-object update, `pkg/service/objectservice/objectservice.go:121`)

### Registry populated by the store package, not by waveobj itself
- driver: `waveobj` must stay a dependency-free leaf (types only) that the RPC/codegen layers can import; registration is only needed where objects are decoded from storage.
- alternatives: register in `waveobj` init — equally simple, but would make every type list change a waveobj concern and mixes reflection setup into the type package.
- tradeoff: any binary that decodes wave objects without importing `wstore` hits "unknown otype"; correctness depends on import side effects.
- significance: in Rust the trait-based `Entity` registry is static; no init-order hazard to replicate.
- level: I (likely because `wstore` is the first consumer that needs `FromJson` on DB blobs, `pkg/wstore/wstore_dbops.go:116`)

### Cached client id with dev-mode panic
- driver: client id is read on hot paths (event routing, workspace creation) and must not cost a DB query each time.
- alternatives: query `db_client` on demand — worse for latency and awkward inside nested transactions.
- tradeoff: global mutable state; correctness depends on startup ordering, which is why dev mode panics on empty.
- significance: zenterm should pass an `AppIdentity`/`ClientId` handle explicitly to the store at open time instead of a global.
- level: V (`pkg/wstore/wstore.go:32` comment: "in the main server, this will not return empty string ... it does return empty in wsh, but all wstore methods are invalid in wsh mode")

## Zenterm mapping
- `zenterm-store::Store::update_meta(ref, patch, opts) -> ChangeSet` keeps the transactional merge; meta patch semantics live in `zenterm-core::MetaMap::merge`.
- Add input validation on names (length cap, control-char stripping) — upstream accepts anything; the zenterm worktree-name regex `^[A-Za-z0-9._-]{1,48}$` applies to Layer-2 GitWorktree tabs.
- Replace import-side-effect registration and global client id with an explicit `Store::open(path, identity)` handle.
