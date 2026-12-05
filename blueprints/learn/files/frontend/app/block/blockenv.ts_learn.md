# frontend/app/block/blockenv.ts
- source_path: `frontend/app/block/blockenv.ts`
- source_hash: `5761664fe870d71be26159b16c061326d2f121caf0cc96079f6ad42c873fa9f0`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
Type-only module declaring `BlockEnv`, the narrow `WaveEnvSubset` the block frame components need: specific settings keys (focus-follows-cursor, overlay block numbers, split buttons, magnified blur/opacity), context menu, modal-open and control-shift atoms, `openExternal`, six RPCs (activity, conn ensure/connect/disconnect, set connections config, dismiss wsh fail), WOS, conn status / local host name atoms, `conn:wshenabled`, and the block/tab meta keys used for frame text, title, icon, border colors and tab background.

## How
- Capability narrowing by type: the frame can only touch the listed settings/meta keys and RPCs, documented in one place — evidence: `frontend/app/block/blockenv.ts:12`
- Frame styling inputs are explicit meta keys (`frame:activebordercolor`, `frame:bordercolor`, `frame:title`, `frame:icon`) — evidence: `frontend/app/block/blockenv.ts:40`
- Tab-level border/background keys feed the per-tab focus color — evidence: `frontend/app/block/blockenv.ts:50`

## Zenterm mapping
- Becomes the `ShellHostApi` subset the zenterm-window-shell pane frame receives (zenterm-view-api trait), so the frame cannot reach arbitrary RPCs. Per-block custom border colors collapse to design tokens (accent ring, hairline) to keep visual consistency.
