# frontend/app/hook/useLongClick.tsx
- source_path: `frontend/app/hook/useLongClick.tsx`
- source_hash: `2bc7c900d6d0f44f62fd02fa059f804882362057595963518881b761ba05f783`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
`useLongClick(ref, onClick, onLongClick, disabled, ms=300)` attaches native mouse listeners to distinguish a normal click from a press-and-hold. After `ms` of holding, `onLongClick` fires and the subsequent click event is swallowed; otherwise `onClick` runs. Used by buttons that have a secondary long-press action (e.g. menus).

## How
- A timer started on mousedown fires the long action and sets a flag — evidence: `frontend/app/hook/useLongClick.tsx:16`
- Release or leaving the element cancels the timer — evidence: `frontend/app/hook/useLongClick.tsx:24`
- The click following a long press is prevented and not propagated — evidence: `frontend/app/hook/useLongClick.tsx:30`
- Listeners are skipped entirely when disabled and removed on cleanup — evidence: `frontend/app/hook/useLongClick.tsx:43`

## Zenterm mapping
- Long-press is non-idiomatic on macOS desktop; zenterm-window-shell uses explicit chevron/secondary-click menus instead. If needed, a GPUI mouse-down timer element reproduces the same "swallow click after long press" rule.
