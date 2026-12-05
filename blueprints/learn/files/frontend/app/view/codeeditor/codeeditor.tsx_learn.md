# frontend/app/view/codeeditor/codeeditor.tsx
- source_path: `frontend/app/view/codeeditor/codeeditor.tsx`
- source_hash: `0ff55fde002e61c6826f264118f5b48ea52093bc033aa732b6ddecf32f4e3e77`
- disposition: replace_redesign → files:zenterm-file-preview
- depth: how

## What
`CodeEditor` is the shared React wrapper around the Monaco editor (`MonacoCodeEditor` from `app/monaco`). Used by the preview `codeedit` view, the waveconfig JSON editor, and builder tabs. It derives Monaco options from per-block override config (minimap, sticky scroll, word wrap, font size bounded 6–64), computes a unique Monaco model path per block+file, forwards text changes, and wires an `onMount` hook whose returned cleanup runs on unmount.
Dependencies: monaco-editor (large JS bundle, web workers), the override-config atoms. Side effects: none besides Monaco model creation.

## How
- Default options fix Hack font, 12px, slim scrollbars, no scroll past end, minimap/sticky scroll toggles — evidence: `frontend/app/view/codeeditor/codeeditor.tsx:11`
- Font size is clamped from block/global override config into 6–64 — evidence: `frontend/app/view/codeeditor/codeeditor.tsx:48`
- Monaco model path is `blockId + "/" + fileName` (or a random UUID), isolating undo stacks/models per block even when two blocks open the same file — evidence: `frontend/app/view/codeeditor/codeeditor.tsx:51`
- Cleanup returned by the caller's `onMount` is stored and invoked on unmount, preventing leaked Monaco listeners — evidence: `frontend/app/view/codeeditor/codeeditor.tsx:58`
- Copy-with-syntax-highlighting is disabled so clipboard gets plain text only — evidence: `frontend/app/view/codeeditor/codeeditor.tsx:91`

## Zenterm mapping
- `zenterm-file-preview`: native GPUI text editor with tree-sitter highlighting (zero JS, no workers), same per-block option set and 6–64 font clamp; one buffer per (block, path) for undo isolation; plain-text clipboard only.
