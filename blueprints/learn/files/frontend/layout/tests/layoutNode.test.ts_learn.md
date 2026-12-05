# frontend/layout/tests/layoutNode.test.ts
- source_path: `frontend/layout/tests/layoutNode.test.ts`
- source_hash: `2c7430351b8a582ead4170851d24a40cf60a3510e0bf4362a75ab70bcdb50aaa`
- disposition: port_p0 → plt:zenterm-layout
- depth: what

## What
Vitest suite for the pure node primitives. Covers `newLayoutNode` validation (children XOR data, non-empty children), `addIntermediateNode` id swapping, six `addChildAt` cases crossing same/different flex direction with leaf vs branch children (flatten vs flip behaviour), four `balanceNode` cases (flex-direction correction and collapse of single-grandchild chains), and `findNextInsertLocation` breadth-first auto-placement order. Tests construct trees by hand and assert exact shapes and ids, so they pin the normalization rules that the model depends on.

## Zenterm mapping
- Ported as `zenterm-layout` unit tests (same 18 scenarios) plus proptest invariants: after any op + `balance`, no node has both data and children, no empty children list, and no child shares its parent's direction.
