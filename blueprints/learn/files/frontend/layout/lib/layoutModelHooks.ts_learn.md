# frontend/layout/lib/layoutModelHooks.ts
- source_path: `frontend/layout/lib/layoutModelHooks.ts`
- source_hash: `a84cbcd07df05ac73ca1a2173de3662dd183cac4a634f73aaf0d23f7513dd64f`
- disposition: port_p0 → plt:zenterm-layout
- depth: how

## What
Lifecycle glue between React and `LayoutModel`: a module-level map from tab id to model (`getLayoutModelForTab`, `getLayoutModelForStaticTab`, `deleteLayoutModelForTab`), the `useTileLayout` hook that wires container resize and content registration, `useNodeModel`, and `useDebouncedNodeInnerRect` which delays a tile's inner rect until its move animation has finished.

## How
- One model per tab, memoized in a global map and created lazily on first use — evidence: `frontend/layout/lib/layoutModelHooks.ts:19`
- Only the window's static (active) tab subscribes to backend layout pushes, so background tabs do not process pending actions — evidence: `frontend/layout/lib/layoutModelHooks.ts:28`
- After mount, a forced tree update is run so nodes flow into real geometry once the container ref exists — evidence: `frontend/layout/lib/layoutModelHooks.ts:66`
- Container resizes are routed into the model through a resize observer hook — evidence: `frontend/layout/lib/layoutModelHooks.ts:63`
- Inner content rect is debounced by the animation time so heavy content (terminals) resizes once, after the transform animation, instead of every frame — evidence: `frontend/layout/lib/layoutModelHooks.ts:91`
- The debounce is bypassed for reduced motion, magnify, and live resize so those feel immediate — evidence: `frontend/layout/lib/layoutModelHooks.ts:104`

## Zenterm mapping
- The registry is replaced by ownership in `zenterm-workspace-model` (each Layer-2 tab owns a `LayoutTree`); background tabs keep PTYs live in `zenterm-srv` but skip layout work.
- `zenterm-window-shell` keeps the "resize content once after animation" rule: PTY resize (SIGWINCH) is emitted at animation end, or immediately under Reduce Motion, magnify, or a handle drag.
