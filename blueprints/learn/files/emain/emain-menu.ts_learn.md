# emain/emain-menu.ts
- source_path: `emain/emain-menu.ts`
- source_hash: `1d4725cdbae3706afde3e1291eba62316067103d83a8b6d55ce26ecb2fd35524`
- disposition: replace_redesign → chrome:zenterm-window-shell+app:zenterm-desktop
- depth: how

## What
Builds the native application menu (app, file, edit, view, workspace, window) and handles renderer-requested context menus and workspace/builder app menus. The workspace menu lists workspaces from wavesrv with Cmd+1..9-style switch accelerators; the edit menu's paste accelerator follows the `app:ctrlvpaste` setting; the view menu has reload, devtools, zoom and fullscreen. Context menus are built from a renderer-supplied definition and clicks are sent back by id over IPC. Subscribes to `workspace:update` to rebuild the menu.

## How
- Menu rebuilt from backend data whenever workspaces change, via an event subscription — evidence: `emain/emain-menu.ts:402`
- Workspace switching accelerators are assigned only to the first 9 entries — evidence: `emain/emain-menu.ts:57`
- Paste accelerator is platform- and setting-dependent so Ctrl+V can reach the terminal on Linux — evidence: `emain/emain-menu.ts:83`
- Renderer-defined context menus: items are converted to native menu items whose click sends the item id back; dismissal sends null — evidence: `emain/emain-menu.ts:435`
- Windows skips the application menu entirely (accelerators handled in before-input) — evidence: `emain/emain-menu.ts:392`

## Zenterm mapping
- `zenterm-window-shell` builds native OS menus via GPUI from typed actions (workspace L1 switch Cmd+1..9, new terminal tab, worktree tab, split, magnify), rebuilt on workspace-model change; context menus are native GPUI menus bound to Rust actions, with a single keymap ensuring zero shortcut collisions with terminal Ctrl keys.
