# frontend/app/tab/vtab.test.tsx
- source_path: `frontend/app/tab/vtab.test.tsx`
- source_hash: `22f51bc471a276d79c8192bb73a14e460b1658189bb03c7b3d33eaa6d96ead2c`
- disposition: replace_redesign → chrome:zenterm-two-layer-tabbar
- depth: what

## What
A vitest suite that server-renders `VTab` to static markup with no-op callbacks. It stubs `globalThis.CSS.supports` with a hex-color regex so that `validateCssColor` works in Node, and restores it afterwards. Case 1: shared badges plus a valid flag color both appear (flag hex, badge hex, the `rounded-full` dot markup). Case 2: an invalid flag string is never emitted and no flag icon is rendered. The suite is a security and regression check that user-controlled color meta cannot reach the DOM unvalidated.

## Zenterm mapping
- Carry this over as a `zenterm-two-layer-tabbar` unit or golden test: accent and flag values outside the DesignTokens palette are rejected and never rendered, and badges plus flag render together within the cap.
