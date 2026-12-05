# db/ (folder)
- folder: `db`

## What
Top-level home of WaveTerm's persisted schema history. Contains `db.go` (embeds both migration directories into the binary) and two migration directories: `migrations-filestore/` (one migration: wave-file metadata + part data) and `migrations-wstore/` (11 migrations: generic WaveObj tables, layout, telemetry tables, legacy history bridge, JSON data fixes for block parents, workspace active tab, AI meta purge, pinned-tab merge, mainserver and job tables). The folder holds no runtime logic; it is consumed by `pkg/wstore` and `pkg/filestore` setup via the shared golang-migrate wrapper.

## How
- Each store gets its own embedded migration FS and its own version counter — evidence: `db/db.go:8`
- Migrations are applied forward-only on every boot; a dirty DB aborts startup — evidence: `pkg/util/migrateutil/migrateutil.go:49`
- Object tables share one (oid, version, data JSON) shape so new object types are a one-table migration — evidence: `db/migrations-wstore/000001_init.up.sql:1`
- Schema evolution of object contents is done with SQLite JSON1 in-place rewrites rather than column changes — evidence: `db/migrations-wstore/000010_merge_pinned_tabs.up.sql:3`

## Why
### Schema lives in its own package, separate from store logic
- driver: Go `embed` can only reach files under the embedding package's directory; a root-level `db` package lets both `pkg/wstore` and `pkg/filestore` import their SQL without duplicating it.
- alternatives: embed SQL inside each store package — workable but scatters schema; build-time codegen — worse because adds a toolchain step.
- tradeoff: an extra import hop and a package with no behavior, in exchange for one reviewable place for all DDL.
- significance: keeps the dependency direction store → schema, never schema → store; the schema has no knowledge of Go types.
- level: I (likely because `db/db.go:8` is the package's only content and both stores import it)

### Two databases (object store and file store) instead of one
- driver: block-file traffic (PTY output flushes, large blobs) is high volume and bursty, while object updates are small and latency-sensitive for UI events.
- alternatives: one DB with all tables — worse under `MaxOpenConns(1)` because a large output flush would block object reads/writes.
- tradeoff: no cross-DB transactions, so block delete must clean its files asynchronously and can leave orphans if that goroutine fails.
- significance: the async zone cleanup after block deletion exists only because of this split.
- level: V (`pkg/wstore/wstore_dbops.go:289` "we spawn a go routine here because we don't want to reuse the DB connection")

### Document-style JSON rows with forward-only migrations
- driver: Go structs evolve frequently; storing whole objects as JSON means most field additions need no migration at all.
- alternatives: normalized relational columns — worse for velocity because every field change needs DDL plus Go mapping.
- tradeoff: relationships live in JSON arrays (no FKs, no indexes), so data fixes need JSON1 surgery and integrity is enforced only in Go.
- significance: explains why 6 of 11 wstore migrations are data rewrites or telemetry tables rather than schema for the core model.
- level: I (likely because only otype/oid/version are columns while every relationship field is inside `data`, see `db/migrations-wstore/000001_init.up.sql:4`)

## Zenterm mapping
- zenterm-store redesigns this whole folder (DEC-06): one `0600` SQLite WAL file, one schema created natively with typed tables for Layer-1 `workspace`, Layer-2 `tab` (Main/TermTab/GitWorktree), `layout`, `block`, `block_file(+parts)`, `job`; FKs with cascade; `PRAGMA user_version` for future evolution; zero legacy migrations or `waveterm.db` import.
- Preserved invariants: UUID OIDs, monotonic per-object version, active tab owned by workspace, ordered tabs, block owner pointer, circular block-file semantics.
- Dropped: telemetry tables, legacy history bridge, AI meta, mainserver table.
