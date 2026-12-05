# frontend/app/treeview/treeview.test.ts
- source_path: `frontend/app/treeview/treeview.test.ts`
- source_hash: `2d01789a7f3cd914239e84edd17b7fda9a08b1b3b99048812a808d4d2ac776d2`
- disposition: replace_redesign → files:zenterm-files-view
- depth: what

## What
Vitest unit tests for the pure `buildVisibleRows` function of the tree view. Two cases: (1) directories sort before files and files sort alphabetically by label regardless of id order; (2) a `loading` node emits a synthetic loading row, and a `capped` node emits its children followed by a synthetic capped row. Tests use an in-memory node map with no DOM, which shows the design intent of keeping tree flattening pure.

## Zenterm mapping
- Port as Rust unit/property tests in `zenterm-files-view` for the flatten function: dir-first ordering, synthetic loading/error/capped rows, deterministic tiebreak.
