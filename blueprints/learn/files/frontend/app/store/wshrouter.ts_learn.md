# frontend/app/store/wshrouter.ts
- source_path: `frontend/app/store/wshrouter.ts`
- source_hash: `d994ea423c3580113fa2212c6eecaf91276273051e9c545f247675998ba483bd`
- disposition: replace_redesign → app:zenterm-desktop
- depth: how

## What
Frontend wsh RPC router (`WshRouter`): a leaf node in WaveTerm's route mesh mapping route ids (`tab:<id>`, `feblock:<id>`, `builder:<id>`) to in-renderer clients and forwarding everything else to one upstream client (the WS proxy). Entry points: `registerRoute`, `unregisterRoute`, `recvRpcMessage`, `reannounceRoutes`, route-id makers. Incoming frames are classified as event / command / follow-up request / response and dispatched; `eventrecv` frames go to `wps.handleWaveEvent`. State: `routeMap` (route→client) and `rpcMap` (reqid→source/dest) for response routing.

## How
- Upstream client is mandatory (constructor throws otherwise), so every unrouted frame has a destination — evidence: `frontend/app/store/wshrouter.ts:39`
- Local-first dispatch: deliver to a registered local client when the dest route matches, else forward upstream — evidence: `frontend/app/store/wshrouter.ts:58`
- Announce/unannounce frames from upstream are ignored because the renderer is a terminal node — evidence: `frontend/app/store/wshrouter.ts:87`
- Commands with reqid register reqid→(source,dest); responses route back to source and the entry is deleted unless `cont` (streaming) — evidence: `frontend/app/store/wshrouter.ts:113`
- Follow-up request frames (reqid without command, e.g. cancel) reuse the map to reach the original destination — evidence: `frontend/app/store/wshrouter.ts:103`
- Unknown reqid/resid frames are discarded with only a debug log — evidence: `frontend/app/store/wshrouter.ts:105`
- Reserved route `sys` cannot be registered; registration announces to `$control` upstream before inserting locally — evidence: `frontend/app/store/wshrouter.ts:131`
- `rpcMap` entries whose final response never arrives are never evicted (slow leak) — evidence: `frontend/app/store/wshrouter.ts:81`

## Zenterm mapping
- The in-process GPUI UI needs no router; zenterm-rpc keeps routing only on the daemon side for `zt` sessions and remote `russh` mux routes.
- Harden: bounded `rpcMap` with deadline eviction, server-assigned route ids bound to the PEERCRED-verified connection, no client-claimable route names.
