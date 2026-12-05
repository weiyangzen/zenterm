# frontend/app/tab — folder note
- folder: `frontend/app/tab`
- depth: why

## What
All of WaveTerm's top and side chrome for tabs and workspaces:
- **Horizontal strip:** `tabbar.tsx` with `tabbar.scss`, `tab.tsx` with `tab.scss`, `tabbadges.tsx`, `tabcontextmenu.ts`, `updatebanner.tsx`, plus the type-only `tabbarenv.ts` and the empty `tabbar-model.ts` singleton.
- **Alternate left sidebar mode:** `vtabbar.tsx`, `vtab.tsx`, `vtabbarenv.ts`, and the test `vtab.test.tsx`.
- **Workspace UI:** `workspaceswitcher.tsx` with `.scss`, and `workspaceeditor.tsx` with `.scss`.
- **Active tab body:** `tabcontent.tsx`, which mounts `TileLayout`.

**Single-row tabbar + WorkspaceSwitcher bottleneck.** WaveTerm has exactly *one* chrome row (33px, `tabbar.scss`). That row has to hold the traffic-light inset, the AI button, the workspace switcher, every tab of the current workspace, `+`, and the update banner. Workspaces, the coarser and more important axis for multi-project users, get no row at all. They collapse into one 22px icon button (`WorkspaceSwitcher`) that opens a popover listing them. As a result:
- workspaces are invisible until the popover is clicked,
- the active workspace is shown only as an icon,
- there is no per-workspace activity signal,
- switching takes at least two clicks with no keyboard path in this UI,
- the switcher's width is subtracted from tab space, so tabs shrink to 100px sooner and then overflow into a horizontal scroller.

The left-sidebar mode does not fix this either: it lists tabs vertically but mounts the *same* popover button for workspaces. The Workspace object itself carries only name, icon, color and tab ids, with no bound folder, so a workspace cannot even serve as a CWD anchor.

## How
- One row's width budget is shared by all chrome: tab width = (wrapper − drag spacers − app menu − **switcher** − AI button − add button) / N, clamped to 100..130px — evidence: `frontend/app/tab/tabbar.tsx:195-210`
- Overflow becomes horizontal scrolling with an OverlayScrollbars instance created on demand — evidence: `frontend/app/tab/tabbar.tsx:239-246`
- Workspaces render only inside `PopoverContent`, and the closed state is one icon — evidence: `frontend/app/tab/workspaceswitcher.tsx:110-125`
- Vertical mode reuses the same switcher button in its header — evidence: `frontend/app/tab/vtabbar.tsx:72-74`
- The workspace list is fetched N+1 and sequentially on every open — evidence: `frontend/app/tab/workspaceswitcher.tsx:59-74`
- Both bars persist reorder as one full id list through `UpdateWorkspaceTabIdsCommand` — evidence: `frontend/app/tab/vtabbar.tsx:315`
- Shared pieces (badges, context menu builder, validated flag color) are factored out and reused by both orientations — evidence: `frontend/app/tab/vtabbar.tsx:155-160`
- Each component declares a narrow `WaveEnvSubset` env so it can be rendered against mocks — evidence: `frontend/app/tab/tabbarenv.ts:6`

## Why
### Workspaces demoted to a popover so tabs own the only row
- driver: Minimal vertical chrome (33px), with workspaces modelled as rarely switched window-level contexts like browser profiles.
- alternatives: A zenpi-style two-layer bar (workspaces row plus tabs row) — about 30px more height, but workspaces become glanceable and directly addressable. A sidebar workspace list — not offered even in vertical mode.
- tradeoff: Pixels saved versus discoverability, switch latency, and tab width (the switcher eats tab space). Multi-project users pay the most.
- significance: This is the core motivation for zenterm Mandate 2, the **two-layer chrome**: Layer 1 (34px) shows every workspace as a Chrome-like tab, and Layer 2 (30px) shows the active workspace's terms and `git worktree` tabs. Each layer has its own non-colliding shortcut set (`Cmd+Opt+*` vs `Cmd+*`).
- level: I (likely because the Workspace type has no folder or project fields, `frontend/types/gotypes.d.ts:2155-2161`, and the switcher is a PopoverButton inline in the tab row, `frontend/app/tab/tabbar.tsx:624`)

### Two orientations (top or left) sharing leaf components
- driver: Users with many tabs want a vertical list, and tab names are truncated in the horizontal strip.
- alternatives: One orientation done well — less code and fewer inconsistencies (vertical close ignores `tab:confirmclose`, `frontend/app/tab/vtabbar.tsx:377`).
- tradeoff: Two drag systems (mouse math versus HTML5 DnD), two env types, and duplicated rename logic in `tab.tsx` and `vtab.tsx`.
- significance: zenterm picks a single fixed two-layer top chrome. The scaling problem that vertical mode addressed is solved by splitting the axes (workspaces versus tabs), not by rotating one strip.
- level: I (likely because vertical mode was added later as an `app:tabbar` setting, with a separate env and DnD implementation)

### Electron IPC for tab lifecycle, RPC for metadata
- driver: Tab create, close and activate change which WebContentsView is shown, which is owned by the Electron main process. Names, order and flags are plain wave-object updates.
- alternatives: All operations through backend RPC — main would then have to observe and react, which adds latency to view swaps.
- tradeoff: Two control paths per tab, and the UI must coordinate both (for example close → `deleteLayoutModelForTab`).
- significance: zenterm has one process and one model. `zenterm-workspace-model` is the single authority, and the chrome only dispatches commands.
- level: I (likely because `createTab`, `closeTab` and `setActiveTab` live in `env.electron` while renames and order use `env.rpc`, `frontend/app/tab/tabbarenv.ts:7-20`)

## Zenterm mapping
- `zenterm-two-layer-tabbar` replaces the whole folder with Layer 1 (34px, frosted vibrancy, workspaces with OKLCH dot, alias, `!N`, `[+]` folder/SSH, `Cmd+Opt+1..9`) and Layer 2 (30px, term tabs plus `⎇` worktree tabs, live CWD chip, busy/error dot, `[+]`/`[+wt]`, `Cmd+1..9`).
- `zenterm-workspace-model` adds a bound folder per workspace (canonical path, hot-CWD level 4) and worktree roots per tab (level 3), with argv-only `git worktree` and strict name regex.
- Keep: validated colors only, grapheme-safe rename with revert, single-snapshot reorder persistence, focus return to the terminal, traffic-light insets. Drop: vertical mode, tab backgrounds, popover switcher, AI button.
