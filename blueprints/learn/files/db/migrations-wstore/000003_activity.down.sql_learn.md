# db/migrations-wstore/000003_activity.down.sql
- source_path: `db/migrations-wstore/000003_activity.down.sql`
- source_hash: `1f683ee72fe6979017aff5c5bf05d716790921e5b8b2754b5496ecfa0181aaae`
- disposition: redesign_clean → plt:zenterm-store
- depth: how

## What
Down migration dropping the telemetry `db_activity` table. Never invoked at runtime.

## How
- Single unconditional drop with no trailing newline — evidence: `db/migrations-wstore/000003_activity.down.sql:1`
- Table owner is the telemetry package — evidence: `pkg/telemetry/telemetry.go:352`
- Migrate helper applies only Up — evidence: `pkg/util/migrateutil/migrateutil.go:55`

## Zenterm mapping
- Dropped with telemetry (DEC-03); nothing to carry over.
