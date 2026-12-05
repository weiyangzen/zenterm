# frontend/app/treeview/treeview.tsx
- source_path: `frontend/app/treeview/treeview.tsx`
- source_hash: `d09df7f2255b27e8329abfbe140c653d77cdd8e617c3736ecfb52ae75f7f29c6`
- disposition: replace_redesign → files:zenterm-files-view
- depth: how

## What
`TreeView` is a generic, virtualized, lazily loaded file tree component (not yet wired into the preview block; exercised by a component preview page and unit tests). Nodes live in a `Map<id, TreeNodeData>` with per-node `childrenStatus` (unloaded, loading, loaded, error, capped). The pure function `buildVisibleRows` flattens expanded nodes into rows, inserting synthetic loading/error/"Showing first N entries" rows. Children are fetched on expand via a caller-supplied `fetchDir(id, limit)`. Keyboard: arrows move/expand/collapse/jump to parent or first child; Enter opens files. Exposes an imperative ref for programmatic selection/scroll.

## How
- Child loading is a 5-state machine per node; capped is distinct from loaded so the UI can show truncation — evidence: `frontend/app/treeview/treeview.tsx:19`
- Directories sort before files, then case-insensitive label, then id as a deterministic tiebreak — evidence: `frontend/app/treeview/treeview.tsx:91`
- Flattening is a pure function of (nodes, roots, expandedIds), memoized, which makes it unit-testable — evidence: `frontend/app/treeview/treeview.tsx:109`
- Directory fetch is capped (default 500 entries) to bound memory/latency on huge dirs — evidence: `frontend/app/treeview/treeview.tsx:211`
- Rows are windowed with `@tanstack/react-virtual` using a fixed row height estimate and overscan — evidence: `frontend/app/treeview/treeview.tsx:255`
- Loads are idempotent: only `unloaded` nodes fetch; not-found/errored nodes never retry implicitly — evidence: `frontend/app/treeview/treeview.tsx:290`
- Fetch errors are captured into the node (`staterror`) and rendered as a synthetic row, never thrown — evidence: `frontend/app/treeview/treeview.tsx:323`

## Zenterm mapping
- `zenterm-files-view`: GPUI uniform-list tree with the same 5-state child model, dir-first sort, 500-entry cap with "Showing first N" row, and pure flatten function (property-tested in Rust). Root is the hot-CWD resolved directory; expansion state survives Follow updates when the new CWD is inside the current root.
