# frontend/wave.ts
- source_path: `frontend/wave.ts`
- source_hash: `68fb5fc0c1cfe3a43fb05d1dc461fb48fd3b42f28c8aead7411726625e7d2ea2`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
Renderer entry point loaded by every Electron tab/builder WebContents. It runs a two-phase bootstrap:
`initBare` on DOMContentLoaded (hide body, register preload callbacks, set key platform, load fonts,
apply zoom, report "ready" once fonts settle) and then `initWave` when the Electron main process pushes
`WaveInitOpts` (tab/client/window ids). `initWave` initialises the global jotai store, opens the wshrpc
WebSocket route for the tab, preloads client/window/tab/workspace/layout objects into the WOS cache,
registers global keybindings, loads Monaco, fetches full config + AI mode config, and finally mounts the
React `App` and reports "wave-ready". A parallel `initBuilder` path mounts the Tsunami `BuilderApp`.
Side effects: many debugging handles are exported on `window` (WOS, globalStore, RpcApi, modalsModel).
Risks: serial awaits on the critical path (Monaco load, two config RPCs) before first paint; errors in
object preload are logged but rendering continues with a possibly empty cache.

## How
- Two-phase handshake with the main process: the page reports "ready" only after `document.fonts.ready`, so main can show the window without a font-swap flash — evidence: `frontend/wave.ts:72`
- Body is kept hidden/transparent until init completes and is always unhidden in a `finally`, so a failed init still shows UI instead of a blank window — evidence: `frontend/wave.ts:91`
- Re-init (tab view reused from the pre-warmed WebContents cache) reloads WOS objects instead of remounting React, and bumps a `reinitVersion` atom to make components refresh — evidence: `frontend/wave.ts:118`
- A temporary `nohover` body class suppresses stale hover flicker for ~100 ms after re-activation — evidence: `frontend/wave.ts:103`
- Required objects are loaded in parallel via `Promise.all` and pinned in the cache (`loadAndPinWaveObject`) so they are never evicted — evidence: `frontend/wave.ts:174`
- Workspace object updates arrive via a WPS subscription rather than polling — evidence: `frontend/wave.ts:184`
- Monaco is loaded on the critical path before first render, and full config is fetched over RPC after that, i.e. editor cost is paid by every terminal tab — evidence: `frontend/wave.ts:193`
- First-render completion is signalled through a promise resolved by the `App` component, after which "wave-ready" is sent so main can swap the view in — evidence: `frontend/wave.ts:208`

## Zenterm mapping
- `zenterm-desktop` (app/) + `zenterm-window-shell` replace the whole DOMContentLoaded / IPC init handshake with one native binary: no WebContents, no preload, no WebSocket route; state is read in-process from `zenterm-store`.
- Cold start target `<= 100 ms` to usable prompt: the PTY is spawned on the first frame and workspace restore runs in the background, inverting Wave's order (Wave loads Monaco + config before painting anything).
- No editor runtime is loaded at startup (Monaco dropped; native quick-edit in `zenterm-file-preview` is lazy); fonts/theme atlas are loaded lazily per `ARCHITECTURE_SPEC.md` section 3.
- No global debug handles: there is no script surface to expose, which removes the `window.*` RPC/store introspection attack surface entirely.
