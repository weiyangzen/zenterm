# frontend/app/block/block.tsx
- source_path: `frontend/app/block/block.tsx`
- source_hash: `113e3afae9d1be489c3e4de0333dbd8ec81167dd62f696245e7fd8d9839fa8f4`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
Top-level block component rendered by the layout for each tile. `Block`/`SubBlock` read the block's `view` meta and key the inner component by `blockId:view`, so a view change remounts. `BlockInner` creates (or reuses) the view model via the registry, registers it in the global block-component-model map, and disposes it on unmount. `BlockFull` wires focus behavior (click-to-focus, focus-follows-cursor, focus capture from children, hidden dummy input fallback) and sizes content from the debounced layout rect; `BlockPreview` renders a frame-only preview; `BlockSubBlock` renders content without a frame (nested blocks). Views are wrapped in an ErrorBoundary + Suspense.

## How
- View change = remount: the inner component key includes the view name, guaranteeing a fresh view model per view type — evidence: `frontend/app/block/block.tsx:301`
- View model lifecycle bound to mount: create-or-reuse then register, unregister + dispose on unmount — evidence: `frontend/app/block/block.tsx:276`
- Focus restore: ask the view to `giveFocus`, else focus the hidden dummy input, then retry `giveFocus` on the next animation frame — evidence: `frontend/app/block/block.tsx:182`
- Click focus is deferred through state into a layout effect so DOM focus and layout focus converge — evidence: `frontend/app/block/block.tsx:117`
- Focus-follows-cursor guarded against touch, drags, modals, resizing, and non-magnified blocks while another is magnified — evidence: `frontend/app/block/block.tsx:199`
- Content size = layout inner rect minus measured frame chrome, applied as calc() to avoid reflow loops — evidence: `frontend/app/block/block.tsx:154`
- Dummy focus input id is a fixed contract used by `refocusNode` — evidence: `frontend/app/block/block.tsx:250`
- Per-view crash isolation via ErrorBoundary and Suspense fallback — evidence: `frontend/app/block/block.tsx:261`

## Zenterm mapping
- zenterm-window-shell pane slot: mounts a `BlockViewFactory` view per block, recreates it when the view kind changes, and drops it on close (Rust `Drop` = dispose). GPUI `FocusHandle` replaces the dummy input; focus-follows-cursor guards are kept as a setting.
- Panic isolation: a view render failure shows a native error placeholder in that pane only.
