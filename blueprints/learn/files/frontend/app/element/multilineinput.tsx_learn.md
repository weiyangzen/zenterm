# frontend/app/element/multilineinput.tsx
- source_path: `frontend/app/element/multilineinput.tsx`
- source_hash: `305cfd8cbb42e05a2d8493062276bdb42a79339eac30a6b272dd3c7444183459`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
`MultiLineInput`: auto-growing textarea between `rows` (default 1) and `maxRows` (default 5) lines, then scrolls. Measures the computed line height and padding to size itself on every value change; supports controlled/uncontrolled value, key handling, focus management for input groups. Used for chat/AI input and multi-line config fields.

## How
- Height recomputed by resetting to auto, measuring scroll height and clamping to `maxRows` lines plus padding — evidence: `frontend/app/element/multilineinput.tsx:62`
- Line height detected from computed style with a 24 px fallback — evidence: `frontend/app/element/multilineinput.tsx:99`
- Resize runs whenever value or sizing inputs change — evidence: `frontend/app/element/multilineinput.tsx:111`
- Focus state reported to an enclosing input group — evidence: `frontend/app/element/multilineinput.tsx:87`

## Zenterm mapping
- GPUI multi-line text editor element sized from text layout line count (no DOM measurement); needed only for settings fields since AI chat is dropped.
