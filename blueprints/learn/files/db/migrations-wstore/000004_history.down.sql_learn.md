# db/migrations-wstore/000004_history.down.sql
- source_path: `db/migrations-wstore/000004_history.down.sql`
- source_hash: `2688b1c6df779ae4fdef4eb8659f83a1fb0b37acd2e190b25f6e1b44a3e69bf2`
- disposition: redesign_clean → plt:zenterm-store
- depth: how

## What
Down migration dropping the legacy `history_migrated` table. Never invoked at runtime.

## How
- Single unconditional drop — evidence: `db/migrations-wstore/000004_history.down.sql:1`
- The only writer is the old-history importer — evidence: `pkg/wstore/wstore_dboldmigration.go:83`
- Migrate helper applies only Up — evidence: `pkg/util/migrateutil/migrateutil.go:55`

## Zenterm mapping
- Dropped (DEC-06); no legacy history bridge.
