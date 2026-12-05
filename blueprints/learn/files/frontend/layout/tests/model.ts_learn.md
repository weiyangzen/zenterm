# frontend/layout/tests/model.ts
- source_path: `frontend/layout/tests/model.ts`
- source_hash: `02d9472e5d84885a89d77165f6604bc7416cd3667ae6706e673b920e328c3147`
- disposition: port_p0 → plt:zenterm-layout
- depth: how

## What
Test fixture helper: `newLayoutTreeState(rootNode)` returns a minimal `LayoutTreeState` with the given root and an empty pending-actions list. Lets tree-operation tests run without `LayoutModel`, jotai, or wavesrv.

## How
- Minimal valid state: only the two required fields (root node and an empty `pendingBackendActions`) are set; focus, magnify and leaf order start undefined — evidence: `frontend/layout/tests/model.ts:7`
- Depends only on the pure types module, proving the tree ops are testable without React — evidence: `frontend/layout/tests/model.ts:4`

## Zenterm mapping
- Becomes `LayoutState::with_root(node)` used by `zenterm-layout` unit tests and the LRN-006 replay harness.
