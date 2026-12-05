# frontend/app/tab/workspaceeditor.tsx
- source_path: `frontend/app/tab/workspaceeditor.tsx`
- source_hash: `74243b35ed5c8614cad57c6c96bdcfaf04d2c67fb5026032ba471a9b64f3b8b8`
- disposition: replace_redesign → chrome:zenterm-two-layer-tabbar
- depth: how

## What
The inline editor shown inside an expanded `WorkspaceSwitcher` row. It has a name input (error style when empty, auto-focus and select-all when it becomes the edited row), a `ColorSelector` grid of circles, an `IconSelector` grid of font-awesome icons, and a red "Delete workspace" button. It loads the palette and icon list from the backend (`WorkspaceService.GetColors`, `GetIcons`) on mount. Every change is reported through callbacks, and the parent persists them.

## How
- The palette and icon set are backend-owned allowlists fetched at mount, so the UI can only choose server-blessed values — evidence: `frontend/app/tab/workspaceeditor.tsx:88-95`
- Focus is handed over when the row becomes the editing target: the input is focused and its text selected when `focusInput` flips true — evidence: `frontend/app/tab/workspaceeditor.tsx:97-102`
- An empty name is shown as an error state, and the parent refuses to persist empty names — evidence: `frontend/app/tab/workspaceeditor.tsx:108`
- Delete is a single unconfirmed button here, and confirmation is left to the Electron `deleteWorkspace` handler — evidence: `frontend/app/tab/workspaceeditor.tsx:116-119`
- The editor has no notion of a folder or root path. Only name, color and icon are editable — evidence: `frontend/app/tab/workspaceeditor.tsx:63-72`

## Zenterm mapping
- `zenterm-two-layer-tabbar` replaces this with inline rename on the Layer-1 tab plus a compact accent picker using the curated OKLCH palette (Sage, Cobalt, Amber, Orchid, Teal, Coral).
- `zenterm-workspace-model` adds the missing bound folder (canonical path identity), which feeds hot-CWD level 4. Close or delete is guarded (last-workspace quit guard).
