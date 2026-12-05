# frontend/app/view/preview/preview-error-overlay.tsx
- source_path: `frontend/app/view/preview/preview-error-overlay.tsx`
- source_hash: `405877574ec9bfc527eda37f7209c5371efaf126ca3b236163746e4a870309e6`
- disposition: replace_redesign → files:zenterm-files-model+zenterm-file-preview+zenterm-files-view
- depth: how

## What
`ErrorOverlay`: a blurred floating banner at the top of the preview block showing an `ErrorMsg` (status, scrollable text, error/warning icon), a copy-to-clipboard button, optional action buttons (used for "Delete Recursively", "Delete Then Copy", "Sync"), and a dismiss button with optional `closeAction`.

## How
- Level selects icon/color (warning vs error); dismiss is shown by default unless `showDismiss` is false — evidence: `frontend/app/view/preview/preview-error-overlay.tsx:11`
- Error text can be copied to the clipboard for bug reports — evidence: `frontend/app/view/preview/preview-error-overlay.tsx:20`
- Action buttons run their handler then reset the overlay (one-shot confirm pattern for destructive retries) — evidence: `frontend/app/view/preview/preview-error-overlay.tsx:54`
- Dismiss calls the optional `closeAction` hook before clearing — evidence: `frontend/app/view/preview/preview-error-overlay.tsx:72`

## Zenterm mapping
- `zenterm-files-view`: non-modal inline banner component from shared DesignTokens; destructive confirms are explicit dialogs (trash-first), not retry-on-error buttons.
