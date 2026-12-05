# frontend/app/tab/tabcontextmenu.ts
- source_path: `frontend/app/tab/tabcontextmenu.ts`
- source_hash: `f348125ca78d9fdfbacc6bcb739f0a4d5cf55ae3073a3dd678a3d1a80d794c61`
- disposition: replace_redesign → chrome:zenterm-two-layer-tabbar
- depth: how

## What
Builds the context menu descriptors shared by the horizontal and vertical tabs. `buildTabContextMenu` has these entries: Rename, Copy TabId, a Flag Tab submenu (None plus seven fixed colors stored in `tab:flagcolor` meta), a Backgrounds submenu (from the `backgrounds` config, written to `tab:background` meta plus telemetry), the tab bar position (Top or Left, which writes the global `app:tabbar` config), and Close Tab. `buildTabBarContextMenu` holds only the position submenu. The functions are pure data builders, and their click handlers fire RPCs.

## How
- Flag colors are a fixed curated list of hex values, not free input, so the menu can only write known-valid colors (renderers still validate the value) — evidence: `frontend/app/tab/tabcontextmenu.ts:10-18`
- Checkbox state is read synchronously from the global store at build time (current flag, current tab bar position) — evidence: `frontend/app/tab/tabcontextmenu.ts:54-55`
- Clearing the flag writes `null` meta, which deletes the key rather than storing an empty string — evidence: `frontend/app/tab/tabcontextmenu.ts:61-64`
- Background entries are sorted by `display:order` and filtered for null configs. Applying one clears `bg:*` first and then sets the key — evidence: `frontend/app/tab/tabcontextmenu.ts:79-110`
- Tab bar position is a *global* config write from a per-tab menu, so it changes every window — evidence: `frontend/app/tab/tabcontextmenu.ts:20-36`

## Zenterm mapping
- `zenterm-two-layer-tabbar` context menus: Layer 2 gets Rename, Copy path/branch, an accent color from the OKLCH palette only, Close, and for worktree tabs "Remove worktree" with a dirty-tree refusal. Layer 1 gets Rename alias, accent, and Close workspace with the last-workspace guard.
- Dropped: tab backgrounds and top/left tab bar position. The two-layer top chrome is fixed.
