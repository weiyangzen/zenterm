# frontend/app/store/client-model.ts
- source_path: `frontend/app/store/client-model.ts`
- source_hash: `1d8ba84cb0396e33c05f4d4abd76a931a20910a4a8dc3a6bc0b71e3b7a0ceb8f`
- disposition: replace_redesign → app:zenterm-desktop
- depth: how

## What
`ClientModel` singleton exposing `clientAtom`, the derived WOS atom for the `client:<id>` object (the per-install root object holding windows and TOS/telemetry flags). Initialized by `GlobalModel.initialize` with the client id.

## How
- Lazy singleton; atom is created on `initialize` and returns null until a client id is set — evidence: `frontend/app/store/client-model.ts:27`
- Value comes from the WOS cache, so updates arrive via `waveobj:update` — evidence: `frontend/app/store/client-model.ts:31`

## Zenterm mapping
- The client root object lives in zenterm-store; zenterm-desktop reads it once at startup. No singleton model needed.
