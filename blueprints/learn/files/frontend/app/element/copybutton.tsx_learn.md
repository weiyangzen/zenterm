# frontend/app/element/copybutton.tsx
- source_path: `frontend/app/element/copybutton.tsx`
- source_hash: `39b85528163341673c2b4bd4f4bb5ed00973df4fc0debbae79ffe2fdcd6779a0`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
`CopyButton`: icon button that runs a caller-provided copy action and swaps its icon from "copy" to a green "check" for 2 s as feedback. Used in markdown code blocks, connection error overlays and similar places.

## How
- Clicks during the 2 s "copied" state are ignored (debounce against double copies) — evidence: `frontend/app/element/copybutton.tsx:20`
- Feedback timer reset on each copy and cleared on unmount — evidence: `frontend/app/element/copybutton.tsx:27`
- The component does not copy itself; the caller supplies the clipboard write — evidence: `frontend/app/element/copybutton.tsx:32`

## Zenterm mapping
- zenterm-window-shell `CopyButton` with the same 2 s check feedback; clipboard writes go through one audited helper (respecting the OSC 52 policy boundary: UI copies are user-initiated only).
