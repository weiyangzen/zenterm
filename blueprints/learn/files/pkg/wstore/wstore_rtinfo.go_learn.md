# pkg/wstore/wstore_rtinfo.go
- source_path: `pkg/wstore/wstore_rtinfo.go`
- source_hash: `820fd5ca31947ae3c29fe46d9a9bedc7724304141a2db5b6ac7656446fd29284`
- disposition: redesign_clean → plt:zenterm-store
- depth: how

## What
In-memory runtime-info store: a map from ORef to `waveobj.ObjRTInfo`, guarded by an RW mutex, never persisted. `SetRTInfo` merges a loose `map[string]any` into the typed struct by JSON-tag name; `GetRTInfo` returns a copy; `DeleteRTInfo` drops an entry. Writers: shell controllers / shell-integration handlers and tsunami controller; readers: AI tools and UI RPCs. State is lost on restart by design and emits no object-update events.

## How
- Lazily creates the record on first set — evidence: `pkg/wstore/wstore_rtinfo.go:88`
- Field lookup is by JSON tag (options stripped), rebuilt via reflection on every call; unknown keys are silently ignored — evidence: `pkg/wstore/wstore_rtinfo.go:98`, `pkg/wstore/wstore_rtinfo.go:115`
- A nil value resets the field to its zero value (merge-with-delete semantics like meta) — evidence: `pkg/wstore/wstore_rtinfo.go:20`
- Lenient coercion: ints accept int/int64/float64; maps keep only correctly typed entries; mismatched types are dropped silently — evidence: `pkg/wstore/wstore_rtinfo.go:35`, `pkg/wstore/wstore_rtinfo.go:52`
- Readers get a shallow copy so they cannot mutate stored scalars (map fields remain shared) — evidence: `pkg/wstore/wstore_rtinfo.go:134`
- No automatic cleanup tied to object deletion here; callers must call delete — evidence: `pkg/wstore/wstore_rtinfo.go:141`

## Zenterm mapping
- `zenterm-store` (or `zenterm-core`) keeps an in-memory `RuntimeInfoMap<EntityRef, RuntimeInfo>` with typed `patch` (`Option<Option<T>>` for set/clear) instead of reflection; unknown keys become errors at the RPC edge.
- Changes should publish a lightweight `RuntimeInfoChanged` on `zenterm-wps` so `zenterm-cwd` reacts to `shell:hascurcwd`/cwd without polling; entries are removed when the block is deleted.
