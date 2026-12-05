# pkg/util/migrateutil
- folder: `pkg/util/migrateutil`
- depth: how

## What
Single-file package (`migrateutil.go`) wrapping `golang-migrate` to apply embedded SQL migrations to a SQLite store at startup,
with version reporting. Used by each persistent store package.

## How
- Embedded migration FS + sqlite3 driver build the migrator — evidence: `pkg/util/migrateutil/migrateutil.go:35`
- Dirty databases abort startup — evidence: `pkg/util/migrateutil/migrateutil.go:50`
- Up-only, idempotent apply (no-change is success) — evidence: `pkg/util/migrateutil/migrateutil.go:56`

## Zenterm mapping
- `zenterm-core` store: transactional `user_version` migrations over a fresh native schema; no legacy DB import.
