# frontend/app/tab/tabbarenv.ts
- source_path: `frontend/app/tab/tabbarenv.ts`
- source_hash: `233cde587daaf0626e8ec3bbee2765e52e292929c877854086cf716c2b529f81`
- disposition: replace_redesign → chrome:zenterm-two-layer-tabbar
- depth: how

## What
A type-only file. `TabBarEnv` is a `WaveEnvSubset` that declares exactly which slices of the global WaveEnv the horizontal tab bar may touch: the Electron IPC calls (create, close, set-active tab, the workspace app menu, install update), the RPCs (activity, set config, set meta, update tab name, update workspace tab ids), atoms (full config, config errors, static tab id, fullscreen, zoom, reinit version, updater status), WOS, a typed settings-key accessor restricted to four keys, the context menu, mock helpers, and platform predicates. It exists so the component can be rendered against a mock env in previews and tests.

## How
- Capability narrowing: the env is an explicit subset type, so the tab bar cannot reach RPCs or IPC it does not declare — evidence: `frontend/app/tab/tabbarenv.ts:6-36`
- The settings accessor is typed to an allowlist (`app:hideaibutton`, `app:tabbar`, `tab:confirmclose`, `window:showmenubar`), which documents the tab bar's config surface — evidence: `frontend/app/tab/tabbarenv.ts:31`
- `mockSetWaveObj` is part of the contract, so the same component runs in a mock or preview harness — evidence: `frontend/app/tab/tabbarenv.ts:33`

## Zenterm mapping
- `zenterm-two-layer-tabbar` mirrors this with a narrow trait (a `TabbarHost`) exposing only the workspace-model commands and settings it needs, which allows headless golden-screenshot tests with a fake host.
