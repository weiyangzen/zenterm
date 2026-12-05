# frontend/app/store/contextmenu.test.ts
- source_path: `frontend/app/store/contextmenu.test.ts`
- source_hash: `fff942705cc4664c219abbfb5c087d30db112d391085838dc8ff3c7c82b1eef6`
- disposition: replace_redesign → app:zenterm-desktop
- depth: what

## What
Vitest tests for `ContextMenuModel` with a mocked `./global`: (1) the IPC listener is registered only when `getInstance` is first called and the instance is a singleton; (2) selecting an item runs item click, then `onSelect`, then `onClose`; (3) dismissing (null id) runs `onCancel` then `onClose(null)`. Pins lazy init and callback ordering.

## How
- Ordering asserted as item → select → close — evidence: `frontend/app/store/contextmenu.test.ts:81`
- Cancel path asserted as cancel → close(null) — evidence: `frontend/app/store/contextmenu.test.ts:130`

## Zenterm mapping
- Port the ordering contract as a zenterm-window-shell unit test on the menu callback dispatcher.
