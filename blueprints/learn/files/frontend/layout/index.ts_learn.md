# frontend/layout/index.ts
- source_path: `frontend/layout/index.ts`
- source_hash: `91048fb53f763f7d3e4e90d7ccef475eec80de7a2656140999bec69ae8ebde6b`
- disposition: port_p0 → plt:zenterm-layout
- depth: how

## What
Barrel module and the only public surface of the layout package. Re-exports the React `TileLayout` component, the stateful `LayoutModel`, the per-tab model registry hooks (`getLayoutModelForStaticTab`, `deleteLayoutModelForTab`, `useDebouncedNodeInnerRect`), `newLayoutNode`, the enums `DropDirection`, `LayoutTreeActionType`, `NavigateDirection`, and every `LayoutTreeAction` variant type. No logic and no side effects; consumers (block frame, keymodel, tab view) import only from here.

## How
- Public API is the action vocabulary: every tree mutation type (insert, insert-at-index, delete, move, compute-move, swap, resize, focus, magnify-toggle, set/commit/clear pending) is exported as a type, so callers drive the tree only through reducer actions — evidence: `frontend/layout/index.ts:11`
- Runtime exports are limited to model, component, node constructor and enums; the pure tree operations in `layoutTree.ts` stay package-private — evidence: `frontend/layout/index.ts:30`
- Model lifecycle is exposed as registry functions rather than constructors (tab-keyed lookup plus explicit delete on tab close) — evidence: `frontend/layout/index.ts:6`

## Zenterm mapping
- `zenterm-layout` exposes `LayoutTree` + a `LayoutAction` enum (one variant per upstream action type) at its crate root; the GPUI renderer lives in `zenterm-window-shell`, so the crate root carries no UI types.
- The tab-keyed model registry becomes ownership by the Layer-2 tab entity in `zenterm-workspace-model`; no global mutable map.
