# frontend/app/view/preview/preview.tsx
- source_path: `frontend/app/view/preview/preview.tsx`
- source_hash: `a05a6aeb7d96594b30317d4034f8e7e8d299b6f0d3e553120cb342527161b331`
- disposition: replace_redesign → files:zenterm-files-model+zenterm-file-preview+zenterm-files-view
- depth: how

## What
React entry for the preview block (`PreviewView`). It renders the error overlay, the routed specialized view, and the header "Open File..." suggestion control (Cmd+O). The `SpecializedViewMap` maps the model's routing string to five components: streaming, markdown, codeedit, csv, directory. It also computes `canPreview` (markdown/csv can toggle between rendered and edit) and implements file-path suggestions by calling FetchSuggestions routed to the block's connection with the current path as cwd.

## How
- View dispatch is a static string → component table; unknown keys render an inline error rather than crashing — evidence: `frontend/app/view/preview/preview.tsx:26`
- The specialized view is keyed by file path, forcing a full remount (fresh editor/table state) on navigation — evidence: `frontend/app/view/preview/preview.tsx:64`
- Only markdown and csv are "previewable" (rendered vs. edit toggle with Cmd+E) — evidence: `frontend/app/view/preview/preview.tsx:34`
- File suggestions are routed to the remote connection (`makeConnRoute`) using the current FileInfo path as cwd, and disposed by widget id — evidence: `frontend/app/view/preview/preview.tsx:74`
- The whole view renders nothing until the connection status is `connected` (connection overlay handled by the block frame) — evidence: `frontend/app/view/preview/preview.tsx:123`
- The error overlay is cleared whenever FileInfo or connection changes — evidence: `frontend/app/view/preview/preview.tsx:115`

## Zenterm mapping
- `zenterm-files-view`: a Rust `match` on `PreviewKind` replaces the string table (exhaustive, compile-checked); the Open-File fuzzy finder runs against the hot-CWD root on the right connection.
- `zenterm-file-preview` owns the rendered/edit toggle for markdown and csv only, same as upstream.
