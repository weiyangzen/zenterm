# emain/emain-activity.ts
- source_path: `emain/emain-activity.ts`
- source_hash: `dc9b2c4d004fdc1e7f48eab17b6735a1d44a0a91d2d614be2b1d8d0cb508117f`
- disposition: replace_redesign → chrome:zenterm-window-shell+app:zenterm-desktop
- depth: how

## What
Module-level state flags for the main process: user activity (`wasActive`, `wasInFg`), lifecycle phases (`globalIsQuitting`, `globalIsStarting`, `globalIsRelaunching`), quit control (`forceQuit`, `userConfirmedQuit`), and telemetry counters for terminal commands (total, remote, WSL, durable) with get-and-clear accessors.

## How
- Lifecycle flags gate behaviour elsewhere: e.g. relaunch suppresses the quit-on-last-window rule and force-quit skips confirmation — evidence: `emain/emain-activity.ts:9`
- Counters use get-and-clear so each telemetry interval reports deltas — evidence: `emain/emain-activity.ts:73`
- Plain mutable module globals with setters; no synchronization needed in the single-threaded main process — evidence: `emain/emain-activity.ts:5`

## Zenterm mapping
- Lifecycle becomes an explicit `AppPhase` enum in `zenterm-desktop` (Starting, Running, Relaunching, Quitting{confirmed, forced}). Usage telemetry counters are dropped (no telemetry by default).
