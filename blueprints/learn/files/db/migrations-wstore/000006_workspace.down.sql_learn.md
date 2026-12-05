# db/migrations-wstore/000006_workspace.down.sql
- source_path: `db/migrations-wstore/000006_workspace.down.sql`
- source_hash: `db516f47107c3a112f8eebf4c58cfa86ecd0b595be17ea28ebaf2879789d7e1f`
- disposition: redesign_clean → plt:zenterm-store
- depth: how

## What
Reverse of the active-tab move: copies the workspace's `activetabid` back onto every window that references it, then strips it from those workspaces. Unlike most down scripts here it is a real data-preserving inverse. Never invoked at runtime.

## How
- Correlated subquery reads the workspace's active tab for each window — evidence: `db/migrations-wstore/000006_workspace.down.sql:6`
- Restores only windows whose workspace still exists — evidence: `db/migrations-wstore/000006_workspace.down.sql:10`
- Removes the key only from workspaces referenced by some window, so orphan workspaces keep it — evidence: `db/migrations-wstore/000006_workspace.down.sql:17`

## Zenterm mapping
- zenterm-store ships one native schema created at first run (DEC-06: no legacy `waveterm.db` import, no replay of the 11 upstream migrations); this file is studied only to learn what the object model needed over time.
