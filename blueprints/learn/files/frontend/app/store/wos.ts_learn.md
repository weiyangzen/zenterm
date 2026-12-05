# frontend/app/store/wos.ts
- source_path: `frontend/app/store/wos.ts`
- source_hash: `efc37162a34bc8b7bea0f7760d902bf2eb7590d88d497550032bc02df9cffd6e`
- disposition: replace_redesign → app:zenterm-desktop
- depth: how

## What
WaveObjectStore client: a renderer-side cache of backend objects (client, window, workspace, tab, block, layout) keyed by oref `otype:oid`, exposed as jotai atoms. Entry points: `getWaveObjectAtom`, `useWaveObjectValue`, `loadAndPinWaveObject`, `reloadWaveObject`, `updateWaveObject(s)`, `getObjectValue`/`setObjectValue`, `wpsSubscribeToObject`, and `callBackendService` (HTTP POST to `/wave/service`, carrying the UI context). Data flow: first access triggers `object.GetObject`; later freshness comes from `waveobj:update` events and from `updates` piggybacked on service responses.

## How
- Lazy fetch on first access; the entry starts `loading:true` with a pending promise — evidence: `frontend/app/store/wos.ts:164`
- Stale-fetch guard: a resolved fetch is ignored if a newer pending promise replaced it; type/id mismatches throw — evidence: `frontend/app/store/wos.ts:174`
- Monotonic versions: an update is applied only if its version is greater than the cached one; delete sets null — evidence: `frontend/app/store/wos.ts:272`
- Invalid objects (missing otype/oid/version) are rejected — evidence: `frontend/app/store/wos.ts:41`
- Derived atoms (value/loading/isnull) are memoized per oref so React subscribers share identity — evidence: `frontend/app/store/wos.ts:213`
- Service calls attach the window/tab `uicontext` and fold piggybacked `updates` into the cache before resolving — evidence: `frontend/app/store/wos.ts:136`
- Optimistic local set with optional fire-and-forget push to the server — evidence: `frontend/app/store/wos.ts:311`
- Caches are never evicted (grow with every oref ever touched) — evidence: `frontend/app/store/wos.ts:149`

## Zenterm mapping
- zenterm-workspace-model / zenterm-store own objects in-process; GPUI entities observe them directly, so there is no HTTP fetch, no oref string parsing on the hot path, and no JSON.
- Keep the monotonic-version rule for any replicated state (e.g. `zt` mutations racing UI edits) and add eviction tied to object deletion.
