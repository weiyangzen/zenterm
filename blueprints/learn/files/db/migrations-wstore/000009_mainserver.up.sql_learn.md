# db/migrations-wstore/000009_mainserver.up.sql
- source_path: `db/migrations-wstore/000009_mainserver.up.sql`
- source_hash: `5652d88dd4b2d35af19e20575649909817079f594b269ff14a405f64204971bc`
- disposition: redesign_clean → plt:zenterm-store
- depth: how

## What
Adds `db_mainserver`, a singleton-style WaveObj (same oid/version/data shape) describing the local main server instance (used by job/durable-session features to identify the owning server). `IF NOT EXISTS` makes it safe on DBs where the table was created out of band.

## How
- Idempotent creation guard, first use of `IF NOT EXISTS` in the chain — evidence: `db/migrations-wstore/000009_mainserver.up.sql:1`
- Same three-column object shape so generic object ops apply — evidence: `db/migrations-wstore/000009_mainserver.up.sql:3`
- Otype constant `mainserver` maps to this table — evidence: `pkg/waveobj/wtype.go:31`

## Zenterm mapping
- zenterm-srv identity (instance id, socket path, start time) is runtime state of `zenterm-srv`, not a persisted object; no mainserver table in the native schema.
