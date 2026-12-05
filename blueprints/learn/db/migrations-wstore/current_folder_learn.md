# db/migrations-wstore/ (folder)
- folder: `db/migrations-wstore`

## What
Eleven forward migrations (with down scripts) for the object store `waveterm.db`. Core model: 000001 (client/window/workspace/tab/block as oid+version+JSON), 000002 (layout), 000009 (mainserver), 000011 (job). Object-model data fixes via JSON1: 000005 (back-fill block `parentoref`), 000006 (move active tab from window to workspace), 000008 (purge per-block AI settings incl. plaintext API tokens), 000010 (merge pinned tabs into the ordered tab list). Non-model: 000003 activity and 000007 event telemetry outboxes, 000004 legacy shell history bridge. Down scripts range from real inverses (000006) to comments declaring irreversibility (000010) to an incomplete one (000001 omits the window table).

## How
- Generic object shape with a separate version column — evidence: `db/migrations-wstore/000001_init.up.sql:3`
- Table per otype, resolved by name concatenation in the store — evidence: `pkg/wstore/wstore_dbops.go:27`
- Data migrations rewrite JSON documents in place without bumping version — evidence: `db/migrations-wstore/000005_blockparent.up.sql:2`
- Later table creations use `IF NOT EXISTS` guards — evidence: `db/migrations-wstore/000011_job.up.sql:1`
- Down scripts are never executed by the runtime (Up only) — evidence: `pkg/util/migrateutil/migrateutil.go:55`

## Why
### One generic table per object type
- driver: a single generic CRUD layer (get/update/insert/delete by otype+oid) serves every object type, so adding a type is one DDL file.
- alternatives: per-type typed tables — worse for upstream velocity because each needs bespoke SQL.
- tradeoff: no relational integrity, unindexed JSON lookups (e.g. job by attached block).
- significance: the oid/version contract became the frontend's object-sync protocol; that contract, not the table shape, is what must survive.
- level: I (likely because `pkg/wstore/wstore_dbops.go:27` derives the table name mechanically from otype)

### Model evolution through JSON data migrations
- driver: product changes (workspaces switchable within a window, sub-blocks, no pinned tabs) moved fields between objects.
- alternatives: keep old fields and translate in Go on read — worse because two representations persist forever.
- tradeoff: irreversible migrations (pinned state lost) and JSON1 SQL that is hard to test.
- significance: reveals the stable end-state invariants zenterm should adopt directly: active tab on workspace, single ordered tab list, explicit block owner.
- level: V (`db/migrations-wstore/000010_merge_pinned_tabs.down.sql:1` "cannot be reversed as pinned tab state is lost")

### Telemetry and legacy import share the object DB
- driver: convenience of one already-open DB with WAL and migrations.
- alternatives: separate telemetry DB — more files and setup.
- tradeoff: the user's workspace DB also holds analytics outboxes and imported history.
- significance: zenterm's scope cut (DEC-03) removes these tables, shrinking the store to the object model.
- level: I (likely because these tables are touched only by `pkg/telemetry` and `pkg/wstore/wstore_dboldmigration.go`)

## Zenterm mapping
- zenterm-store does not replay these migrations (DEC-06); it adopts the end-state invariants natively: `workspace.active_tab_id`, per-tab `order`, Layer-2 `kind` (Main/TermTab/GitWorktree) with `worktree_root`/`branch`, `block.tab_id`/`parent_block_id` FKs, indexed `job.attached_block_id`.
- Secrets never in the DB (lesson from 000008); telemetry/history/mainserver tables dropped.
