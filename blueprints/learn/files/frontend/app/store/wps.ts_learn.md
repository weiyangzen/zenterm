# frontend/app/store/wps.ts
- source_path: `frontend/app/store/wps.ts`
- source_hash: `a6aa7dd5e6ef857637d708e52f24103a9701bc3952e5d3479e4e7cd2992680ab`
- disposition: replace_redesign → app:zenterm-desktop
- depth: how

## What
Frontend half of WaveTerm PubSub (WPS). Keeps local subscriber lists per event type (optionally scoped to an oref or window id), mirrors the union of scopes to the backend via `eventsub`/`eventunsub`, and dispatches incoming events (`handleWaveEvent`, called by the router on `eventrecv`). Also manages ref-counted RxJS subjects for blockfile streams (`getFileSubject`). Entry points: `waveEventSubscribeSingle` (returns an unsubscribe closure), `waveEventUnsubscribe`, `wpsReconnectHandler`, `setWpsRpcClient`.

## How
- Server subscription recomputed from the local set on each change: any unscoped subscriber collapses to `allscopes`, otherwise the union of scopes — evidence: `frontend/app/store/wps.ts:55`
- When the last local subscriber leaves, a fire-and-forget unsubscribe is sent — evidence: `frontend/app/store/wps.ts:51`
- Local dispatch re-filters by scope, so server over-delivery is harmless — evidence: `frontend/app/store/wps.ts:141`
- Reconnect replays subscriptions for every event type still having local subscribers — evidence: `frontend/app/store/wps.ts:40`
- File subjects are ref-counted and completed/removed at zero — evidence: `frontend/app/store/wps.ts:117`
- Preview windows never contact the backend — evidence: `frontend/app/store/wps.ts:47`
- Batch unsubscribe returns early on the first unknown entry, skipping the rest (latent bug) — evidence: `frontend/app/store/wps.ts:92`

## Zenterm mapping
- zenterm-wps provides the same scoped topic model (`*`/`**` wildcards, bounded ring buffers); in-process GPUI views subscribe through channels receiving `Arc` events — no JSON and no subscription mirroring for the desktop UI.
- Keep client-side scope re-filtering as defence in depth for `zt` subscribers.
