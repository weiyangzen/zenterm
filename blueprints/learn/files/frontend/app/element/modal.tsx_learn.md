# frontend/app/element/modal.tsx
- source_path: `frontend/app/element/modal.tsx`
- source_hash: `0cc869f9ee664198d4e4b9444e557a4a97027be20ee68cfbb21cf1a1682f02bc`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
Older/simple modal primitive (separate from `app/modals/modal.tsx`): `WaveModal` composes an internal `Modal` (overlay container + native `<dialog>` element), a header (title + optional description), scrollable content and a footer with a single submit button. Clicking the overlay (outside the dialog) triggers cancel.

## How
- Outside-click detection by checking that the event target is the overlay container itself — evidence: `frontend/app/element/modal.tsx:17`
- Single primary action button with configurable label (default "Ok") — evidence: `frontend/app/element/modal.tsx:77`
- Header accepts either a string title or a custom node — evidence: `frontend/app/element/modal.tsx:47`

## Zenterm mapping
- Collapsed into the single zenterm-window-shell native dialog component (see modals folder); no duplicate modal systems.
