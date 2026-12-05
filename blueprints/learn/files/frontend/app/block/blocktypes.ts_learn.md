# frontend/app/block/blocktypes.ts
- source_path: `frontend/app/block/blocktypes.ts`
- source_hash: `2de36866eba3093da3d8d1872bfbc5dbc0fa17ed65e5eb51387b66bb6b5cbd73`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
Type contracts between layout, block frame and views: `BlockNodeModel` (block id, focused/magnified atoms, close/focus/toggle-magnify actions — the minimal node contract for sub-blocks), prop types for full/preview/sub blocks, `BlockComponentModel2` (click, pointer-enter, focus-capture handlers and the block DOM ref the frame wires up), and `BlockFrameProps`.

## How
- Views see a narrow node contract (focus, magnify, close) rather than the whole layout node — evidence: `frontend/app/block/blocktypes.ts:7`
- Interaction handlers are injected into the frame as a small model, keeping focus policy in `block.tsx` — evidence: `frontend/app/block/blocktypes.ts:36`
- Frame props carry block count so the frame can suppress the focus highlight when alone — evidence: `frontend/app/block/blocktypes.ts:48`

## Zenterm mapping
- zenterm-view-api defines the equivalent `PaneContext` (block id, is_focused, is_magnified, request_close/focus/magnify) handed to each `BlockViewFactory` view; frame interaction lives in zenterm-window-shell.
