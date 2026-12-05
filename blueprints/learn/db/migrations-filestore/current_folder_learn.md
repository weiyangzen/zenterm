# db/migrations-filestore/ (folder)
- folder: `db/migrations-filestore`

## What
Migration directory for `filestore.db`. A single version (000001) creates `db_wave_file` (per (zone, name) metadata: size, timestamps, JSON opts and meta) and `db_file_data` (content split into fixed parts keyed by part index), plus a down script dropping both. The schema has never changed since its introduction, so the block-file model has been stable while the object model churned.

## How
- File identity is (zoneid, name), zone normally being the owning block OID — evidence: `db/migrations-filestore/000001_init.up.sql:9`
- Content is stored as independently replaceable parts — evidence: `db/migrations-filestore/000001_init.up.sql:17`
- Options (circular, maxsize, ijson) are JSON so new flags need no DDL — evidence: `db/migrations-filestore/000001_init.up.sql:7`
- Applied by the filestore init before the flusher starts — evidence: `pkg/filestore/blockstore_dbsetup.go:41`

## Why
### Part-table layout instead of one blob per file
- driver: appends and circular overwrites must touch only the bytes that changed.
- alternatives: one BLOB column per file — worse because SQLite rewrites the whole value on every update.
- tradeoff: reads spanning many parts need a multi-row fetch and reassembly in Go.
- significance: the part index is the unit of write amplification and of circular reuse; it is the core of the block-file contract.
- level: I (likely because the Go side writes only dirty parts via upsert, `pkg/filestore/blockstore_dbops.go:108`)

### No foreign keys to the object store
- driver: the file store is a separate DB file, so a FK to `db_block` is impossible.
- alternatives: put files in the object DB — rejected upstream for connection contention (see `db` folder note).
- tradeoff: orphan files possible if async zone delete fails.
- significance: zone-based cleanup by the object store is required for correctness.
- level: V (`pkg/wstore/wstore_dbops.go:289` comment on spawning cleanup separately)

## Zenterm mapping
- zenterm-store re-creates the two-table (file + parts) layout natively inside the single `0600` WAL DB with FK cascade from `block`, keeping (block, name) identity and part-indexed circular semantics; no migration chain.
