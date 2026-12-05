# frontend/app/modals/userinputmodal.tsx
- source_path: `frontend/app/modals/userinputmodal.tsx`
- source_hash: `cbb5d63ae53a337a04ed7b76d1949a319e8a909873a3d5bf4b92278a1da7bd68`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
Renders backend-initiated user prompts (`UserInputRequest`, pushed by the window-scoped `userinput` event) — e.g. SSH password / passphrase / keyboard-interactive answers and host-key or other confirmations. Shows title with a live countdown, query text (plain or Markdown), a text or password input (unless confirm type), and an optional checkbox (e.g. "don't ask again"). Replies via `UserInputService.SendUserInputResponse` with text, confirm boolean, checkbox state, or an error "Canceled by the user"; then pops the modal.

## How
- Input is a password field unless the request marks the text public, capped at 400 chars — evidence: `frontend/app/modals/userinputmodal.tsx:94`
- Every exit path replies exactly once: Enter submits, Escape/X send cancel error, Cancel sends confirm=false or cancel error by type — evidence: `frontend/app/modals/userinputmodal.tsx:138`
- Countdown from the request's timeout; at zero an automatic cancel reply is sent so the backend never hangs — evidence: `frontend/app/modals/userinputmodal.tsx:126`
- Query text may be rendered as Markdown (backend-supplied, possibly containing remote host strings) — evidence: `frontend/app/modals/userinputmodal.tsx:82`
- Replies are fire-and-forget over the HTTP service channel — evidence: `frontend/app/modals/userinputmodal.tsx:28`
- Checkbox memo has empty deps, so it reflects only the first request's message — evidence: `frontend/app/modals/userinputmodal.tsx:122`

## Zenterm mapping
- zenterm-window-shell native dialogs: `HostKeyTofu` (shows SHA-256 fingerprint, accept-once/accept-and-save/reject; mismatch is a hard fail, no prompt) and `Secret` prompts whose answer is captured into `secrecy::SecretString`, passed in-process to zenterm-conn, zeroized on drop, never logged or serialized.
- Keep timeout auto-cancel and exactly-once reply; render query text as plain text (no Markdown) to prevent spoofed prompt content from remote hosts.
