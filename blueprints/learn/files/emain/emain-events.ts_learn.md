# emain/emain-events.ts
- source_path: `emain/emain-events.ts`
- source_hash: `4452c3c1078991c004a381f75e1031e616f2299db8ee320ace91acc28efff8f4`
- disposition: replace_redesign → chrome:zenterm-window-shell+app:zenterm-desktop
- depth: how

## What
A typed wrapper over Node's EventEmitter providing a process-global `globalEvents` bus in the main process. Currently defines one event, `windows-updated`, emitted when windows open, close, focus or blur (consumed e.g. by dock/taskbar menus).

## How
- Type-safe event map: emit/on/once/off are constrained to keys of a `GlobalEvents` interface, so listeners and emitters agree on payloads at compile time — evidence: `emain/emain-events.ts:11`
- Single event documents its trigger contract (any window opened/closed) — evidence: `emain/emain-events.ts:7`

## Zenterm mapping
- Replaced by typed GPUI entity events / a Rust enum on the app model in `zenterm-desktop` (e.g. `WindowsChanged`), checked exhaustively by the compiler.
