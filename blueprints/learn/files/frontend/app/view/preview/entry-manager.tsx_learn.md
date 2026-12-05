# frontend/app/view/preview/entry-manager.tsx
- source_path: `frontend/app/view/preview/entry-manager.tsx`
- source_hash: `b1be00058d935c212ffc6a02155587ce78f32f6cf0d1359bf489b5ef1e040ece`
- disposition: replace_redesign → files:zenterm-files-model+zenterm-file-preview+zenterm-files-view
- depth: how

## What
`EntryManagerOverlay`: the small floating name-entry popup used by the directory view for New File, New Folder and Rename. Holds a local input value seeded from `startingValue`, and calls `onSave(value)` on Enter or Save, `onCancel` on Cancel. Positioning comes from floating-ui props passed by the caller.

## How
- The operation kind is a string enum doubling as the visible label — evidence: `frontend/app/view/preview/entry-manager.tsx:8`
- Input auto-focuses and Enter saves with propagation stopped so the directory key handler does not also act — evidence: `frontend/app/view/preview/entry-manager.tsx:44`
- No validation of the entered name happens here (separators/`..` passed through to the caller) — evidence: `frontend/app/view/preview/entry-manager.tsx:47`

## Zenterm mapping
- `zenterm-files-view` inline rename/new-entry field; `zenterm-files-model` validates names (single path component, no NUL, `/` or `..`) before any syscall.
