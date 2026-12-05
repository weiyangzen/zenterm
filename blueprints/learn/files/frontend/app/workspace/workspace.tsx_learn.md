# frontend/app/workspace/workspace.tsx
- source_path: `frontend/app/workspace/workspace.tsx`
- source_hash: `9778f7d68a79c054f60e3e5290cae7b94d9470fa8108aa780ba197c221c5fe0e`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
`WorkspaceElem` is the top-level per-window layout. From top to bottom: the horizontal `TabBar` (one row: workspace switcher, tabs, `+`, update banner), or a macOS drag spacer when the tab bar is on the left. Below that, a nested `react-resizable-panels` structure: an outer horizontal group of [left group | content], where the left group is an inner group of [VTabBar | AI panel], and the content is `TabContent` (the tiled block layout of the active tab) plus the `Widgets` rail on the right. All sizing state lives in the `WorkspaceLayoutModel` singleton. The component only registers refs and wires window resize and focus listeners. It wraps everything in an `ErrorBoundary` keyed by tab id and renders the modal layer.

## How
- The tab bar position is a global setting (`app:tabbar` top or left). In left mode on macOS the horizontal bar is replaced by an 8px drag strip, so the workspace switcher moves into the VTabBar header — evidence: `frontend/app/workspace/workspace.tsx:46-47`
- The `TabBar` is keyed by workspace oid, so switching workspace remounts the whole tab strip instead of diffing it — evidence: `frontend/app/workspace/workspace.tsx:112`
- Panel refs are registered once on mount, with `showLeftTabBar` passed only as a seed. Later setting changes go through `setShowLeftTabBar` to avoid redundant `commitLayouts` (stated in a code comment) — evidence: `frontend/app/workspace/workspace.tsx:62-83`
- Window `resize` and `focus` listeners are attached and removed symmetrically in effects. The focus listener re-syncs the vtab width persisted by other windows — evidence: `frontend/app/workspace/workspace.tsx:90-103`
- Resize handles collapse to zero width with pointer-events off when their panel is hidden, so no invisible drag targets are left behind — evidence: `frontend/app/workspace/workspace.tsx:105-108`
- The widget rail is conditional on `widgetsSidebarVisibleAtom`, which is per-workspace meta that defaults to true, and sits beside `TabContent` inside the content panel — evidence: `frontend/app/workspace/workspace.tsx:160-163`
- An `ErrorBoundary` keyed by tabId isolates rendering crashes per tab, so switching tabs resets the boundary — evidence: `frontend/app/workspace/workspace.tsx:115`

## Zenterm mapping
- `zenterm-window-shell` replaces this with a native GPUI root: the two-layer chrome on top (Layer 1 workspaces 34px, Layer 2 terms and worktrees 30px from `zenterm-two-layer-tabbar`), the split-pane canvas, and a slim right rail. There is no left vtab or AI panel group.
- Keep: chrome remounts on workspace switch while background PTYs stay alive in the server, per-tab crash isolation, and per-workspace persisted rail visibility.
