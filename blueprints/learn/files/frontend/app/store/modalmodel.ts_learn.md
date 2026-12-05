# frontend/app/store/modalmodel.ts
- source_path: `frontend/app/store/modalmodel.ts`
- source_hash: `a2c6cc8af10b0fa071ea9f12a7de808aa79a0318593ab578452ce61adbd6f4a3`
- disposition: replace_redesign → app:zenterm-desktop
- depth: how

## What
`modalsModel` singleton: a stack of open modals (`{displayName, props}`) in a jotai atom, plus onboarding flags (new install / upgrade). API: `pushModal`, `popModal(callback)`, `hasOpenModals`, `isModalOpen`. Producers include the About menu, backend `userinput` events, and UI actions; `ModalsRenderer` resolves `displayName` through the modal registry.

## How
- Stack semantics: push appends, pop removes the top and runs an optional callback — evidence: `frontend/app/store/modalmodel.ts:23`
- Modals are referenced by registry name plus props, decoupling producers from components — evidence: `frontend/app/store/modalmodel.ts:18`
- Immutable array replacement on each change so subscribers re-render — evidence: `frontend/app/store/modalmodel.ts:20`

## Zenterm mapping
- zenterm-window-shell keeps a typed modal stack (`enum ModalKind`) rendered as native GPUI dialogs; Escape pops the top (see keymodel). Backend prompts (host-key TOFU, passwords) are queued, never stacked silently behind each other.
