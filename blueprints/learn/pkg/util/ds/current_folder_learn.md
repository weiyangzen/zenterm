# pkg/util/ds
- folder: `pkg/util/ds`
- depth: how

## What
Small generic concurrent data structures. `syncmap.go` is a mutex-guarded typed string map with atomic insert-if-absent,
compare-and-set and get-or-create; `expmap.go` is a mutex-guarded map with per-entry expiry purged lazily via a time-ordered heap;
`syncmap_test.go` covers basic SyncMap behavior. Leaf package (only external dep: `gods` binary heap).

## How
- Both structures use one coarse mutex per instance — evidence: `pkg/util/ds/syncmap.go:9`
- Get-or-create calls the factory under the lock for exactly-once creation — evidence: `pkg/util/ds/syncmap.go:72`
- Expiry is lazy: purge happens at the start of each `Get` — evidence: `pkg/util/ds/expmap.go:84`
- Stale duplicate heap entries are neutralized by re-checking the map's current expiry — evidence: `pkg/util/ds/expmap.go:75`

## Zenterm mapping
- Disappears into Rust idioms in `zenterm-core`: `dashmap`/`Mutex<HashMap>` for SyncMap, a TTL cache (`moka` or heap+`Instant`) for ExpMap.
