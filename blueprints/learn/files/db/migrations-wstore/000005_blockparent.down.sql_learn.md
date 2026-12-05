# db/migrations-wstore/000005_blockparent.down.sql
- source_path: `db/migrations-wstore/000005_blockparent.down.sql`
- source_hash: `14635591dcd5d56b6ec0860ee83036c2b7354dbd7a5436f507a0308e6e5dfe16`
- disposition: redesign_clean → plt:zenterm-store
- depth: how

## What
Intentional no-op down migration: a comment stating the `parentoref` key need not be removed. Older code ignores the extra JSON key, so reversal is unnecessary.

## How
- Comment-only body; JSON document tolerance makes additive fields backward compatible — evidence: `db/migrations-wstore/000005_blockparent.down.sql:1`
- Field is `omitempty` so readers that lack it simply skip it — evidence: `pkg/waveobj/wtype.go:288`
- Migrate helper applies only Up — evidence: `pkg/util/migrateutil/migrateutil.go:55`

## Zenterm mapping
- zenterm-store ships one native schema created at first run (DEC-06: no legacy `waveterm.db` import, no replay of the 11 upstream migrations); this file is studied only to learn what the object model needed over time.
