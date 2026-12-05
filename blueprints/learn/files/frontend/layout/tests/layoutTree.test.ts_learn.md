# frontend/layout/tests/layoutTree.test.ts
- source_path: `frontend/layout/tests/layoutTree.test.ts`
- source_hash: `c2039cc3d6c8c0c9ef0a3c399d217c5ef9a1ebdf3df844bc7c448293a1baf08c`
- disposition: port_p0 → plt:zenterm-layout
- depth: what

## What
Vitest suite for drag-move computation in `layoutTree.ts`. "compute move" builds a three-leaf root, computes a Bottom drop onto the root (expects an `insertAtRoot` move at index 1, tree shape unchanged) and then a Bottom drop of one leaf onto another (expects the target leaf to be promoted into a two-child branch, root shrinking to two children). "noop action" verifies that dropping a node Left or Right of its own position produces no action, preventing pointless tree churn. Uses the `tests/model.ts` fixture, no React.

## Zenterm mapping
- Ported into `zenterm-layout` tests and extended to all 9 drop directions plus root/grandparent edge cases; the no-op rule is part of the deterministic replay contract in LRN-006 layout fixtures.
