# pkg/waveobj/ctxupdate.go
- source_path: `pkg/waveobj/ctxupdate.go`
- source_hash: `a8310196a256608f996b46d5bb8f7adcf92015140827e39b14943a3b888c613e`
- disposition: redesign_clean → plt:zenterm-core
- depth: how

## What
Context-scoped collector of `WaveObjUpdate`s produced during a request. A service entry point calls `ContextWithUpdates`; every `DBInsert`/`DBUpdate`/`DBDelete` in `pkg/wstore` records an update keyed by ORef; at the end the service returns the deduplicated list (`ContextGetUpdatesRtn`) to the caller and/or publishes it on the `waveobj:update` event. A stack of maps mirrors nested DB transactions so updates from a rolled-back transaction are discarded. Callers: `pkg/service/*`, `pkg/blockcontroller`, `pkg/wstore` (`WithTx`). In-memory only; not goroutine-safe.

## How
- Opt-in: collection only happens if the context was wrapped; all other functions are no-ops on an unwrapped context, and wrapping is idempotent — evidence: `pkg/waveobj/ctxupdate.go:33`, `pkg/waveobj/ctxupdate.go:76`
- Deduplication by ORef: last write wins within a frame, so N updates to one object yield one update carrying the final object — evidence: `pkg/waveobj/ctxupdate.go:84`
- Nested-tx semantics: begin pushes a frame, commit merges the top frame into its parent, rollback drops it — evidence: `pkg/waveobj/ctxupdate.go:93`, `pkg/waveobj/ctxupdate.go:109`, `pkg/waveobj/ctxupdate.go:124`
- Commit/rollback without a matching begin is a programming error and panics — evidence: `pkg/waveobj/ctxupdate.go:103`, `pkg/waveobj/ctxupdate.go:121`
- Lookup of a single pending update scans frames top-down so the newest uncommitted value wins — evidence: `pkg/waveobj/ctxupdate.go:66`
- Final result flattens all frames into a list; order is map order (unspecified), so consumers must not depend on update ordering — evidence: `pkg/waveobj/ctxupdate.go:132`
- No mutex: the stack is mutated through a shared pointer, so the context must not be used concurrently by multiple goroutines — evidence: `pkg/waveobj/ctxupdate.go:15`

## Zenterm mapping
- `zenterm-store` returns a `ChangeSet` (ordered, deduped `BTreeMap<EntityRef, Change>`) from each `Store::transact` closure instead of smuggling it through a context; commit yields the change set, rollback drops it — same semantics, explicit ownership.
- `zenterm-srv` publishes each committed `Change` on `zenterm-wps` scoped by `EntityRef` string, preserving the "update after commit, never before" invariant.
