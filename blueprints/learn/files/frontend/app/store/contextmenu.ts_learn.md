# frontend/app/store/contextmenu.ts
- source_path: `frontend/app/store/contextmenu.ts`
- source_hash: `4a274cb08bc3c08922f8ae8f468b57ab165a1973672851e607ebe95c9c1a930b`
- disposition: replace_redesign → app:zenterm-desktop
- depth: how

## What
`ContextMenuModel` singleton bridging React-side menu definitions (`ContextMenuItem` with click closures) to native Electron context menus. It converts items to serializable Electron items with random ids, keeps id→item handlers, asks the main process to show the menu (keyed by workspace or builder id), and receives the clicked id back via `onContextMenuClick` to run `click`, `onSelect`, `onClose` or `onCancel`.

## How
- Closures stay in the renderer; only serializable items with random UUIDs cross IPC — evidence: `frontend/app/store/contextmenu.ts:51`
- Recursive conversion preserves submenus, visibility, enabled and checked state — evidence: `frontend/app/store/contextmenu.ts:63`
- Each show clears previous handlers so stale ids cannot fire — evidence: `frontend/app/store/contextmenu.ts:73`
- Callback ordering: item click, then onSelect, then onClose; null id runs onCancel then onClose — evidence: `frontend/app/store/contextmenu.ts:33`
- IPC listener registered lazily on first `getInstance` — evidence: `frontend/app/store/contextmenu.ts:18`

## Zenterm mapping
- zenterm-window-shell shows native OS context menus (GPUI/AppKit) with Rust closures directly — no id indirection or IPC; keep the select/cancel/close callback ordering contract.
