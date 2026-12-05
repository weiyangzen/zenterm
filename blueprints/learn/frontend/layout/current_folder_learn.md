# frontend/layout
- folder: `frontend/layout`
- depth: why

## What
Self-contained tiling layout package for a tab's block area. `index.ts` is the public barrel; `lib/` holds the implementation (pure tree ops, the stateful `LayoutModel`, React `TileLayout` renderer, geometry utils, types); `tests/` holds vitest suites for the pure layer. Upstream consumers (block frame, key model, tab content) import only from `index.ts`. The package persists through the wavesrv `layout` object and receives backend-issued actions, but owns no block content: content is injected via render callbacks.

## How
- Narrow public surface: only model, component, node constructor, enums and action types are exported — evidence: `frontend/layout/index.ts:30`
- Content inversion: the layout never imports block views; it calls `renderContent`/`renderPreview`/`onNodeDelete` supplied at registration — evidence: `frontend/layout/lib/layoutModel.ts:600`
- Persistence boundary is one WOS object per tab looked up from the tab's `layoutstate` id — evidence: `frontend/layout/lib/layoutAtom.ts:10`
- Tests import the pure modules and a tiny state fixture only — evidence: `frontend/layout/tests/model.ts:4`

## Why
### Layout as an isolated package with injected content
- driver: the same tiling engine must host any block type (term, preview, web, AI) and be reusable for static and non-static tabs.
- alternatives: layout code inside the block/tab components — worse because geometry, focus, and drag logic would be entangled with every view type.
- tradeoff: content callbacks and a `NodeModel` facade add indirection.
- significance: this is exactly the `BlockViewFactory` boundary zenterm formalizes in `zenterm-view-api`; the layout crate must never depend on term or files crates.
- level: I (likely because `TileLayoutContents` carries render callbacks and the doc says nothing in it is specific to TileLayout, `frontend/layout/lib/types.ts:326`)

### Dependency direction index -> lib, tests -> pure lib only
- driver: keep the pure tree logic testable without React, jotai, or wavesrv.
- alternatives: test through the React component — worse because drag and geometry tests would need a DOM and backend mocks.
- tradeoff: some behaviour (focus stack, magnify, persistence) lives in the model and is untested upstream.
- significance: zenterm ports the pure layer first and adds tests for the model-level invariants upstream left untested.
- level: I (likely because `tests/` only covers `layoutNode`, `layoutTree`, and `utils`)

## Zenterm mapping
- Whole folder maps to `zenterm-layout` (PLT-004, `#![forbid(unsafe_code)]`, no UI deps) plus the canvas half of `zenterm-window-shell` (CHR-003). Tests become `zenterm-layout` unit/property tests and LRN-006 replay fixtures.
