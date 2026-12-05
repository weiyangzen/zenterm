# emain/emain-builder.ts
- source_path: `emain/emain-builder.ts`
- source_hash: `56f407254d51b7653870485d582cd7669e8bb39dde8464082178c6b26e60be69`
- disposition: replace_redesign → chrome:zenterm-window-shell+app:zenterm-desktop
- depth: how

## What
Creates and tracks "builder" windows (Wave's app-builder/Tsunami editing UI): a `BrowserWindow` with a random builder id, loading the same frontend with the preload and `webviewTag` enabled, optionally bound to an app id stored as runtime info in wavesrv. Keeps a list of builder windows, closes devtools of the window and its guests on close, and removes entries on `closed`.

## How
- Builder identity is a fresh UUID; app binding is persisted as runtime info keyed `builder:<id>` — evidence: `emain/emain-builder.ts:44`
- Same renderer stack as tabs: preload plus `webviewTag: true`, frontend loaded from file (or dev server) — evidence: `emain/emain-builder.ts:67`
- Window bounds reuse the main-window calculation from settings — evidence: `emain/emain-builder.ts:51`
- Registry is a plain array with lookup by builder id or webContents id; removal on `closed` — evidence: `emain/emain-builder.ts:117`

## Zenterm mapping
- Dropped: zenterm has no app-builder or embedded web apps. Secondary windows, if any, are ordinary GPUI windows owned by `zenterm-window-shell`.
