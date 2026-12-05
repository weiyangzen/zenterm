# db/migrations-wstore/000010_merge_pinned_tabs.up.sql
- source_path: `db/migrations-wstore/000010_merge_pinned_tabs.up.sql`
- source_hash: `5e57ac1d008ef12805c4751538e88e5657a21f1684426ba2b5be5a0a1aa7b752`
- disposition: redesign_clean → plt:zenterm-store
- depth: how

## What
Removes the pinned-tab concept: for each workspace with a non-empty `pinnedtabids` array, rewrites `tabids` as pinned tabs (in their order) followed by regular tabs (in their order), then deletes `pinnedtabids` from every workspace. Tab ordering is therefore purely the position in one array.

## How
- Order is preserved by tagging each element with source (pinned=0, regular=1) and its array index, then sorting on both — evidence: `db/migrations-wstore/000010_merge_pinned_tabs.up.sql:9`
- `json_group_array` rebuilds the array in that order — evidence: `db/migrations-wstore/000010_merge_pinned_tabs.up.sql:7`
- Only rewrites workspaces that actually have pinned tabs; removal of the key is unconditional — evidence: `db/migrations-wstore/000010_merge_pinned_tabs.up.sql:18`
- Workspace struct keeps only `TabIds` — evidence: `pkg/waveobj/wtype.go:180`

## Zenterm mapping
- zenterm-core preserves "single ordered list of Layer-2 tabs per workspace; order is user-visible and stable" but stores it as an integer `order` column per tab row (reorder = rewrite of order values in one transaction), not a JSON array. Layer-2 `Main` tab is pinned first by kind, not by a separate list.
