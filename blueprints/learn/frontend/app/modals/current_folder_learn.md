# frontend/app/modals/
- folder: `frontend/app/modals`
- source_files: 11 (manifest rows, mapping_mode understand)
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: why

## What
Application dialogs and the machinery to show them:
- Base: `modal.tsx` (+ `modal.scss`) — portal dialog shell with backdrop, close, optional OK/Cancel footer; `FlexiModal`.
- Stack plumbing: `modalregistry.tsx` (name → component), `modalsrenderer.tsx` (renders the `modalsModel` stack, onboarding gates, publishes `modalOpen`).
- Dialogs: `userinputmodal.tsx` (backend prompts: passwords, confirmations, with countdown), `messagemodal.tsx` (+ scss), `about.tsx`.
- Block-scoped popovers: `typeaheadmodal.tsx` (+ scss) and `conntypeahead.tsx` (connection picker).

## How
- Modals are pushed by name onto a global stack and resolved through a registry — evidence: `frontend/app/modals/modalregistry.tsx:26`
- Visible-modal state feeds `atoms.modalOpen`, which blocks key dispatch to panes — evidence: `frontend/app/modals/modalsrenderer.tsx:53`
- Global dialogs portal to the app root; block popovers portal into the block element — evidence: `frontend/app/modals/typeaheadmodal.tsx:259`
- Backend prompts always get exactly one reply, including timeout auto-cancel — evidence: `frontend/app/modals/userinputmodal.tsx:126`
- Secret prompts use a password input unless marked public — evidence: `frontend/app/modals/userinputmodal.tsx:94`
- Connection switching resets cwd, then ensures the connection — evidence: `frontend/app/modals/conntypeahead.tsx:360`

## Why
### Name-addressed modal stack instead of components owning their dialogs
- driver: dialogs must be openable from non-React code (backend `userinput` events, native menu About, keymodel Escape).
- alternatives: local component state per dialog — impossible to trigger from event handlers or the main process.
- tradeoff: stringly-typed names and `any` props; unknown names silently render nothing; same-name modals collide on React keys.
- significance: zenterm uses a typed `ModalKind` queue in zenterm-window-shell so backend prompts (host-key TOFU, passwords) are type-checked and cannot be lost.
- level: I (likely because `global.ts` pushes `UserInputModal` and `AboutModal` by name from event/menu handlers)

### Backend-driven prompts with a deadline
- driver: the Go side (SSH auth, host-key confirmation) blocks waiting for a human answer.
- alternatives: synchronous IPC prompt in Electron main — would couple SSH code to Electron.
- tradeoff: prompts travel as JSON over localhost (password replies cross the HTTP service channel), and a hidden window can miss the prompt until timeout.
- significance: zenterm answers in-process with `SecretString` and never puts secrets on any socket; deadline + exactly-once reply is kept.
- level: I (likely because `UserInputRequest` carries `timeoutms` and `requestid`, and every UI exit path replies)

### Block-scoped popovers vs app-level dialogs
- driver: the connection picker relates to one pane and must stay aligned with its header while other panes remain usable.
- alternatives: global centered modal — loses spatial context and blocks the whole window.
- tradeoff: manual geometry math and a separate component family from `Modal`.
- significance: zenterm keeps the distinction: anchored pane popovers for per-pane choices, window sheets for security decisions (host-key, secrets) that must not be missed.
- level: I (likely because `TypeAheadModal` portals into `blockRef` and anchors to the header button)

## Zenterm mapping
- zenterm-window-shell: native GPUI dialogs (sheets) for confirmations, host-key TOFU (fingerprint shown, mismatch hard-fails), secret prompts (`SecretString`, zeroize on drop); anchored popover for the connection picker; modal-open flag gates PTY input.
- Dropped: onboarding/TOS, builder dialogs, Markdown in prompts, telemetry in About.
