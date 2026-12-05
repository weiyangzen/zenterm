# frontend/app/tab/workspaceswitcher.tsx
- source_path: `frontend/app/tab/workspaceswitcher.tsx`
- source_hash: `1370b0eb540d768b36ea49f413095a737264cb6185d3e02f00f4ff8bebc3d153`
- disposition: replace_redesign → chrome:zenterm-two-layer-tabbar
- depth: why

## What
The only UI for workspaces in WaveTerm. It is a single icon button inside the one-row tab bar (or the VTabBar header) that opens a headless-UI **popover** (256px wide, list capped at 400px with overlay scrollbars). The popover lists every workspace from `WorkspaceService.ListWorkspaces` + `GetWorkspace`, each as an expandable row showing icon, name, a pencil edit button, and a check or window icon if it is open in some window. Clicking a row calls `electron.switchWorkspace(oid)` and closes the popover by dispatching a synthetic Escape keydown. Expanding a row shows `WorkspaceEditor` (name, color, icon, delete). The footer offers "Create new workspace", or "Save workspace" when the current one is an unsaved, nameless workspace. The list refreshes on `workspace:update` events and on every button click.

**Bottleneck.** Workspaces are hidden behind this popover in a single row. From the main chrome the user cannot see how many workspaces exist, which one is active (only its icon shows, or a generic SVG if unsaved), or which ones have activity. Every switch costs at least two clicks plus a visual scan, and there is no keyboard path in this component. A Workspace object holds only name, icon, color, tab ids and the active tab. It has no bound folder or root path, so a workspace cannot anchor a CWD.

## How
- The list fetch is N+1 and sequential: one `ListWorkspaces`, then an awaited `GetWorkspace` per entry inside a loop, re-run on every open and on every `workspace:update` event — evidence: `frontend/app/tab/workspaceswitcher.tsx:59-74`
- Live refresh subscribes to the `workspace:update` wave event, and the subscription is returned as the effect cleanup — evidence: `frontend/app/tab/workspaceswitcher.tsx:76-83`
- The active-workspace display is a single icon. Unsaved workspaces (no name or icon) show a generic SVG and a "Save workspace" action instead of "Create" — evidence: `frontend/app/tab/workspaceswitcher.tsx:93-99`
- The entire workspace list exists only inside `PopoverContent`, so nothing is rendered in the chrome while the popover is closed — evidence: `frontend/app/tab/workspaceswitcher.tsx:110-133`
- Switching goes through Electron, and the popover is closed by a synthetic `Escape` keydown on the document, a workaround stated in a comment — evidence: `frontend/app/tab/workspaceswitcher.tsx:219-223`
- Electron's `switchWorkspace` opens a *new window* rather than replacing the current unsaved, non-empty workspace, so switching may change windows instead of swapping in place — evidence: `emain/emain-window.ts:396-406`
- Edits are optimistic: the local atom is updated immediately and `UpdateWorkspace` is persisted only when the name is non-empty — evidence: `frontend/app/tab/workspaceswitcher.tsx:172-185`
- `splitAtom` gives each row its own atom, so editing one entry does not re-render the others — evidence: `frontend/app/tab/workspaceswitcher.tsx:49-50`

## Why
### Workspaces behind a popover, not a visible strip
- driver: Workspaces were designed as a heavyweight, window-scoped context (like browser profiles), switched rarely, so they get one button to save chrome space.
- alternatives: A persistent workspace row (zenpi-style Layer 1) — costs ~30px vertically but makes workspaces glanceable and directly clickable. A sidebar list (VTabBar mode only relocates the same popover button).
- tradeoff: Space is saved at the cost of discoverability and switch latency. Multi-project users, who are exactly the people who need workspaces, pay the highest cost.
- significance: This motivates zenterm's **two-layer chrome**: Layer 1 (34px) always shows all workspaces as Chrome-like tabs with accent dots and `!N` badges, switched by `Cmd+Opt+1..9` or `Cmd+Opt+[`/`]`. Layer 2 (30px) shows the active workspace's term tabs and git worktrees. Hiding the primary axis behind a popover is the thing zenterm removes.
- level: I (likely because the Workspace type has only name/icon/color/tabids, `frontend/types/gotypes.d.ts:2155-2161`, so it was not designed as a project or folder container)

### Workspace ⇄ window binding with new-window fallback
- driver: A workspace is owned by at most one window, and unsaved work must not be silently dropped.
- alternatives: Always swap in place, discarding or auto-saving the unsaved workspace — this risks losing state.
- tradeoff: Switching becomes unpredictable, because sometimes it focuses another window and sometimes it opens a new one.
- significance: zenterm decouples workspaces from OS windows. All Layer-1 workspaces live in one window model, background PTYs stay live in the server, and switching swaps only Layer 2 and the split layout.
- level: V (`emain/emain-window.ts:396` comment: "If the workspace is already owned by a window, then we can just call SwitchWorkspace without first prompting the user, since it'll just focus to the other window.")

### Fetch-on-open instead of a subscribed store
- driver: Simplicity: the popover is rarely opened, so refetching then is cheap enough.
- alternatives: Keep a reactive workspace-list store pushed by the backend — required anyway once the list is always visible.
- tradeoff: N+1 sequential RPCs per open, and the list is only as fresh as the last event or open.
- significance: An always-visible Layer 1 needs a push-based, O(1)-per-update workspace list in `zenterm-workspace-model`, not refetch-on-open.
- level: I (likely because the refresh is tied to the PopoverButton onClick, `frontend/app/tab/workspaceswitcher.tsx:119-121`)

## Zenterm mapping
- `zenterm-two-layer-tabbar` Layer 1 (34px) replaces this popover: a frosted strip of workspace tabs (canonicalized folder path identity, alias, OKLCH accent dot, `!N` badges, close, drag-reorder, `[+]` open folder or SSH via `Cmd+Shift+O`). Layer 2 (30px) holds terms and worktrees for the active workspace.
- `zenterm-workspace-model` adds what the Workspace type lacks: a bound root folder, which is level 4 of the hot-CWD chain, along with `MAX_WORKSPACES = 64`, select-existing on duplicate folders, and a last-workspace quit guard.
- Inline rename and color/icon editing move into the Layer-1 tab (double-click, context menu). Delete is guarded, with no synthetic-Escape hacks.
