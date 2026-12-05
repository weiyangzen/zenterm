# frontend/app/tab/tabbar.tsx
- source_path: `frontend/app/tab/tabbar.tsx`
- source_hash: `ebcfaf4129d887a879dc321e305c581fdb5178016f96ec3877eeef4e3080f40b`
- disposition: replace_redesign → chrome:zenterm-two-layer-tabbar
- depth: why

## What
The horizontal top tab strip, and WaveTerm's *only* top chrome row (33px, `tabbar.scss`). From left to right it holds: a window-drag spacer sized for the macOS traffic lights, an optional app-menu ellipsis on Windows/Linux, the Wave AI toggle, the **WorkspaceSwitcher** (one icon button that opens a popover), the absolutely positioned tabs of the *current* workspace only, `+` (new tab), a flexible spacer, the update banner, and a right drag spacer (139px on Windows for the caption buttons). The tab ids come from `workspace.tabids`. Selecting, creating and closing go to Electron IPC (`setActiveTab`, `createTab`, `closeTab`), and reorder is persisted with `UpdateWorkspaceTabIdsCommand`. Tab widths are computed manually and positioned with `translate3d`. When the tabs overflow, OverlayScrollbars gives horizontal drag-scroll. Mouse-based drag-reorder includes edge auto-scroll.

## How
- Tab width is space-for-tabs divided by tab count, clamped to 100..130px. Space-for-tabs is the wrapper width minus the drag spacers, add button, app menu, **workspace switcher** and AI button widths, so every extra chrome element steals tab space on the same row — evidence: `frontend/app/tab/tabbar.tsx:195-210`
- When tabs at minimum width still overflow, the bar becomes scrollable and an OverlayScrollbars instance is created or destroyed on demand. Tabs past the edge are then off-screen and reachable only by scrolling — evidence: `frontend/app/tab/tabbar.tsx:212-246`
- Tabs are absolutely positioned (`translate3d(index*width)`) instead of laid out by flex, so drag-reorder animates by changing transforms with no re-render — evidence: `frontend/app/tab/tabbar.tsx:216-227`
- Drag-reorder computes the new index from cached tab start positions and drag direction. A tab crosses over when it passes half of its neighbour's width — evidence: `frontend/app/tab/tabbar.tsx:311-332`
- During a drag in scroll mode, the viewport auto-scrolls by a step proportional to the bar offset, and the accumulated scroll offset is folded back into the drag x so the tab stays under the cursor — evidence: `frontend/app/tab/tabbar.tsx:352-370`
- The order commit is debounced by 300ms after mouseup, then one `UpdateWorkspaceTabIdsCommand` RPC is fired. A click without movement selects the tab instead — evidence: `frontend/app/tab/tabbar.tsx:438-449`
- The workspace switcher is mounted inline in the same row, inside a tooltip, and its measured width is subtracted from the tab space — evidence: `frontend/app/tab/tabbar.tsx:617-625`
- Platform insets: the left drag width is the traffic-light width (74px, or 80px on Tahoe) divided by the zoom factor, and the right inset is 139px on Windows — evidence: `frontend/app/tab/tabbar.tsx:576-596`

## Why
### Single row: workspaces collapsed into one switcher button
- driver: Keep the vertical chrome minimal (one 33px row) and treat a workspace as a rarely changed window-level context, in the same position a browser profile occupies.
- alternatives: A dedicated workspace row above the tabs (zenpi-style two layers) — not chosen upstream, likely to save vertical pixels. Each workspace in its own window — partially used: `switchWorkspace` opens a new window when the current workspace is unsaved and non-empty.
- tradeoff: Workspaces become invisible. The user sees one icon, cannot see which workspaces exist or have activity, and switching costs click → popover → scan → click. All workspace context competes with tabs for one row's width.
- significance: This is the bottleneck behind zenterm Mandate 2. Workspaces (folders/projects) are the primary axis for a multi-project terminal user and need persistent, glanceable, one-keystroke access, which drives the two-layer chrome (Layer 1 workspaces 34px, Layer 2 terms and worktrees 30px).
- level: I (likely because the switcher sits as a single PopoverButton in the tab row, `frontend/app/tab/tabbar.tsx:624`, and the Workspace object carries only name/icon/color/tabids, `frontend/types/gotypes.d.ts:2155-2161`)

### Manual absolute layout instead of CSS flex
- driver: Smooth drag-reorder and width animations with full control over the scroll interaction.
- alternatives: A flex row plus a drag-and-drop library, or HTML5 DnD (which `vtabbar.tsx` does use) — simpler, but harder to animate per-pixel with an overlay scroll viewport.
- tradeoff: There is a lot of imperative DOM code (refs, transforms, debounced position caching) and fragile coupling between measured widths and state.
- significance: In GPUI, zenterm gets retained layout and animation natively. Keep the behaviour contract (half-width crossover, edge auto-scroll, debounced single persist), not the mechanism.
- level: I (likely because of the use of `translate3d` and the `animate` class toggling for transitions)

### Commit reorder once, debounced, as a full id list
- driver: Avoid an RPC per intermediate swap during a drag.
- alternatives: Persist every swap, or persist a move delta (from, to) — more chatty, or harder to reconcile.
- tradeoff: A 300ms window during which backend order lags the UI. If the workspace updates concurrently, the local list wins on commit.
- significance: zenterm Layer-1 and Layer-2 reorders persist one full order snapshot per gesture to `zenterm-store` (an atomic checkpoint).
- level: I (likely because `setUpdatedTabsDebounced` sends the whole `tabIds` array, `frontend/app/tab/tabbar.tsx:448`)

## Zenterm mapping
- `zenterm-two-layer-tabbar` replaces the single row with **Layer 1 (34px)**, which always shows all workspaces (OKLCH dot, `!N` badges, `Cmd+Opt+1..9`, `[+]` folder/SSH picker), and **Layer 2 (30px)**, which holds the active workspace's term tabs plus first-class `git worktree` tabs (`⎇ branch`, live CWD chip, `[+]`/`[+wt]`, `Cmd+1..9`). The popover switcher is removed.
- Keep: traffic-light-safe insets, overflow scroll, 120ms reorder animation, a single persisted order per gesture, and close-confirm setting semantics.
- Drop: the Wave AI button and the Electron IPC hops. Model state lives in `zenterm-workspace-model`.
