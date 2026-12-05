# pkg/service/windowservice
- folder: `pkg/service/windowservice`
- depth: why

## What
Single file `windowservice.go` (registered as `window`): window get/create, geometry persistence (`IsNew` clearing), workspace switch with cross-window update broadcast, and close with `fromElectron` echo suppression. Primary caller is the Electron main process.

## How
- Geometry save is a no-op when nothing changed and clears the new-window flag otherwise — evidence: `pkg/service/windowservice/windowservice.go:61`, `pkg/service/windowservice/windowservice.go:75`
- Switch broadcasts collected updates asynchronously — evidence: `pkg/service/windowservice/windowservice.go:98`
- Close passes the originator flag down to wcore — evidence: `pkg/service/windowservice/windowservice.go:111`

## Why
### Persist window geometry in the object store
- driver: restore windows to their last position/size across restarts, per window object.
- alternatives: Electron-side state file — worse because window ↔ workspace binding already lives in the DB.
- tradeoff: frequent small writes on move/resize.
- significance: zenterm persists geometry in `zenterm-store` with debounced writes.
- level: I (likely because Pos/WinSize are fields of the Window object updated here, `pkg/service/windowservice/windowservice.go:70`)

### Originator flag to break event echo loops
- driver: Electron initiates closes and also listens for close events.
- alternatives: dedupe on the receiver — worse because the receiver cannot tell its own request from another's.
- tradeoff: every caller must pass the flag correctly.
- significance: general pattern for multi-process UIs; zenterm's single process needs it only for `zt`-initiated vs GPUI-initiated actions.
- level: V (`pkg/wcore/window.go:131` "If fromElectron is true, it does not send an event to Electron.")

## Zenterm mapping
- `zenterm-window-shell` writes geometry through `zenterm-store` in-process; cross-window refresh via `zenterm-wps`; no HTTP or Electron hop (zero TCP).
