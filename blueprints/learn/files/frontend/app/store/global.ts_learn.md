# frontend/app/store/global.ts
- source_path: `frontend/app/store/global.ts`
- source_hash: `e46dcebb1453b029cdd55a9bca672b758632c302fa6717bb6e2553941e60be7f`
- disposition: replace_redesign → app:zenterm-desktop
- depth: why

## What
The renderer's central facade ("global store"). Re-exports the jotai `globalStore`, `atoms`, and `WOS`, and provides: init (`initGlobal`, `initGlobalWaveEventSubs` wiring `waveobj:update`, `config`, `waveai:modeconfig`, window-scoped `userinput` → `UserInputModal`, `blockfile`, badges); memoized per-oref/per-block derived atoms (`getBlockMetaKeyAtom`, `getOverrideConfigAtom` layered block→connection→settings, `getSettingsKeyAtom`, `getSettingsPrefixAtom`, `getBlockTermDurableAtom`); block lifecycle helpers that create a backend block then mutate the layout tree (`createBlock`, split horizontal/vertical, `replaceBlock`); blockfile HTTP fetch (`fetchWaveFile`); focus helpers (`refocusNode`, `getFocusedBlockId`); connection status atoms (`getConnStatusAtom`, `loadConnStatus`, `subscribeToConnEvents`); Electron API accessor `getApi`; `openLink`; telemetry `recordTEvent`. Almost every view imports it, so it is the de facto dependency hub of the frontend.

## How
- Memoized derived atoms per oref in a two-level cache (oref → name → atom), so components share atom identity and avoid recomputation — evidence: `frontend/app/store/global.ts:272`
- Layered config resolution: block meta overrides connection config, which overrides global settings; null falls through — evidence: `frontend/app/store/global.ts:179`
- Prefix-settings atom returns the previous object when deep-equal, preventing re-render storms on unrelated config changes — evidence: `frontend/app/store/global.ts:254`
- Block creation is "backend first, layout second": `ObjectService.CreateBlock` with a default 25x80 termsize, then a layout tree action with `focused:true` — evidence: `frontend/app/store/global.ts:405`
- `replaceBlock` inserts the new block then deletes the old one after a 300 ms delay to avoid a visual gap — evidence: `frontend/app/store/global.ts:424`
- User-input prompts (SSH password/host-key etc.) are subscribed scoped to this window id and pushed as modals — evidence: `frontend/app/store/global.ts:77`
- Conn status atoms are created lazily with defaults (local = connected) and replaced copy-on-write in a map atom — evidence: `frontend/app/store/global.ts:642`
- Refocus prefers the view model's `giveFocus`, falling back to a hidden per-block dummy input — evidence: `frontend/app/store/global.ts:582`
- `openLink` either opens a `web` block or hands the URI to the OS via Electron with no scheme allowlist here — evidence: `frontend/app/store/global.ts:530`

## Why
### One global facade module instead of injected services
- driver: hundreds of React components need cheap synchronous access to objects, settings and actions without prop drilling.
- alternatives: React context / dependency injection per subtree — worse because jotai atoms are already global and contexts would force re-render boundaries and boilerplate across every view.
- tradeoff: convenience and speed of feature work versus a hub module with a wide import fan-in, hidden singletons (`getApi`, `TabRpcClient`), and hard-to-test code (later mitigated by the `WaveEnv` injection seen in services/badge/tab-model).
- significance: in zenterm the equivalent is an explicit `AppState`/`ShellHostApi` handle passed to GPUI views; replicating a global hub would break the `leaf ↛ leaf` crate isolation.
- level: I (likely because the later `WaveEnv`/`WaveEnvSubset` parameters bolted onto sibling modules show the global coupling became a testing pain point)

### Derived per-key atoms with memo caches
- driver: block headers, terms and widgets each read one meta/setting key; subscribing to the whole object would re-render everything on any change.
- alternatives: selectors recomputed on every render — worse because identity changes would defeat React memoization.
- tradeoff: caches are never evicted, trading memory growth for render stability.
- significance: the principle "subscribe to the narrowest key" maps to GPUI `observe` on fine-grained models; keyed caches without eviction must not be copied.
- level: V (`frontend/app/store/global.ts:249` comment explains the stable closured key for deep-compare reuse)

### Block → connection → global settings layering
- driver: users want per-host defaults (e.g. durable sessions, fonts) overridable per block.
- alternatives: flat global settings — worse because remote hosts often need different terminal behavior.
- tradeoff: three lookups per key and a fake `conn:` oref namespace in the cache.
- significance: zenterm-config must keep the same precedence so migrated configs behave identically; durability eligibility must match the backend rule exactly.
- level: V (`frontend/app/store/global.ts:281` "should be kept up to date with IsBlockTermDurable in pkg/jobcontroller/jobcontroller.go"; `frontend/app/store/global.ts:315` "blockmeta → connection → global")

### Backend-first block creation, then layout mutation
- driver: the block id must exist in the object store before the layout tree can reference it.
- alternatives: optimistic layout insert with a temp id — worse because reconciling temp ids with the server would complicate every layout action.
- tradeoff: a network round-trip before the pane appears and a guessed default 25x80 termsize.
- significance: in-process zenterm can create the block and layout node atomically in one transaction, removing both the latency and the orphan-block cleanup path.
- level: I (likely because `LayoutTree*Action`s take a concrete `blockId` and the backend owns id allocation)

## Zenterm mapping
- Split across crates: workspace/tab/block objects in zenterm-workspace-model, layout + focus in zenterm-layout, config precedence in zenterm-config, conn status from zenterm-conn, all composed by zenterm-desktop and handed to views via zenterm-view-api `ShellHostApi`.
- `userinput` prompts become native GPUI dialogs with `SecretString` answers; `openLink` goes through the OSC 8 allowlist (`https`/`http`/`mailto`, `file` needs confirm).
- Durable-session eligibility rule (term+shell, has job, non-local/WSL, then layered config defaulting to true) is preserved in zenterm-durable-job.
