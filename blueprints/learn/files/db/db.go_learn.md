# db/db.go
- source_path: `db/db.go`
- source_hash: `3a8c3836860e27593cee2b3022cf154990c3463c740a963d9e571495315a9f08`
- disposition: redesign_clean → plt:zenterm-store
- depth: how

## What
Tiny Go package whose only job is to compile the two SQL migration directories into the server binary as read-only embedded filesystems: one for the block-file store (`migrations-filestore`) and one for the object store (`migrations-wstore`). It has no logic, no side effects at import time, and no dependencies besides the standard embed facility. Consumers are the two store setup files, which hand the embedded FS to the shared migrate helper on startup. Risk: because the SQL is baked in, a binary always migrates the user's DB forward to its own schema version on boot; there is no opt-out and a downgrade leaves a "future" schema the older binary refuses (dirty/unknown version).

## How
- One embedded FS per store keeps the two SQLite files' schema histories independent (separate version counters) — evidence: `db/db.go:8`
- The wstore FS is exported separately so `wstore` can migrate without touching the filestore — evidence: `db/db.go:11`
- Consumers pass the FS plus the directory name to the generic migrate helper, which reads files by the golang-migrate `NNNNNN_name.up/down.sql` naming convention — evidence: `pkg/util/migrateutil/migrateutil.go:26`
- Migration runs inside store init before any query, so schema is guaranteed current before the first read — evidence: `pkg/wstore/wstore_dbsetup.go:36`
- The filestore is migrated the same way from its own init — evidence: `pkg/filestore/blockstore_dbsetup.go:41`

## Zenterm mapping
- zenterm-store keeps the "schema compiled into the binary, applied before first use" property, but as a single `CREATE TABLE IF NOT EXISTS` bootstrap plus a `PRAGMA user_version` stamp rather than an embedded migration chain (DEC-06).
- zenterm merges object rows and block-file parts into one `0600` SQLite WAL file owned by `zenterm-store`, so there is one embedded schema, not two.
