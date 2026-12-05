# frontend/layout/lib/layoutNode.ts
- source_path: `frontend/layout/lib/layoutNode.ts`
- source_hash: `0c672fa5eb2769ca3de54e5e9c1d6724497e4960c074eea87170b51cf4d0cbfd`
- disposition: port_p0 → plt:zenterm-layout
- depth: how

## What
Pure, React-free node primitives for the tiling tree: `newLayoutNode` (UUID id, flex direction, size, children XOR data), `addChildAt`, `addIntermediateNode`, `removeChild`, `findNode`, `findParent`, `validateNode`, `walkNodes`, `balanceNode` (normalization pass), `findNextInsertLocation` (auto-placement of new blocks), `findInsertLocationFromIndexArr` (path-addressed insert), and `totalChildrenSize`. Mutates nodes in place; callers (layoutTree ops, LayoutModel) own the copy-on-write discipline.

## How
- Leaf/branch exclusivity: a node has exactly one of `children` or `data`, and a children array may not be empty; constructor and balancer both enforce it by throwing — evidence: `frontend/layout/lib/layoutNode.ts:146`
- Alternating direction invariant: a child sharing its parent's flex direction is either flattened into the parent (its children are spliced in) or flipped; the balancer re-flips any same-direction child — evidence: `frontend/layout/lib/layoutNode.ts:50`
- Intermediate-node trick keeps ids stable: when a leaf must become a branch, its data moves into a new child whose id is swapped with the parent, so the leaf's identity (focus, block binding) survives the restructure — evidence: `frontend/layout/lib/layoutNode.ts:87`
- Collapse rules in `balanceNode`: a child whose only child is a branch is replaced by its grandchildren (pre-walk), and a branch left with a single leaf child absorbs that leaf's id and data (post-walk), so trees never accumulate single-child chains — evidence: `frontend/layout/lib/layoutNode.ts:195`
- Auto-placement fills breadth-first with a depth-weighted score so each level fills to `maxChildren` before going deeper, keeping tiles evenly sized — evidence: `frontend/layout/lib/layoutNode.ts:279`
- Index-array addressing clamps out-of-range indices and supports negative indices, so backend-issued insert paths cannot fault on a changed tree — evidence: `frontend/layout/lib/layoutNode.ts:245`
- Flex ratios are relative weights (`size`, default 10), not percentages; parent extent is shared proportionally by summing child sizes — evidence: `frontend/layout/lib/layoutNode.ts:283`

## Zenterm mapping
- `zenterm-layout::node` ports these as safe Rust over an arena (`Vec<Node>` + `NodeId`), with `validate()` returning `Result` instead of throwing; leaf/branch exclusivity becomes an enum (`Leaf{block}` | `Split{dir, children}`), making the invariant unrepresentable to break.
- Normalization (`balance`) and id-preserving promotion are kept verbatim because LRN-006 replay fixtures depend on identical node ids after splits.
