# db/migrations-wstore/000006_workspace.up.sql
- source_path: `db/migrations-wstore/000006_workspace.up.sql`
- source_hash: `a417824bb84f362607bfba639d26dbe5bfe23ee5431514237864d0fc4db0896e`
- disposition: redesign_clean → plt:zenterm-store
- depth: how

## What
Moves `activetabid` from the window object to the workspace object. Step 1 copies each window's active tab into the workspace it references; step 2 removes the key from windows. This is the schema side of the v0.9+ change where workspaces became switchable inside a window: the active tab must follow the workspace, not the window.

## How
- Uses an UPDATE ... FROM join between workspace and window JSON documents to copy the field — evidence: `db/migrations-wstore/000006_workspace.up.sql:2`
- Window→workspace link is read from the window's JSON `workspaceid` — evidence: `db/migrations-wstore/000006_workspace.up.sql:10`
- Removal from windows is guarded to windows whose workspace exists — evidence: `db/migrations-wstore/000006_workspace.up.sql:14`
- Workspace struct now owns `ActiveTabId` — evidence: `pkg/waveobj/wtype.go:181`

## Zenterm mapping
- zenterm-core preserves the placement "active Layer-2 tab belongs to the Layer-1 workspace, window only points at the active workspace", so switching workspaces restores that workspace's last tab.
- Stored as a nullable `workspace.active_tab_id` FK in the native schema from day one; no data migration needed.
