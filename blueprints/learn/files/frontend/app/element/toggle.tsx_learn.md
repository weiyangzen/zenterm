# frontend/app/element/toggle.tsx
- source_path: `frontend/app/element/toggle.tsx`
- source_hash: `7e93b590b6e74a13a5a24bb8deb4ce8173148a82f143e130a569505592273768`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
`Toggle`: controlled on/off switch built on a hidden checkbox plus a styled slider, with an optional clickable label. Emits the boolean through `onChange`. Used in settings/config UIs.

## How
- Controlled component: checked comes from props, changes reported via callback — evidence: `frontend/app/element/toggle.tsx:19`
- Label click forwards to the hidden input — evidence: `frontend/app/element/toggle.tsx:25`
- Falls back to a random id when none is given (regenerated every render) — evidence: `frontend/app/element/toggle.tsx:31`

## Zenterm mapping
- zenterm-window-shell `Switch` GPUI component for settings, with stable element ids and keyboard (Space) toggling.
