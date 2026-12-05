# frontend/app/modals/messagemodal.tsx
- source_path: `frontend/app/modals/messagemodal.tsx`
- source_hash: `0d2980399e5ef36b6cb8bcfdab246da6521bda8d7a3bb14189a20823f13446d8`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
`MessageModal`: simplest informational dialog — renders arbitrary children inside `Modal` with only an OK button; OK and close both pop the top of the modal stack. Registered as "MessageModal" so any code can show a message via `modalsModel.pushModal("MessageModal", {children})`.

## How
- OK and X both resolve to the same pop action (no cancel path) — evidence: `frontend/app/modals/messagemodal.tsx:16`
- Registered by display name for registry lookup — evidence: `frontend/app/modals/messagemodal.tsx:22`

## Zenterm mapping
- A native GPUI alert (`ModalKind::Message`) in zenterm-window-shell; prefer non-modal toasts for non-blocking information.
