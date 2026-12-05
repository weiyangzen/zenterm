# frontend/app/view/codeeditor/diffviewer.tsx
- source_path: `frontend/app/view/codeeditor/diffviewer.tsx`
- source_hash: `3d6b00820defca17755bc89a513d074444cea3ce510aa08456459caeb8e3924b`
- disposition: replace_redesign → files:zenterm-file-preview
- depth: how

## What
`DiffViewer` wraps Monaco's diff editor (`MonacoDiffViewer`) for read-only original-vs-modified comparison. Consumed by the AI file-diff view (dropped in zenterm). Options come from per-block overrides (minimap, font size 6–64, inline vs side-by-side). Model path is per block+file like `CodeEditor`.

## How
- Diff is strictly read-only on both sides (readOnly plus non-editable original) — evidence: `frontend/app/view/codeeditor/diffviewer.tsx:32`
- Side-by-side is the default; the `editor:inlinediff` override flips to inline only when explicitly set — evidence: `frontend/app/view/codeeditor/diffviewer.tsx:56`
- Model path namespaced by blockId to avoid model collisions between blocks — evidence: `frontend/app/view/codeeditor/diffviewer.tsx:45`

## Zenterm mapping
- `zenterm-file-preview`: optional native read-only diff renderer (line diff via `similar`-class algorithm + tree-sitter highlight) reused later for git-worktree status; no Monaco. Low priority since its only upstream consumer (aifilediff) is out of scope.
