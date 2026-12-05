# frontend/layout/lib
- folder: `frontend/layout/lib`
- depth: why

## What
Implementation of the tiling layout, in four strata:
- Pure data/ops: `types.ts` (node, state, action vocabulary), `layoutNode.ts` (node primitives, balancing, auto-placement), `layoutTree.ts` (one reducer function per action), `utils.ts` (drop-direction geometry, transforms).
- Stateful controller: `layoutModel.ts` (`LayoutModel`: dispatch, layout pass, focus stack, magnify, ephemeral, resize, persistence, backend action queue).
- Glue: `layoutModelHooks.ts` (per-tab registry, React hooks), `layoutAtom.ts` (tab -> layout WOS atom), `nodeRefMap.ts` (DOM ref registry).
- Rendering: `TileLayout.tsx` + `tilelayout.scss` (layers, drag/drop overlay, resize handles, backdrops).

## How
- Ops depend only on node helpers and types; no React import — evidence: `frontend/layout/lib/layoutTree.ts:5`
- Model composes ops: the reducer switch delegates every action to a `layoutTree.ts` function, then balances and recomputes geometry — evidence: `frontend/layout/lib/layoutModel.ts:615`
- Geometry is derived, not stored: `updateTree` rebuilds leafs, rects and leaf order on each change — evidence: `frontend/layout/lib/layoutModel.ts:724`
- Renderer only reads atoms and dispatches actions (ComputeMove on hover, commit on drop) — evidence: `frontend/layout/lib/TileLayout.tsx:386`
- Normalization runs after every committed change via `balanceNode` — evidence: `frontend/layout/lib/layoutModel.ts:750`

## Why
### Pure ops separated from the stateful model
- driver: tree surgery (flatten, promote, collapse) is subtle and must be unit-testable and reusable for preview computation.
- alternatives: methods directly on `LayoutModel` — worse because every test would need atoms, a DOM container, and a tab.
- tradeoff: ops mutate in place, so the model must copy state before publishing (it spreads `treeState` into the atom).
- significance: the pure layer is what zenterm ports 1:1; the model layer is redesigned around Rust ownership.
- level: I (likely because `layoutTree.ts` imports only `layoutNode`/`types` and tests target it directly)

### Persisted minimal tree, derived geometry
- driver: rects depend on window size, gap, magnify setting, and pending resize, none of which belong in storage.
- alternatives: persist absolute rects — worse because a window resize or a different display would invalidate stored layout.
- tradeoff: a full layout pass on every change and on container resize.
- significance: storage holds only ids, directions, weights, focus and magnify; zenterm's `LayoutState` schema follows the same split.
- level: V (`frontend/layout/lib/types.ts:311` doc: leafOrder is computed by the LayoutModel and should not be read during updates)

### Renderer decoupled through dispatch
- driver: react-dnd and pointer events produce noisy streams; the model must stay authoritative.
- alternatives: component-local drag state mutating the tree — worse because previews, persistence and focus would diverge.
- tradeoff: throttles and debounces sprinkled across renderer and model (50 ms hover, 10 ms resize, 100 ms persist).
- significance: zenterm keeps "UI emits actions, model decides" so GPUI input handling never touches tree internals.
- level: I (likely because `TileLayout.tsx` never mutates nodes and only calls `treeReducer`/`onDrop`)

## Zenterm mapping
- Pure strata -> `zenterm-layout::{node, ops, geometry}`; controller -> `zenterm-layout::LayoutModel` (focus stack, magnify, ephemeral, pending action) without atoms; glue dropped; renderer -> `zenterm-window-shell` GPUI canvas.
