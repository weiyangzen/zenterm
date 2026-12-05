# frontend/app/workspace/widgets.tsx
- source_path: `frontend/app/workspace/widgets.tsx`
- source_hash: `51d24a0c65b03094c36e63d4434f733bbd1124c33714f1a4a7240dace1676660`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: why

## What
The right-hand vertical widget rail. It reads the merged `widgets` map from `fullConfigAtom`, filters it per workspace (`shouldIncludeWidgetForWorkspace`), sorts by `display:order`, and renders one icon button per widget. A click hands the widget's static `blockdef` straight to `env.createBlock` (`handleWidgetSelect`). The bottom of the rail holds a Settings & Help popover (Settings, Tips, Secrets, Release Notes, Help, each opening a fixed blockdef such as `view: waveconfig`) and, in dev builds or with `feature:waveappbuilder`, an Apps popover that lists tsunami apps through `ListAllAppsCommand`. A ResizeObserver plus a hidden measurement column switch the rail between `normal`, `compact` and `supercompact`. Right-clicking the rail offers "Edit widgets.json".

**Default `files` widget defect.** Built-in widgets come from the embedded file `pkg/wconfig/defaultconfig/widgets.json`. Its `defwidget@files` entry sits at `pkg/wconfig/defaultconfig/widgets.json:13`, and its blockdef meta is `view: "preview"` with `"file": "~"` (`pkg/wconfig/defaultconfig/widgets.json:19-20`). On the backend, `readConfigPart` reads `defaultconfig.ConfigFS` first and then lays the user's `widgets.json` in the wave config dir over it (`pkg/wconfig/settingsconfig.go:661-666`). The result reaches the frontend as `fullConfig.widgets` (`pkg/wconfig/settingsconfig.go:369`). `widgets.tsx` adds no context of its own: `handleWidgetSelect` passes `widget.blockdef` unchanged to `createBlock` (`frontend/app/workspace/widgets.tsx:58-61`), and `createBlock` sends it to `ObjectService.CreateBlock` without rewriting the meta (`frontend/app/store/global.ts:402-405`). So clicking `files` *always* opens a preview block rooted at `~`, no matter which directory the hot terminal is in. The blockdef also has no `connection` key, so with an SSH terminal focused, `files` still opens the *local* home directory.

## How
- The widget list is pure config data with no runtime context. It goes merged config, then the per-workspace filter, then a sort by `display:order` — evidence: `frontend/app/workspace/widgets.tsx:381-385`
- Sorting treats a missing order as 0, so `defwidget@*` entries with negative orders (-5..-1) always come before user widgets — evidence: `frontend/app/workspace/widgets.tsx:41-49`
- Opening a widget is a passthrough: the static blockdef goes out with only the `magnified` flag, and the focused block, its cwd and its connection are never consulted — evidence: `frontend/app/workspace/widgets.tsx:58-61`
- New blocks are inserted as focused nodes into the static tab's layout tree. Settings, Tips and Secrets pass `ephemeral` so they float instead of splitting — evidence: `frontend/app/store/global.ts:406-416`
- The responsive rail compares the hidden measurement column's scrollHeight with the container height minus a 10px grace margin. If the content overflows it goes compact, and below 32px per widget it goes supercompact — evidence: `frontend/app/workspace/widgets.tsx:393-417`
- Re-measurement is driven by a ResizeObserver on the container, which is disconnected on unmount — evidence: `frontend/app/workspace/widgets.tsx:419-431`
- Config errors bubble up as a red badge on the settings button, from `hasConfigErrors` — evidence: `frontend/app/workspace/widgets.tsx:548`
- The defaults are embedded in the binary and merged under the user file, so a user can override `defwidget@files` but can only ever swap one static path for another — evidence: `pkg/wconfig/settingsconfig.go:661`

## Why
### Widgets are static config blockdefs, not context-aware commands
- driver: Users should be able to add arbitrary widgets (any view plus meta) by editing one JSON file, and built-ins and custom widgets should share one code path.
- alternatives: Widgets as code-level commands that compute a blockdef from the current focus (for example inherit the focused term's `cmd:cwd` and `connection`) — not adopted upstream because it needs per-view resolver logic and breaks the "a widget is just JSON" model.
- tradeoff: Extending is trivial (drop an entry into widgets.json), but every widget is context-blind, which is exactly why `files` opens `~`.
- significance: The `"file": "~"` defect is structural, not a typo. Any design that stores directory-bearing widgets as static blockdefs will regress the same way, so zenterm must treat `files` as a *resolved* action, not a config literal.
- level: I (likely because `handleWidgetSelect` is a two-line passthrough and the defaults live in an embedded JSON loaded through the generic config merge, `pkg/wconfig/settingsconfig.go:661`)

### `"~"` as the files default path
- driver: There has to be a path that is valid on every connection; `~` is expanded by the backend file layer (`ExpandHomeDir`), so it never fails.
- alternatives: Use the focused terminal's OSC 7 cwd (the `cmd:cwd` meta key exists, `frontend/types/gotypes.d.ts:1126`) — better for users, but the static-widget layer has no focus lookup to do it with.
- tradeoff: Always valid, never useful. Every open costs N manual navigation steps, and SSH users land on the wrong host.
- significance: zenterm Mandate 1 (DEC-05) exists to remove this. The zero-`~/` rule says the home fallback may only win when all four richer signals are absent.
- level: I (likely because `~` is the one path that resolves without knowing which connection or block is hot)

### Height-adaptive rail instead of scrolling
- driver: Keep every widget reachable without a scrollbar on short windows.
- alternatives: A scrollable rail or an overflow menu — not used because both hide widgets.
- tradeoff: It costs a hidden duplicate render of all widgets for measurement, plus a re-layout on every resize.
- significance: The rail's density follows window height. zenterm's rail is slim and term-first (terminal, files, optional sysinfo/processes, settings), so one mode is enough.
- level: I (likely because of the dedicated measurement column at `frontend/app/workspace/widgets.tsx:587-592` and the explicit mode thresholds)

## Zenterm mapping
- `zenterm-window-shell` owns the rail, but the `files` button (and `Cmd+E`, `zt view`) emits an *intent* to open files at the hot CWD, never a static blockdef. Resolution goes through `zenterm-cwd::HotCwdResolver::resolve` in 5 levels: (1) focused term `(connection, cwd)`, (2) MRU term in the active Layer-2 tab, (3) the Layer-2 tab / git worktree root, (4) the Layer-1 workspace root, (5) `("local", "$HOME")` only as a last resort.
- The opened `files` view starts in **Live Follow** (`● Following <term>`). A `cd` in the hot terminal, or a focus switch to another term including local↔SSH, retargets it within ≤100 ms local / ≤250 ms warm SSH with no focus steal. Opening a file moves it to AutoPinnedFile, and manual Pin and Re-sync are available (`zenterm-files-model`).
- The connection always travels with the path, so an SSH-focused term never opens local `~`. The free-form widgets.json extension point gives way to a fixed term-first rail, and Settings and Secrets go through the native settings surface.
- The tsunami Apps popover and the builder entry are dropped as out of scope.
