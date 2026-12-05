# db/migrations-wstore/000005_blockparent.up.sql
- source_path: `db/migrations-wstore/000005_blockparent.up.sql`
- source_hash: `d03f5109a805e3b658f8d3079791dde425213b4f4b00a37f11d81804301f749d`
- disposition: redesign_clean → plt:zenterm-store
- depth: how

## What
Data migration that back-fills `parentoref` on every block: for each tab, every block OID listed in the tab's JSON `blockids` array gets `parentoref = "tab:<taboid>"`. This introduced an upward pointer (block → owner ORef) so blocks can be owned by a tab or by another block (sub-blocks), and so lookups "which tab contains this block" no longer scan all tabs.

## How
- Uses SQLite JSON1 `json_set` to patch the serialized object in place, without touching the version column — evidence: `db/migrations-wstore/000005_blockparent.up.sql:2`
- Ownership is derived by exploding the parent's ID array with `json_each` — evidence: `db/migrations-wstore/000005_blockparent.up.sql:4`
- ORef string format is `otype:oid`; the store walks parent orefs up to 5 hops to find the owning tab — evidence: `pkg/wstore/wstore_dbops.go:368`
- Block struct carries the field as optional `parentoref` — evidence: `pkg/waveobj/wtype.go:288`

## Zenterm mapping
- zenterm-core preserves the invariant "every block has exactly one owner (tab or parent block)" but expresses it as a non-null foreign key column (`block.tab_id`, optional `parent_block_id`) instead of a denormalized string that must be kept in sync with the parent's ID array.
