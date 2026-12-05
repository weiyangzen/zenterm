# emain/emain-ipc.ts
- source_path: `emain/emain-ipc.ts`
- source_hash: `fc48ae6c999f63c6d900f16e2bb47a64e555c1f85074dd7928646d5af59a84e8`
- disposition: replace_redesign → chrome:zenterm-window-shell+app:zenterm-desktop
- depth: how

## What
`initIpcHandlers` registers the bulk of main-process `ipcMain` handlers that back the preload `api`: open-external, webview image context menu and mouse navigation, download (via wavesrv stream-file URL), cursor point, screenshot capture, env lookup, about details, zoom, webview focus and global webview key forwarding, keyboard chord mode, window-controls overlay, quicklook, clear webview storage, open native path, window init status, frontend log, telemetry counters, native paste, builder windows, new window, refresh, and save-text-file.

## How
- Handlers trust the payload: `open-external` passes any string URL to `shell.openExternal` without a scheme check — evidence: `emain/emain-ipc.ts:196`
- No sender validation: handlers act on `event.sender` without checking the sending frame's origin, so any frame with the preload API can invoke them — evidence: `emain/emain-ipc.ts:279`
- Download is implemented by pointing the renderer at the wavesrv localhost stream-file URL with the path as a query parameter — evidence: `emain/emain-ipc.ts:250`
- Screenshot and cursor point resolve the tab view from the sender's webContents id — evidence: `emain/emain-ipc.ts:270`
- Native paste delegates to the sender webContents' paste, so it flows into the DOM paste event (and TermWrap's handler) — evidence: `emain/emain-ipc.ts:458`
- `clear-webview-storage` accepts an arbitrary webContents id from the renderer — evidence: `emain/emain-ipc.ts:385`

## Zenterm mapping
- Removed: no ipc layer. Each capability becomes a typed Rust call inside `zenterm-desktop`/`zenterm-window-shell` (open URL after allowlist, save file via native dialog, screenshot via GPUI), with no string-keyed message channels, no renderer-supplied ids, and no env exposure.
