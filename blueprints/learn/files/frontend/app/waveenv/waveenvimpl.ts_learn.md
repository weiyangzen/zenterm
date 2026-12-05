# frontend/app/waveenv/waveenvimpl.ts
- source_path: `frontend/app/waveenv/waveenvimpl.ts`
- source_hash: `6368a652269020b55fae118121f49d78449432a168ffc387a5dd60e232d2a633`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
Production factory `makeWaveEnvImpl()` that fills the `WaveEnv` contract with the real singletons:
the Electron preload `window.api`, `RpcApi`, global atoms and atom factories from `store/global`,
`createBlock`, all backend service stubs, WOS cache accessors, platform helpers and the context-menu
model. Mock hooks are stubbed (`mockSetWaveObj` throws, `mockModels` is an empty map). Created once
per renderer in `App` (held in a ref) and provided through `WaveEnvContext`.

## How
- Pure adapter: every member delegates to an existing global module; no new state is introduced, so behaviour is identical whether code uses the env or the globals — evidence: `frontend/app/waveenv/waveenvimpl.ts:23`
- Electron bridge is obtained from the preload-injected `window.api` global — evidence: `frontend/app/waveenv/waveenvimpl.ts:26`
- Context menu is wrapped in a closure over the singleton model so components never import it directly — evidence: `frontend/app/waveenv/waveenvimpl.ts:37`
- Mock-only operations fail loudly in production instead of silently no-op'ing — evidence: `frontend/app/waveenv/waveenvimpl.ts:54`
- Single instance per app: constructed once and memoised in a ref by the root component — evidence: `frontend/app/app.tsx:46`

## Zenterm mapping
- Equivalent wiring happens once in `app/zenterm-desktop` (master composition), which constructs the concrete `ShellHostApi` / view factories and hands them to the chrome, term and files leaves; leaves never construct their own host.
- No preload bridge: host services are in-process Rust objects, removing the renderer-to-main IPC trust boundary that `window.api` represents.
