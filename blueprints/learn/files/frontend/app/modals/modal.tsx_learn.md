# frontend/app/modals/modal.tsx
- source_path: `frontend/app/modals/modal.tsx`
- source_hash: `d56d21cc091b8cc4b080c490594664f6b1fec548583dcb40593936860c56c6c2`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
Base dialog components. `Modal`: portal into `#main` with a backdrop, an X close button ("Close (ESC)"), content area and an optional footer whose Cancel/OK buttons appear only when the corresponding handler is provided (labels and disabled state configurable). `FlexiModal`: same backdrop/portal shell with free-form children plus `Content`/`Footer` subcomponents. Used by About, Message, UserInput, onboarding and builder dialogs.

## How
- Rendered via portal into the app root so dialogs escape block clipping and stacking contexts — evidence: `frontend/app/modals/modal.tsx:71`
- Footer shown only if OK or Cancel handlers exist; each button individually conditional — evidence: `frontend/app/modals/modal.tsx:44`
- Close (X), Cancel and backdrop click are distinct callbacks so callers can map them to different semantics — evidence: `frontend/app/modals/modal.tsx:49`
- Default labels "Cancel"/"Ok", OK is the primary (last) button — evidence: `frontend/app/modals/modal.tsx:95`
- No focus trap or Escape handling here; Escape is handled globally by keymodel popping the modal stack — evidence: `frontend/app/modals/modal.tsx:51`

## Zenterm mapping
- Replaced by native GPUI dialogs in zenterm-window-shell (sheet-style on macOS, attached to the window) with real focus trapping, default/cancel button keyboard semantics (Enter/Escape), and Reduce Motion-aware presentation. Distinct close vs cancel callbacks map to a `DialogOutcome` enum.
