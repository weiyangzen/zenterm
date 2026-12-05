# frontend/app/workspace/workspace-layout-model.ts
- source_path: `frontend/app/workspace/workspace-layout-model.ts`
- source_hash: `f5000c865b3ffdd3fba1130e984633b981c424fb6b49cac898fa5c0ab95eb64b`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
`WorkspaceLayoutModel` is a process-wide singleton that owns the horizontal panel geometry of a window: the left vertical tab bar width, the Wave AI panel visibility and width, and widget rail visibility. It holds imperative handles to the `react-resizable-panels` groups that `workspace.tsx` registers. It converts between pixel widths (the source of truth) and percentage layouts (what the library wants), clamps every width, and persists widths and visibility to wave-object meta through `SetMetaCommand`: AI panel state on the *tab*, vtab width and widget visibility on the *workspace*. It also toggles the AI panel and restores block focus when the panel closes.

## How
- Pixel widths are canonical. Every getter clamps (vtab 110..280px, AI panel 300px..66% of window) before converting to percentages, so a window resize can never produce an invalid layout — evidence: `frontend/app/workspace/workspace-layout-model.ts:24-36`
- `computeLayout` derives the outer [left, content] and inner [vtab, ai] percentages from pixel widths, with a safe 50/50 fallback when the left group is empty — evidence: `frontend/app/workspace/workspace-layout-model.ts:187-207`
- An `inResize` guard suppresses feedback loops: `commitLayouts` sets layouts imperatively, and the library's `onLayout` callbacks return early while the flag is set — evidence: `frontend/app/workspace/workspace-layout-model.ts:210-216`
- Persistence is debounced at 300ms and skips hidden or zero-width panels, so dragging does not flood RPC with meta writes — evidence: `frontend/app/workspace/workspace-layout-model.ts:86-112`
- Persistence scope is split: AI panel open state and width are per-tab meta, while vtab width and widget visibility are per-workspace meta — evidence: `frontend/app/workspace/workspace-layout-model.ts:132-142`
- Visibility changes animate by temporarily applying a CSS flex transition to all `[data-panel]` nodes, then removing it after the duration — evidence: `frontend/app/workspace/workspace-layout-model.ts:325-341`
- Closing the AI panel hands focus back to the focused layout node, or the first node if none is focused, so keyboard input returns to the terminal — evidence: `frontend/app/workspace/workspace-layout-model.ts:415-425`
- A lazy singleton (`getInstance`) means one instance per renderer, which works because each window/tab view gets its own renderer — evidence: `frontend/app/workspace/workspace-layout-model.ts:115-120`

## Zenterm mapping
- `zenterm-window-shell` keeps the invariants: pixel-canonical clamped geometry, guarded imperative relayout, debounced persistence through `zenterm-store`, and focus return to the hot terminal after any side panel closes (terminal supremacy).
- Dropped: the AI panel and the left vtab geometry. Vertical space for the 34px + 30px two-layer chrome is fixed, not resizable.
