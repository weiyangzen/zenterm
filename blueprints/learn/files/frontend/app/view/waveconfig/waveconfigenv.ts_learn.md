# frontend/app/view/waveconfig/waveconfigenv.ts
- source_path: `frontend/app/view/waveconfig/waveconfigenv.ts`
- source_hash: `f1290e76f40446f0c1763f60002468eb16583a416411f04a32f253bd7fede4e4`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
A type-only module. It declares `WaveConfigEnv`, the narrow `WaveEnvSubset` the settings view is allowed to use: the electron config-dir and platform getters, file info/read/write RPCs, `SetMetaCommand`, the four secrets RPCs (Linux storage-backend probe, list names, get, set), a telemetry event RPC, the `fullConfigAtom` and the block meta key `file`. It has no runtime code. It is the capability manifest for the settings surface and lets tests inject a fake environment.
Risk: the subset includes generic `FileWriteCommand`, so the view can write anywhere the backend allows. Confinement to the config dir is only a convention of how the model builds paths.

## How
- The config dir comes from the electron preload, not from the backend, so the renderer itself builds absolute paths — evidence: `frontend/app/view/waveconfig/waveconfigenv.ts:8`
- Raw file write capability is part of the subset; nothing in the type limits it to the config dir — evidence: `frontend/app/view/waveconfig/waveconfigenv.ts:14`
- Secrets go through dedicated RPCs (with a Linux backend probe), never through file I/O — evidence: `frontend/app/view/waveconfig/waveconfigenv.ts:16`
- Telemetry RPC is included so secret saves can be recorded — evidence: `frontend/app/view/waveconfig/waveconfigenv.ts:20`
- The selected config section persists through the block meta key `file` — evidence: `frontend/app/view/waveconfig/waveconfigenv.ts:25`

## Zenterm mapping
- `zenterm-window-shell` gets a settings capability trait with typed operations (`load_section`, `save_section`, `list_secret_names`, `get_secret`, `set_secret`), not generic file read/write. The config path is resolved in the core and never built by the UI.
- No telemetry hook on secret operations.
