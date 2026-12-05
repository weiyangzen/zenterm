# emain/updater.ts
- source_path: `emain/updater.ts`
- source_hash: `307d6d2a83f271b865d7bfcf20f6aab61a787a41dd179aeec6ba8379609775c7`
- disposition: replace_redesign → chrome:zenterm-window-shell+app:zenterm-desktop
- depth: how

## What
Auto-update via `electron-updater`. The `Updater` class configures channel (settings or updater config, migrating users onto beta if they installed a beta), install-on-quit, no downgrade; tracks status (up-to-date, checking, downloading, ready, installing, error) and broadcasts it to all tab views; runs periodic checks; prompts the user to restart and install. IPC handlers expose status, channel and install. `configureAutoUpdater` is skipped in dev and guarded by a lock.

## How
- Polls every 10 minutes but only checks when the configured interval has elapsed, because timers are unreliable across sleep — evidence: `emain/updater.ts:131`
- Downgrades are disallowed — evidence: `emain/updater.ts:63`
- Status changes are pushed to every tab view's renderer — evidence: `emain/updater.ts:118`
- During install the wavesrv-exit handler is suppressed so the app does not treat the restart as a crash — evidence: `emain/updater.ts:205`
- Network-disconnected errors do not flip status to error — evidence: `emain/updater.ts:70`

## Zenterm mapping
- Out of scope for v1 core; if added, a native signed updater (code-signature + pinned key verification) in `zenterm-desktop`, with no Electron runtime and no renderer broadcast (status is a model field).
