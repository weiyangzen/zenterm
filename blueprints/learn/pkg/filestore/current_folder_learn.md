# pkg/filestore/ (folder)
- folder: `pkg/filestore`

## What
The block-file ("wave file") store: named byte files scoped to a zone (block OID), backed by `filestore.db` and fronted by a write-back cache. Files: `blockstore.go` (public API, WaveFile type, circular/ijson rules, flusher), `blockstore_cache.go` (cache entries, locking, part-wise read/write), `blockstore_dbops.go` (SQL), `blockstore_dbsetup.go` (open/migrate DB, tx wrappers), `blockstore_test.go`. Used for terminal output (circular `term` file), cached term state, env, job output and ijson documents. Depends on `db` (schema), `pkg/util/migrateutil`, `pkg/wavebase`, `pkg/wshrpc` (FileOpts/FileMeta types), `pkg/ijson`.

## How
- Single global store instance shared by all callers — evidence: `pkg/filestore/blockstore.go:49`
- Writes go to cache, flushed every 5 s by a background goroutine; shutdown performs a final flush — evidence: `cmd/server/main-server.go:88`
- Per-file locks with pinned entries allow parallel work on different files — evidence: `pkg/filestore/blockstore_cache.go:128`
- Circular files are a part-aligned ring with logical size — evidence: `pkg/filestore/blockstore.go:125`
- Deleting a block triggers asynchronous zone deletion from the object store — evidence: `pkg/wstore/wstore_dbops.go:293`

## Why
### File store split into API / cache / dbops / dbsetup files
- driver: separate concerns of policy (validation, circular rules), concurrency (cache + locks), and persistence (SQL), all within one package to share unexported types.
- alternatives: a separate cache package — worse because cache entries need intimate access to WaveFile internals and SQL helpers.
- tradeoff: package-level globals (`WFS`, `globalDB`, `partDataSize`) make it a singleton that tests mutate.
- significance: the dbops layer is the only place SQL lives, so swapping storage only touches one file.
- level: I (likely because `pkg/filestore/blockstore_dbsetup.go:6` describes itself as the setup-only layer)

### Separate package from the object store (wstore)
- driver: different data shape (byte streams vs JSON objects) and different write pattern (high-frequency appends).
- alternatives: put files in wstore — worse because wstore transactions also collect object update events, which byte appends must not trigger.
- tradeoff: cross-store consistency handled by convention (zone = block OID, async cleanup).
- significance: dependency direction is wstore → filestore (object deletion cleans files), never the reverse.
- level: I (likely because only `pkg/wstore/wstore_dbops.go:293` calls into filestore from wstore and filestore imports no object packages)

### Global singleton write-back cache
- driver: many goroutines (one per block controller) append concurrently; one shared cache coalesces their writes into batched flushes.
- alternatives: per-controller buffers — worse because readers (RPC file reads) would need to locate and merge them.
- tradeoff: crash window up to one flush period; process-wide state.
- significance: readers always see the latest bytes because reads merge cache over DB.
- level: V (`pkg/filestore/blockstore.go:7` "it is not a read cache (reads still go to the DB -- unless items are in the cache)")

## Zenterm mapping
- Folded into zenterm-store (`block_file` + parts tables in the single `0600` WAL DB) per the disposition "block files folded into store"; preserved: zone=block namespace, circular ring with logical size and adjusted read offsets, synchronous delete, per-file locking.
- Hardened: bounded memory, explicit shutdown flush with error reporting, FK cascade instead of async orphan cleanup; ijson dropped (DEC-03).
