# frontend/layout/lib/nodeRefMap.ts
- source_path: `frontend/layout/lib/nodeRefMap.ts`
- source_hash: `2fe122492ecb9c150eb1845d6e252d40eed720b352edf2fe2f2d4c52e48bd27c`
- disposition: port_p0 → plt:zenterm-layout
- depth: how

## What
Small registry `NodeRefMap` mapping layout node id to a React DOM ref, with a `generation` counter bumped on every change. Lets code locate a rendered tile element by node id. Pure in-memory, no persistence, no side effects.

## How
- Change detection by generation counter: every set and every effective delete increments `generation`, so consumers can memoize on a number instead of deep-comparing the map — evidence: `frontend/layout/lib/nodeRefMap.ts:10`
- Idempotent delete: generation only bumps when the key existed, avoiding spurious re-renders — evidence: `frontend/layout/lib/nodeRefMap.ts:14`
- Lookup returns undefined for unknown ids rather than throwing — evidence: `frontend/layout/lib/nodeRefMap.ts:21`

## Zenterm mapping
- Dropped: GPUI computes pane rects from the tree every frame, so no DOM-ref registry exists. The generation idea survives as a `LayoutTree` revision counter that lets `zenterm-window-shell` skip relayout when nothing changed.
