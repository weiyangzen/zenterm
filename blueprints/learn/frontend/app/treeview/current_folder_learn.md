# frontend/app/treeview
- folder: `frontend/app/treeview`
- depth: why

## What
A standalone, generic tree component plus its tests:
- `treeview.tsx`: `TreeView` (virtualized, lazily loaded, keyboard-navigable tree over a node map with per-node child-loading state) and the pure `buildVisibleRows` flattener.
- `treeview.test.ts`: unit tests of the flattener (dir-first sort, synthetic loading/capped rows).
Upstream it is only exercised by a component preview page and tests; the preview block still uses the flat directory table. It points to the intended direction for a tree-based files view.

## How
- Data access is injected (`fetchDir(id, limit)`), keeping the component transport-agnostic — evidence: `frontend/app/treeview/treeview.tsx:59`
- Pure flattening separated from rendering for testability — evidence: `frontend/app/treeview/treeview.tsx:109`
- Bounded per-directory fetch (500 by default) with an explicit capped state — evidence: `frontend/app/treeview/treeview.tsx:211`
- Windowed rendering via a virtualizer — evidence: `frontend/app/treeview/treeview.tsx:252`
- Tests validate ordering and synthetic rows without a DOM — evidence: `frontend/app/treeview/treeview.test.ts:24`

## Why
### Generic component at `app/treeview` rather than inside `view/preview`
- driver: a tree is useful beyond the preview block (sidebars, pickers) and should not depend on PreviewModel.
- alternatives: build the tree into preview-directory — worse because it would inherit the model's RPC and meta coupling and could not be tested in isolation.
- tradeoff: not yet integrated, so two directory UIs coexist upstream.
- significance: dependency direction is feature → treeview, never treeview → feature; zenterm mirrors this with a reusable tree widget in `zenterm-files-view` fed by `zenterm-files-model`.
- level: I (likely because the only importers are the preview page and its test)

### Lazy load + cap + virtualization
- driver: repository roots such as `node_modules` or `target` can hold huge directory counts.
- alternatives: eager recursive listing — worse because latency and memory explode and remote (SSH) listing becomes unusable.
- tradeoff: truncated views ("Showing first N entries") and a per-node state machine.
- significance: required to meet zenterm's `<= 100 ms` local / `<= 250 ms` warm SSH hot-CWD sync budget and the idle RSS budget.
- level: I (likely because `maxDirEntries` defaults to 500 and the `capped` status is surfaced in UI)

## Zenterm mapping
- `zenterm-files-view`: GPUI uniform-list tree reusing the 5-state child model, dir-first ordering, entry cap, and a pure flatten function with Rust tests; root follows the hot-CWD resolver, preserving expansion when the new CWD stays inside the root.
