# frontend/app/workspace — folder note
- folder: `frontend/app/workspace`
- depth: why

## What
The window-body shell of the renderer. `workspace.tsx` composes the tab bar, the resizable left group (vertical tab bar and AI panel), the active tab's tiled content, and the right widget rail. `workspace-layout-model.ts` is the singleton that owns that horizontal panel geometry and persists it to tab and workspace meta. `widgets.tsx` is the right rail that turns config-driven widget entries into new blocks. `widgetfilter.ts` with `widgetfilter.test.ts` is the pure per-workspace visibility predicate. This folder is where WaveTerm's `files` defect surfaces: the rail creates blocks from static config blockdefs, so `defwidget@files` always opens `"file": "~"` (`pkg/wconfig/defaultconfig/widgets.json:19-20`).

## How
- The view composes and the model computes: `workspace.tsx` only registers refs and forwards resize and focus events, and all geometry math lives in `WorkspaceLayoutModel` — evidence: `frontend/app/workspace/workspace.tsx:64-83`
- Layout percentages are derived from clamped pixel widths and committed imperatively under an `inResize` guard — evidence: `frontend/app/workspace/workspace-layout-model.ts:210-216`
- The rail is driven entirely by merged config (embedded defaults plus user widgets.json), filtered then sorted — evidence: `frontend/app/workspace/widgets.tsx:381-385`
- Widget activation passes the static blockdef straight to `createBlock` with no hot-CWD or connection context — evidence: `frontend/app/workspace/widgets.tsx:58-61`
- Pure logic is split out for unit tests (the filter predicate plus a vitest file) — evidence: `frontend/app/workspace/widgetfilter.test.ts:12-16`
- Rail visibility is per-workspace meta, `layout:widgetsvisible`, defaulting to true — evidence: `frontend/app/workspace/workspace-layout-model.ts:75-79`

## Why
### Singleton layout model separate from the React tree
- driver: Panel geometry has to be changed from outside the component tree (the AI button in the tab bar, keybindings, window resize) and persisted with debouncing.
- alternatives: Keep geometry in React state inside `WorkspaceElem` — rejected because the callers (tab bar buttons, `setAIPanelVisible`) would need prop drilling or context, and the library's imperative `setLayout` would fight declarative re-renders.
- tradeoff: There is hidden global mutable state and refs registered once on mount, as the comment on registration warns, in return for predictable imperative control.
- significance: Window chrome geometry is a model concern, not a view concern. zenterm's GPUI shell follows the same split, with a model entity owning geometry and views observing it.
- level: V (`frontend/app/workspace/workspace.tsx:62-63` comment: showLeftTabBar is a seed only, "re-registering refs on config changes would redundantly re-run commitLayouts")

### Widgets as config data owned by the backend config system
- driver: One mechanism for built-in and user widgets, live-reloaded with the rest of config.
- alternatives: Hard-coded rail buttons with context-aware handlers — not chosen upstream, likely to keep user extensibility.
- tradeoff: The extensibility costs context awareness, so `files` opens `~` and ignores the hot terminal and its connection.
- significance: This is the root cause behind zenterm Mandate 1. zenterm reverses the dependency direction, so the rail asks `zenterm-cwd` for the hot `(connection, cwd)` at activation time instead of reading a literal.
- level: I (likely because `defwidget@*` entries ship in the embedded config FS and are merged like any other config part, `pkg/wconfig/settingsconfig.go:661`)

### Workspace shell separate from `tab/` chrome
- driver: The tab strip, which renders and reorders tabs, changes for different reasons than the window body.
- alternatives: One monolithic window component — harder to remount just the strip on workspace switch (`TabBar` is keyed by `ws.oid`).
- tradeoff: The layers share one singleton and must coordinate tab-bar position (`app:tabbar`) across both folders.
- significance: zenterm keeps the boundary: `zenterm-two-layer-tabbar` handles chrome and `zenterm-window-shell` handles the body and rail, both reading `zenterm-workspace-model`, with no leaf-to-leaf imports.
- level: I (likely because of the `key={ws.oid}` remount and the separate tabbar env types)

## Zenterm mapping
- `zenterm-window-shell` absorbs the shell, geometry and rail. The `files` rail action resolves through `HotCwdResolver` in 5 levels (focused term → MRU term → L2 tab/worktree root → L1 workspace root → `~` last) and opens in Live Follow.
- The AI panel, vtab group, tsunami apps and the user widgets.json extension are dropped. Per-tab crash isolation and focus-return-to-terminal are kept.
