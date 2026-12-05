# db/migrations-wstore/000010_merge_pinned_tabs.down.sql
- source_path: `db/migrations-wstore/000010_merge_pinned_tabs.down.sql`
- source_hash: `35b891a11965fb48a71b089218e0d5e9eb9690561a68a5e3d8626de408eb8d5a`
- disposition: redesign_clean → plt:zenterm-store
- depth: how

## What
Comment-only down migration declaring the merge irreversible because pinned state is lost once merged.

## How
- Explicit irreversibility statement — evidence: `db/migrations-wstore/000010_merge_pinned_tabs.down.sql:1`
- The up script deletes the pinned array unconditionally — evidence: `db/migrations-wstore/000010_merge_pinned_tabs.up.sql:22`
- Migrate helper applies only Up — evidence: `pkg/util/migrateutil/migrateutil.go:55`

## Zenterm mapping
- zenterm-store ships one native schema created at first run (DEC-06: no legacy `waveterm.db` import, no replay of the 11 upstream migrations); this file is studied only to learn what the object model needed over time.
