# pkg/util/migrateutil/migrateutil.go
- source_path: `pkg/util/migrateutil/migrateutil.go`
- source_hash: `03bad5cde0300cff2cdf7807b46638446dff94efe348cf05231090ef0625ecfd`
- disposition: port_p1 → plt:zenterm-core
- depth: how

## What
Thin wrapper over `golang-migrate` for SQLite stores. Builds a migrator from an embedded filesystem of numbered SQL migration files
and an open `*sql.DB`, reads the current schema version, refuses to proceed on a "dirty" (half-applied) database, applies all pending
up-migrations, and logs the version transition. Called at startup by each store (object store, file store) with its own store name
and migration directory. Side effects: schema changes and log lines.

## How
- Migrations are sourced from an `fs.FS` (embedded into the binary) via the iofs source driver, bound to the sqlite3 database driver — evidence: `pkg/util/migrateutil/migrateutil.go:27`
- "No version yet" is normalized to version 0, not an error, so a fresh DB migrates from scratch — evidence: `pkg/util/migrateutil/migrateutil.go:20`
- A dirty flag (previous migration failed mid-way) aborts startup rather than guessing repair — evidence: `pkg/util/migrateutil/migrateutil.go:49`
- "No change" from the up-run is treated as success; only a version delta is logged — evidence: `pkg/util/migrateutil/migrateutil.go:56`
- Migrations are forward-only here (no down path invoked) — evidence: `pkg/util/migrateutil/migrateutil.go:55`

## Zenterm mapping
- Replaced in `zenterm-core` by an embedded, ordered list of SQL steps tracked with SQLite `PRAGMA user_version` (or `rusqlite_migration`), each step in one transaction so there is no "dirty" state.
- Zenterm uses a fresh native schema and does not migrate legacy waveterm.db; the store is 0600 WAL with prepared statements only.
