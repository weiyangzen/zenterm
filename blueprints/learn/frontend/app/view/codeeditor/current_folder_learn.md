# frontend/app/view/codeeditor
- folder: `frontend/app/view/codeeditor`
- depth: why

## What
Shared Monaco editor wrappers, not a block view on their own:
- `codeeditor.tsx`: `CodeEditor`, editable/readonly single-file editor used by preview `codeedit`, the waveconfig editor and builder tabs.
- `diffviewer.tsx`: `DiffViewer`, read-only side-by-side/inline diff used by the AI file-diff view.
Both map per-block override config (minimap, font size, wrap, sticky scroll, inline diff) to Monaco options and namespace Monaco model paths by blockId.

## How
- Both wrappers derive options from the same override-config keys with font size clamped 6–64 — evidence: `frontend/app/view/codeeditor/codeeditor.tsx:48`
- Model paths are namespaced per block to isolate undo/model state — evidence: `frontend/app/view/codeeditor/codeeditor.tsx:51`
- The diff viewer is read-only on both sides by construction — evidence: `frontend/app/view/codeeditor/diffviewer.tsx:32`
- Monaco itself lives behind `app/monaco/monaco-react`, so this folder only adapts props — evidence: `frontend/app/view/codeeditor/codeeditor.tsx:4`

## Why
### Thin shared wrappers between Monaco and feature views
- driver: several features (preview, config editor, builder, AI diff) need a code editor with consistent fonts and per-block settings.
- alternatives: each feature instantiates Monaco directly — worse because option defaults and model-path rules would diverge and leak models.
- tradeoff: an extra layer and a hard dependency on a large JS editor for every consumer.
- significance: dependency direction is feature views → codeeditor → monaco adapter; zenterm keeps one editor component in `zenterm-file-preview` reused by files and settings, but native (tree-sitter) instead of Monaco.
- level: I (likely because grep shows waveconfig, preview-edit and builder all import `CodeEditor` rather than Monaco)

### Per-block model namespacing
- driver: the same file may be open in two blocks with different dirty state.
- alternatives: key Monaco models by file path only — worse because edits in one block would appear in the other and undo stacks would merge.
- tradeoff: duplicate memory for the same file opened twice.
- significance: zenterm buffers are keyed by (block id, canonical path); external-change detection uses mtime per buffer.
- level: I (likely because the path is built as blockId plus fileName with a UUID fallback)

## Zenterm mapping
- `zenterm-file-preview`: native editor + optional read-only diff renderer, zero JS, tree-sitter highlighting, the same option set; diff is low priority because aifilediff is dropped.
