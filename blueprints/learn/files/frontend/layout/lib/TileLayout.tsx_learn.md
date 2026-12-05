# frontend/layout/lib/TileLayout.tsx
- source_path: `frontend/layout/lib/TileLayout.tsx`
- source_hash: `7829c074fe99650f95778232954f6c078dc4f9057e3a3701cae40c6504f61da0`
- disposition: port_p0 → plt:zenterm-layout
- depth: how

## What
React renderer for a tab's tiling layout. `TileLayoutComponent` builds the stacked layers: display container (resize handles, absolutely positioned tile nodes, magnify/ephemeral backdrops), a placeholder layer previewing the pending action, and an overlay of invisible drop targets mirroring the tree. Uses react-dnd for tile drag, pointer capture for resize handles, and delegates all state changes to `LayoutModel.treeReducer`. Content is rendered via the `renderContent`/`renderPreview` callbacks supplied by the block layer.

## How
- Drop targets compute geometry live: hovering an overlay node (throttled 50 ms) dispatches a ComputeMove with `determineDropDirection(rect, cursor)`, and the model stores the result as the pending action shown by the placeholder — evidence: `frontend/layout/lib/TileLayout.tsx:376`
- Commit on drop: if no nested target handled the drop, `onDrop` commits the pending action; self-drops are rejected in `canDrop` — evidence: `frontend/layout/lib/TileLayout.tsx:366`
- Leaving the canvas clears the pending action using a debounced cursor-bounds check, because pointer capture conflicts with the DnD layer — evidence: `frontend/layout/lib/TileLayout.tsx:95`
- Magnified and ephemeral tiles cannot be dragged — evidence: `frontend/layout/lib/TileLayout.tsx:236`
- Animation is disabled for the first 50 ms so initial transforms apply without visible jostling, and also while resizing — evidence: `frontend/layout/lib/TileLayout.tsx:99`
- Resize handles use pointer capture with throttled moves (10 ms) and a debounced release that commits the resize — evidence: `frontend/layout/lib/TileLayout.tsx:436`
- Magnify backdrop appears after a 100 ms debounce to sit behind the zoom animation — evidence: `frontend/layout/lib/TileLayout.tsx:148`

## Zenterm mapping
- Replaced by GPUI painting in `zenterm-window-shell` (CHR-003): same layer order, drop overlay driven by `zenterm-layout::geometry::drop_direction`, pending-action preview, and pointer-captured resize gutters. No React, react-dnd, or DOM refs; drag state is a plain enum in the window shell.
