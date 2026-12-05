# frontend/app/monaco/monaco-react.tsx
- source_path: `frontend/app/monaco/monaco-react.tsx`
- source_hash: `86ba9e8370b89c9c6f9f7146087497e28f0701f4430f41405aa3279fd7d0e234`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
Thin in-house React bindings for Monaco (replacing a third-party wrapper). `MonacoCodeEditor` creates
one text model keyed by a `wave://editor/<encoded path>` URI and a standalone editor in a div, forwards
content changes to `onChange`, lets callers hook `onMount` (returning a cleanup), and keeps text,
options, read-only flag and language in sync with props. `MonacoDiffViewer` does the same for a
side-by-side diff with `.orig`/`.mod` models. Consumers: `view/codeeditor/codeeditor.tsx` and
`diffviewer.tsx`. Both relayout on container resize.
Risks: model URIs derive only from path, so two editors on the same path in one renderer would collide
on model creation; full-document replace on every external text change.

## How
- Create-once lifecycle: editor and model are built in a mount-only effect and fully disposed (subscription, caller cleanup, model detach, editor, model) on unmount to avoid leaking Monaco models — evidence: `frontend/app/monaco/monaco-react.tsx:56`
- Feedback-loop guard: a ref flag suppresses `onChange` while applying prop-driven text, so controlled updates do not echo back — evidence: `frontend/app/monaco/monaco-react.tsx:95`
- External text is applied via `pushEditOperations` over the full range, which preserves the undo stack instead of `setValue` — evidence: `frontend/app/monaco/monaco-react.tsx:96`
- Layout is recomputed on `ResizeObserver` callbacks debounced to 100 ms, and the debounce is cancelled on unmount — evidence: `frontend/app/monaco/monaco-react.tsx:73`
- Diff viewer only rewrites a side when its value actually changed, limiting re-diff work — evidence: `frontend/app/monaco/monaco-react.tsx:182`
- Model identity is a URI built from the encoded file path (used by schema `fileMatch` and language services) — evidence: `frontend/app/monaco/monaco-react.tsx:11`

## Zenterm mapping
- Dropped with Monaco. The native quick-edit view in `zenterm-file-preview` / `zenterm-files-view` keeps the useful invariants: one buffer per open file identity, explicit dispose on close, undo-preserving external reloads, and no echo of programmatic changes as user edits.
- Writes go through `zenterm-fs` atomic temp+rename with `O_NOFOLLOW`, rather than an editor-agnostic `onChange` callback; diff display is out of v1 scope.
