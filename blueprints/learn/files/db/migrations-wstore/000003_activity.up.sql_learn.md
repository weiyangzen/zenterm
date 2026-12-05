# db/migrations-wstore/000003_activity.up.sql
- source_path: `db/migrations-wstore/000003_activity.up.sql`
- source_hash: `328c97b2d28647923845affcc2662aa7d927a539cfed77c36357f9f4b7719c50`
- disposition: redesign_clean → plt:zenterm-store
- depth: how

## What
Creates `db_activity`, a per-day telemetry aggregate (keyed by day string) with an `uploaded` flag, JSON counters, timezone and client build info. Written and read only by the telemetry package, which batches up to 30 un-uploaded days for the cloud endpoint. Not part of the object model.

## How
- Day string primary key gives one upsert-able row per local day — evidence: `db/migrations-wstore/000003_activity.up.sql:2`
- `uploaded` flag implements an outbox pattern for at-least-once telemetry upload — evidence: `db/migrations-wstore/000003_activity.up.sql:3`
- Consumer selects pending rows newest-first with a 30-row cap — evidence: `pkg/telemetry/telemetry.go:443`

## Zenterm mapping
- Dropped entirely: telemetry is out of scope (DEC-03) and zenterm-store has no activity table or upload outbox.
