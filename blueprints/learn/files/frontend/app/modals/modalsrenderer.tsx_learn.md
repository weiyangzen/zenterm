# frontend/app/modals/modalsrenderer.tsx
- source_path: `frontend/app/modals/modalsrenderer.tsx`
- source_hash: `b7db5b471305b12dea9c2149df75916caa146c6243f7f86a187bd5bd1866b2e5`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
`ModalsRenderer`: renders every modal on the `modalsModel` stack (resolved through the registry), plus the new-install onboarding (opened when TOS is not agreed) and the upgrade onboarding (opened once on primary-tab startup when the client's last onboarding version is older than current, via semver). Publishes whether any modal is visible into `atoms.modalOpen`, which keymodel and block focus logic use to suppress block key dispatch and focus-follows-cursor.

## How
- Stack rendered in order; components keyed by display name (two instances of the same modal would collide) — evidence: `frontend/app/modals/modalsrenderer.tsx:25`
- TOS gate forces onboarding open whenever the client object says not agreed — evidence: `frontend/app/modals/modalsrenderer.tsx:35`
- Upgrade onboarding only on the primary tab, only after TOS, version compared with semver — evidence: `frontend/app/modals/modalsrenderer.tsx:48`
- Global modal-open flag derived from the rendered list — evidence: `frontend/app/modals/modalsrenderer.tsx:53`

## Zenterm mapping
- zenterm-window-shell modal host renders the top of a typed modal queue and exposes `modal_open` to input routing so PTY input and pane focus changes are suppressed while a dialog is up. TOS/upgrade onboarding dropped.
