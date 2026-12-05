# db/migrations-wstore/000009_mainserver.down.sql
- source_path: `db/migrations-wstore/000009_mainserver.down.sql`
- source_hash: `3990795a2d530e544753e0fb7876c601ced58e20218c02a8aeaa42bc30cc402a`
- disposition: redesign_clean → plt:zenterm-store
- depth: how

## What
Down migration dropping `db_mainserver` with an `IF EXISTS` guard. Never invoked at runtime.

## How
- Guarded drop pairs with the guarded create — evidence: `db/migrations-wstore/000009_mainserver.down.sql:1`
- Table holds otype `mainserver` objects — evidence: `pkg/waveobj/wtype.go:31`
- Migrate helper applies only Up — evidence: `pkg/util/migrateutil/migrateutil.go:55`

## Zenterm mapping
- zenterm-store ships one native schema created at first run (DEC-06: no legacy `waveterm.db` import, no replay of the 11 upstream migrations); this file is studied only to learn what the object model needed over time.
