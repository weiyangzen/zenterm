# frontend/types/waveevent.d.ts
- source_path: `frontend/types/waveevent.d.ts`
- source_hash: `85b077d0918c5cf0ae3bd0f965418035ce64abb8c65c2decd381c14ce517a032`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
Generated ambient types for WPS (pub/sub) events: `WaveEventName` (18 event names such as
`blockclose`, `connchange`, `waveobj:update`, `blockfile`, `config`, `route:up/down`, `badge`,
`block:jobstatus`) and `WaveEvent`, an envelope (event, scopes, sender, persist, data) intersected with
a discriminated union pairing each event name with its payload type from `gotypes.d.ts`.
Consumers narrow on `event` to get a correctly typed `data`.

## How
- Generated from Go by the same generator as gotypes, keeping event names and payloads in sync with `pkg/wps` — evidence: `frontend/types/waveevent.d.ts:4`
- Discriminated union on the event name gives payload type narrowing at subscription sites — evidence: `frontend/types/waveevent.d.ts:36`
- Envelope supports scoping (event delivered only to subscribers of given orefs) and `persist` (server retains the last N events for late subscribers) — evidence: `frontend/types/waveevent.d.ts:32`

## Zenterm mapping
- `zenterm-wps` defines events as a Rust enum with payload variants (exhaustive `match` instead of string narrowing); scopes/persist semantics are kept for the hot-CWD bus (`zenterm-cwd`) and object updates.
- Dropped events: `builderstatus`, `builderoutput`, `waveapp:*`, `tsunami:*`, `waveai:*`; `sysinfo` survives only as an optional `zenterm-side-widgets` feed. Persist is capped upstream at 4096 (`pkg/wps/wps.go:18`); zenterm keeps a bounded replay too.
