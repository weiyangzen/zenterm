# frontend/app/waveenv/waveenv.ts
- source_path: `frontend/app/waveenv/waveenv.ts`
- source_hash: `16b16a4f41ccf521387edf786c51d5a561e6e73b65ccd5424b815d472786ee39`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
Defines `WaveEnv`, the dependency-injection contract that UI components use instead of importing global
singletons: Electron preload API, RPC client, platform predicates, global atoms, block creation,
backend service calls, context menu, connection status, WOS object atoms/hooks, typed per-key atom
factories for settings/block meta/tab meta/connection config, background presets, plus preview-only mock
hooks. Exposes `WaveEnvContext` and `useWaveEnv<T>()`. The type-level helpers (`WaveEnvSubset`,
`Subset`, `OmitNever`, `EnvContract`) let each component declare the narrow slice of the environment
it actually needs, so a mock only has to implement that slice. Production implementation is in
`waveenvimpl.ts`; the mock lives in `frontend/preview/mock`.
About 28 frontend files consume `useWaveEnv`, so this is an incremental migration away from globals.

## How
- Per-key atom factories are generic over the key, so `getSettingsKeyAtom("term:fontsize")` returns an atom typed with that key's value type (compile-time key safety) — evidence: `frontend/app/waveenv/waveenv.ts:19`
- `WaveEnvSubset` maps a component's declared needs onto the full type, recursing into complex members (rpc, electron, atoms, wos, services) and removing keys that are not part of `WaveEnv` — evidence: `frontend/app/waveenv/waveenv.ts:45`
- Mock-only fields are part of the production type but documented as throwing/null outside the preview server — evidence: `frontend/app/waveenv/waveenv.ts:82`
- Context default is null, so rendering outside a provider fails fast at first use rather than silently using globals — evidence: `frontend/app/waveenv/waveenv.ts:87`
- `useWaveEnv` is an unchecked cast to the requested subset type (trust-based narrowing, no runtime validation) — evidence: `frontend/app/waveenv/waveenv.ts:94`

## Zenterm mapping
- Maps to `zenterm-view-api` traits (`ShellHostApi`, `BlockViewFactory`, `HotCwdSnapshot`): each leaf depends on a narrow trait object instead of globals, which is also what enforces `leaf -> leaf` isolation in the crate graph.
- Narrow per-consumer environment is expressed as small Rust traits; mock implementations in tests (e.g. `CHR-004` mock `BlockViewFactory` stubs) replace the preview-server mock fields, so production types carry no mock-only members.
