# frontend/app/tab/vtabbar.tsx
- source_path: `frontend/app/tab/vtabbar.tsx`
- source_hash: `d66ac5ab34a849b555d90b789ee0e80316f0beb60c747117ded8a74c8fd518cc`
- disposition: replace_redesign → chrome:zenterm-two-layer-tabbar
- depth: how

## What
The vertical tab bar used when `app:tabbar = left`. It has a macOS header (a drag spacer for the traffic lights, plus a row with the AI button, the **same WorkspaceSwitcher popover button**, and the update banner), a scrollable list of `VTabWrapper` rows for the current workspace's tabs, a drop-indicator line, and a "New Tab" button. `VTabWrapper` binds each row to its Tab wave object, badge atom, validated flag color and context menu. Reorder uses HTML5 DnD, with a midpoint insert-before/after calculation and requestAnimationFrame edge auto-scroll, and is persisted through `UpdateWorkspaceTabIdsCommand`. The active tab is scrolled into view when it changes and when the document regains focus.

## How
- Workspaces are *still* behind the popover in vertical mode: the header mounts the same `WorkspaceSwitcher`, and only tabs get a list — evidence: `frontend/app/tab/vtabbar.tsx:72-74`
- Optimistic local order (`orderedTabIds`) is re-seeded from `workspace.tabids` on backend change and on reinit — evidence: `frontend/app/tab/vtabbar.tsx:208-216`
- Reorder bounds the target index and adjusts it for removal before insert. A no-op move is skipped, and the full new id list is sent in one RPC — evidence: `frontend/app/tab/vtabbar.tsx:297-316`
- Edge auto-scroll uses a 60px edge zone with speed scaled linearly up to 12px per frame, driven by a single requestAnimationFrame loop that stops itself — evidence: `frontend/app/tab/vtabbar.tsx:242-283`
- The drop target is the midpoint of the hovered row, giving an insert-before or insert-after index plus the indicator line position — evidence: `frontend/app/tab/vtabbar.tsx:390-401`
- Inconsistency: vertical close passes `confirmClose = false`, ignoring the `tab:confirmclose` setting that the horizontal bar honours — evidence: `frontend/app/tab/vtabbar.tsx:377`
- The active tab stays visible through `scrollIntoView({block: nearest})` on activation and on window refocus — evidence: `frontend/app/tab/vtabbar.tsx:218-232`

## Zenterm mapping
- Dropped as a mode. Its lessons go into `zenterm-two-layer-tabbar` Layer 2: id-list reorder with bounded and adjusted indices, edge auto-scroll on overflow, keep the active tab in view, and honour close-confirm in every surface (one close path).
- Even Wave's sidebar layout never gives workspaces a visible list, which confirms that Layer 1 needs its own persistent strip.
