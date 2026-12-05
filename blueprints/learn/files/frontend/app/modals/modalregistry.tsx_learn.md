# frontend/app/modals/modalregistry.tsx
- source_path: `frontend/app/modals/modalregistry.tsx`
- source_hash: `0f93a7c1a37f96cf697419f3f7d1e75734457d1ce050b12cc5207f72b982ba36`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
Name → component registry for stack-driven modals: new-install onboarding, upgrade onboarding (+ patch), `UserInputModal`, `AboutModal`, `MessageModal`, builder dialogs (publish app, rename/delete file, set secret). `getModalComponent(name)` resolves the display name pushed onto `modalsModel`.

## How
- Keys derive from each component's `displayName` with a literal fallback, so the name used in `pushModal` matches the component — evidence: `frontend/app/modals/modalregistry.tsx:14`
- Unknown names resolve to undefined (renderer skips them silently) — evidence: `frontend/app/modals/modalregistry.tsx:26`

## Zenterm mapping
- Replaced by a closed Rust `enum ModalKind { HostKeyTofu, Password, Confirm, Message, About, ... }` in zenterm-window-shell; unknown kinds are impossible at compile time. Builder and onboarding dialogs dropped.
