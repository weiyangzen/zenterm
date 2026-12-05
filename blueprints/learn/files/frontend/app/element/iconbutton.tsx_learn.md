# frontend/app/element/iconbutton.tsx
- source_path: `frontend/app/element/iconbutton.tsx`
- source_hash: `d273d873f13b03ec9151a75d225a4be0f468ccd3d55b77fa6ff7e7fb32053dec`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
`IconButton` and `ToggleIconButton`, driven by declarative `IconButtonDecl`/`ToggleIconButtonDecl` objects (icon name or element, title, color, spin, disabled, no-action, click/long-click). `IconButton` wires click and optional long-press through `useLongClick`; `ToggleIconButton` binds its active state to a jotai atom (provided or local) and appends "(Active)" to its title. These are the building blocks of block header end-icons and view toolbars.

## How
- Declarative button spec lets views describe header buttons as data — evidence: `frontend/app/element/iconbutton.tsx:11`
- Click and long-press handled by native listeners from `useLongClick` (no React onClick) — evidence: `frontend/app/element/iconbutton.tsx:16`
- Title doubles as ARIA label — evidence: `frontend/app/element/iconbutton.tsx:30`
- Toggle state lives in an atom so external code can observe/drive it — evidence: `frontend/app/element/iconbutton.tsx:44`
- String icons resolve to Font Awesome classes with optional spin — evidence: `frontend/app/element/iconbutton.tsx:34`

## Zenterm mapping
- zenterm-view-api `HeaderButton { icon, tooltip, action, toggled: Option<bool>, disabled }` rendered by zenterm-window-shell; icons from a bundled vector atlas (lazy-loaded) instead of an icon font; tooltip = accessibility label.
