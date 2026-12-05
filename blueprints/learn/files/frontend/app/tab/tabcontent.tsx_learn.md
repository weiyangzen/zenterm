# frontend/app/tab/tabcontent.tsx
- source_path: `frontend/app/tab/tabcontent.tsx`
- source_hash: `45128064839fe69764f2680451aee6edb97b38732d639a001d53a5c64dd4ec8e`
- disposition: replace_redesign → chrome:zenterm-two-layer-tabbar
- depth: how

## What
Renders the body of the active tab: the `TileLayout` of blocks. It subscribes to the Tab wave object and its loading atom and shows "Tab Loading", "Tab Not Found", nothing when the tab has no blocks, or a `TileLayout` whose content and preview renderers mount a `Block` per layout node. Deleting a node in the layout calls `ObjectService.DeleteBlock`. The tile gap size comes from the `window:tilegapsize` setting.

## How
- Explicit tri-state loading (loading, missing, empty) before mounting the layout, so the layout never sees an undefined tab — evidence: `frontend/app/tab/tabcontent.tsx:52-58`
- Layout node deletion is wired straight to backend block deletion, so closing a tile destroys the block and its controller — evidence: `frontend/app/tab/tabcontent.tsx:37-39`
- Layout contents are memoized on `[tabId, tileGapSize]` so renderer identity stays stable across re-renders — evidence: `frontend/app/tab/tabcontent.tsx:28-48`
- `TileLayout` is keyed by tabId, so switching tabs remounts the layout instead of reconciling — evidence: `frontend/app/tab/tabcontent.tsx:60-62`

## Zenterm mapping
- Moves into `zenterm-window-shell` (the split-pane canvas driven by `zenterm-layout`). Keep the explicit loading/missing/empty states and tile close → block teardown. PTYs of *background* Layer-2 tabs stay live in the server even though their canvas is unmounted.
