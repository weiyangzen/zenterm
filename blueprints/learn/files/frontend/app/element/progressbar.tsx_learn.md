# frontend/app/element/progressbar.tsx
- source_path: `frontend/app/element/progressbar.tsx`
- source_hash: `6fd486dc7324b1dab96554fa9d54d332364d8cbdc6c9cf3473fb3347f1d13cb9`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
`ProgressBar`: accessible horizontal progress bar with a percentage label. Input is clamped to 0–100 and exposed via ARIA `progressbar` attributes. Used in sysinfo-style widgets and long operations.

## How
- Progress clamped to [0,100] before rendering — evidence: `frontend/app/element/progressbar.tsx:13`
- ARIA role and value attributes for screen readers — evidence: `frontend/app/element/progressbar.tsx:18`

## Zenterm mapping
- GPUI progress element in zenterm-side-widgets / zenterm-window-shell with clamping and an accessibility label (GPUI a11y where available); numbers use `tabular-nums`.
