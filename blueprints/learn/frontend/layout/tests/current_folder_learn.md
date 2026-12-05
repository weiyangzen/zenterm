# frontend/layout/tests
- folder: `frontend/layout/tests`
- depth: why

## What
Vitest suites for the pure layout layer: `layoutNode.test.ts` (node creation, intermediate nodes, addChildAt flatten/flip, balanceNode collapse, auto-placement), `layoutTree.test.ts` (compute-move and no-op suppression), `utils.test.ts` (drop-direction partition, flex reversal), and `model.ts` (fixture building a minimal `LayoutTreeState`). No React, jotai, or backend.

## How
- Fixture creates state with only root and empty pending actions — evidence: `frontend/layout/tests/model.ts:7`
- Tree tests compute an action, apply it, then assert the resulting shape — evidence: `frontend/layout/tests/layoutTree.test.ts:15`
- No-op drag rule is asserted explicitly — evidence: `frontend/layout/tests/layoutTree.test.ts:58`
- Balancing tests pin collapse of single-grandchild chains — evidence: `frontend/layout/tests/layoutNode.test.ts:189`
- Geometry tests cover inner, outer, center and undefined zones — evidence: `frontend/layout/tests/utils.test.ts:8`

## Why
### Test the pure layer, not the model or renderer
- driver: the trickiest invariants (flattening, id swap, drop zones) are pure functions that can be checked with literal trees.
- alternatives: component or e2e drag tests — worse because they are slow, flaky with react-dnd, and need a browser.
- tradeoff: focus stack, magnify, ephemeral, persistence and backend queue have no upstream tests.
- significance: zenterm treats these suites as the minimum spec and adds model-level fixtures (focus MRU, magnify auto-clear, ephemeral promotion) to LRN-006.
- level: I (likely because no test imports `layoutModel.ts` or `TileLayout.tsx`)

## Zenterm mapping
- Ported to `zenterm-layout` `#[test]` + proptest; extended with deterministic action-replay fixtures checked by `verify/gates/gate_plt_layout.sh`.
