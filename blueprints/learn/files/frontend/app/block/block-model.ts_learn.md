# frontend/app/block/block-model.ts
- source_path: `frontend/app/block/block-model.ts`
- source_hash: `d0f1238e2688052df021787c9bfe6a1bd6e362d73d799b3e88729d415a247585`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
`BlockModel` singleton holding a single global "block highlight" (`{blockId, icon}`) used to visually flag one block (e.g. as a drop/attention target from AI or `wsh`), plus memoized per-block derived atoms (`getBlockHighlightAtom`) so only the highlighted block re-renders. `setBlockHighlight(null)` clears it. `BlockMask` in blockframe reads it to draw a blue border and a large icon overlay.

## How
- One global highlight slot; per-block atoms derive "is this me" so a change re-renders at most two blocks — evidence: `frontend/app/block/block-model.ts:25`
- Per-block atoms memoized in a map (never evicted) — evidence: `frontend/app/block/block-model.ts:32`
- Singleton with `resetInstance` for tests — evidence: `frontend/app/block/block-model.ts:48`

## Zenterm mapping
- zenterm-window-shell keeps an `Option<(BlockId, Icon)>` highlight on the pane canvas model; used for drag-to-split/swap drop overlay targeting. Single slot semantics preserved.
