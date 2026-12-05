# frontend/app/view — folder note
- folder: `frontend/app/view`
- depth: why

## What
The home of all block *view* implementations. Each subfolder supplies a ViewModel class plus React component for one `view` meta value, registered by string in `frontend/app/block/blockregistry.ts`:
- `term`: terminal (chunk E)
- `preview`: the files and preview family (directory listing, markdown, code via Monaco, CSV, streaming media and PDF, edit mode)
- `codeeditor`: the Monaco wrapper and diff viewer used by preview
- `sysinfo`: CPU/memory time-series plots
- `processviewer`: process table with signals
- `waveconfig`: the settings, JSON and secrets UI
- out of scope for zenterm: `webview`, `waveai`, `aifilediff`, `vdom`, `tsunami`, `launcher`, `helpview`, `quicktipsview`

The block frame (`frontend/app/block/`) supplies the header, connection button and focus handling. Views supply only `viewType`, icon, name, header elements and the content component through the `ViewModel` interface. Within this folder, `preview` is where the `files` widget lands (`view: preview, file: ~`), so the hot-CWD defect is resolved downstream of here.

## How
- String-keyed registry: `view` meta maps to a ViewModel constructor, and unknown views fall back to a default model with only icon and name — evidence: `frontend/app/block/blockregistry.ts:23-48`
- Construction is uniform: every view model gets `{blockId, nodeModel, tabModel, waveEnv}` — evidence: `frontend/app/block/blockregistry.ts:51-62`
- The ViewModel contract is a bag of optional jotai atoms (header text, icon buttons, manageConnection, noPadding, and so on), so the frame renders consistently and views opt into features — evidence: `frontend/types/custom.d.ts:305-343`
- One model class can serve several view names (`cpuplot` and `sysinfo` both map to `SysinfoViewModel`) for backward compatibility — evidence: `frontend/app/block/blockregistry.ts:28-29`
- Views that are remote-capable declare `manageConnection` and get the frame's connection picker, and their data paths are keyed by connection — evidence: `frontend/types/custom.d.ts:336-337`

## Why
### One folder per view type behind a string registry
- driver: Blocks are persisted as `{view, meta}` in the backend, so the frontend must reconstruct the right view from a string, including for user-defined widgets.
- alternatives: A static switch inside `block.tsx` — couples the frame to every view. Dynamic plugins — more isolation but much heavier.
- tradeoff: Adding a view is one line, but the registry imports every view eagerly (Monaco, xterm, webview), which grows bundle size and memory.
- significance: zenterm keeps the *pattern* (a `zenterm-view-api::BlockViewFactory` keyed by view kind) but registers only term, files, preview, sysinfo, processes and settings, each a native GPUI view with lazy parsers (the idle RSS budget is ≤45 MB).
- level: I (likely because block meta persists `view` as a string and `makeViewModel` looks it up at mount, `frontend/app/block/blockregistry.ts:57-60`)

### Frame/content split (block frame owns header, connection and focus)
- driver: Uniform header, connection, magnify and close UX across heterogeneous views.
- alternatives: Each view renders its own chrome — inconsistent, and it duplicates focus and connection logic.
- tradeoff: The ViewModel interface grows into a wide optional-atom bag, and views carry frame concerns as atoms.
- significance: The zenterm split-pane canvas (`zenterm-window-shell`) owns the frame (1.5px focus ring, 60% dimmed inactive headers), and views implement a narrow trait. This keeps leaf crates free of chrome dependencies (no leaf→leaf imports).
- level: I (likely because of the comments on the ViewModel fields describing header and connection hooks, `frontend/types/custom.d.ts:305-343`)

### Files as a generic "preview" view opened at a static path
- driver: One view handles both directories and files. It is opened at whatever `file` meta the creator supplies, and the widget supplies `~`.
- alternatives: A dedicated files explorer that subscribes to the focused terminal's cwd — needs cross-block focus or CWD plumbing that the view layer does not have.
- tradeoff: It works as a general viewer, but it is disconnected from the terminal the user is actually in.
- significance: zenterm splits this into `zenterm-files-model` (a hot-CWD controller with 5-level resolution and Live Follow), `zenterm-file-preview` (zero-JS: tree-sitter plus a pure-Rust CommonMark/GFM renderer, no raw HTML or scripts, no Monaco) and `zenterm-files-view`.
- level: I (likely because `defwidget@files` is `view: preview` with `file: ~`, `pkg/wconfig/defaultconfig/widgets.json:19-20`)

## Zenterm mapping
- `preview`, `codeeditor` and the treeview go to `targets/files/` (`zenterm-files-model`, `zenterm-file-preview`, `zenterm-files-view`), with canonical path containment, `O_NOFOLLOW`, atomic writes and trash-first delete.
- `sysinfo` and `processviewer` go to `zenterm-side-widgets` (native plots, bounded ring buffers, confirmed signals). `waveconfig` goes to the `zenterm-window-shell` settings surface (secrets in the OS keychain). `term` goes to chunk E / the term leaf.
- `webview`, `waveai`, `aifilediff`, `vdom`, `tsunami`, `launcher`, `helpview` and `quicktipsview` are dropped (no embedded browser, no JS execution surface).
