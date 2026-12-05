# frontend/app/store/global-model.ts
- source_path: `frontend/app/store/global-model.ts`
- source_hash: `a52aa5449057549d573a6e46de1c04e1f4b216eb392c9f7f8528d792751087f9`
- disposition: replace_redesign → app:zenterm-desktop
- depth: how

## What
`GlobalModel` singleton: newer class-based alternative to the atom record, holding window id, builder id, platform, derived `windowDataAtom` and `workspaceAtom`, and a throttled `setIsActive` that tells Electron the user is active (for telemetry/updater heuristics). `initialize` also initializes `ClientModel` with the client id.

## How
- Lazy singleton with private constructor — evidence: `frontend/app/store/global-model.ts:26`
- Window → workspace derivation chained through WOS atoms — evidence: `frontend/app/store/global-model.ts:46`
- Activity pings throttled to one per 5 s — evidence: `frontend/app/store/global-model.ts:57`

## Zenterm mapping
- Folded into zenterm-desktop `AppState`; activity pinging dropped (no telemetry by default).
