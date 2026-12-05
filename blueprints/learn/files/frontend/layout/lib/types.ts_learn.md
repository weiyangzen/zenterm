# frontend/layout/lib/types.ts
- source_path: `frontend/layout/lib/types.ts`
- source_hash: `393f0e765eb233f7fd05391537217052e0d6e71adc53cf30f85ad082a50151dd`
- disposition: port_p0 → plt:zenterm-layout
- depth: how

## What
Type and enum vocabulary of the layout package: `NavigateDirection`, `DropDirection` (9 values), `FlexDirection` (row/column), `MoveOperation`, `LayoutTreeActionType` and one interface per action (move, compute-move, swap, insert, insert-at-index, delete, set/commit/clear pending, replace, split horizontal/vertical, resize, focus, magnify-toggle, clear-tree), `LayoutNode`, `LayoutTreeState`, `TileLayoutContents` (render callbacks), `ResizeHandleProps`, `LayoutNodeAdditionalProps` (computed rect/transform/treeKey), `NodeModel` (per-leaf atoms exposed to block frames), `NavigationResult`, and `DefaultNodeSize`.

## How
- Persisted vs computed split: `LayoutNode` holds only id, data, children, flexDirection and size; all geometry lives in `LayoutNodeAdditionalProps`, recomputed on every update and never persisted — evidence: `frontend/layout/lib/types.ts:296`
- `leafOrder` is documented as derived by the model and not to be read during updates, i.e. a cache rather than source of truth — evidence: `frontend/layout/lib/types.ts:311`
- `pendingBackendActions` is part of tree state so wavesrv can enqueue insert/delete requests that the frontend applies — evidence: `frontend/layout/lib/types.ts:314`
- Drop directions are numerically ordered (inner 0-3, outer 4-7, center 8) so the geometry code can compute them arithmetically — evidence: `frontend/layout/lib/types.ts:29`
- Sizes are unitless weights with default 10 — evidence: `frontend/layout/lib/types.ts:323`
- `NodeModel` bundles per-leaf derived atoms (focused, magnified, ephemeral, blockNum, innerRect) plus commands, the only API block frames see — evidence: `frontend/layout/lib/types.ts:382`
- Navigation reports which edge was hit (`atLeft`/`atTop`/...) so callers can hand focus off to neighbouring UI — evidence: `frontend/layout/lib/types.ts:408`

## Zenterm mapping
- Becomes `zenterm-layout::{LayoutNode, LayoutState, LayoutAction, DropDirection, Direction}` with serde derives for `zenterm-store`; computed geometry is a separate non-serialized `LayoutGeometry`. The `NodeModel` atoms become a plain `PaneView` struct produced per frame for `zenterm-window-shell`.
