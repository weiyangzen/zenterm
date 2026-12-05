# emain/preload.ts
- source_path: `emain/preload.ts`
- source_hash: `02606ccb616da3e0c855bf70c47291fc91da43e2f8f0496b44121f5a73bbac18`
- disposition: replace_redesign → chrome:zenterm-window-shell+app:zenterm-desktop
- depth: how

## What
Preload script for Wave's own renderer (tab views and builder windows). Uses `contextBridge.exposeInMainWorld("api", ...)` to give the page about 65 functions backed by ipcRenderer: synchronous getters (auth key, platform, dirs, env vars, cursor point, zoom), commands (open external URL, new window, workspace/tab create/switch/close, context menus, download, quicklook, native paste, screenshot, save file, updater), and event subscriptions (wave-init, fullscreen, zoom, updater status, reinjected keys). Also relays webview new-window requests and answers blockId -> webContentsId lookups.

## How
- Isolation boundary: only a fixed object of wrapper functions is exposed, not `ipcRenderer` itself — evidence: `emain/preload.ts:7`
- Many calls are synchronous (`sendSync`), blocking the renderer until main replies (auth key, env, dirs) — evidence: `emain/preload.ts:8`
- Broad capability surface: `getEnv` returns any main-process environment variable to the page, and `openExternal` only checks the argument is a string — evidence: `emain/preload.ts:34`
- File path access for drag-drop uses `webUtils.getPathForFile` — evidence: `emain/preload.ts:73`
- Block-id lookup builds a CSS selector by string concatenation — evidence: `emain/preload.ts:85`

## Zenterm mapping
- Removed: there is no preload, no contextBridge and no ipc bridge because there is no JS renderer. UI actions are direct Rust method calls in `zenterm-desktop`; URL opening goes through the `zenterm-vt` scheme allowlist; environment access is never exposed to content.
