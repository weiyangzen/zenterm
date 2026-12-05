# frontend/app/waveenv/ (folder)
- folder: `frontend/app/waveenv`
- depth: why
- disposition: replace_redesign → chrome:zenterm-window-shell (concept maps to `zenterm-view-api` traits)

## What
The renderer's dependency-injection layer. `waveenv.ts` defines the `WaveEnv` contract (RPC, Electron
API, atoms, WOS accessors, typed meta/settings atom factories, services, context menu, block
creation, mock hooks), the `WaveEnvSubset` narrowing type machinery and `useWaveEnv`.
`waveenvimpl.ts` builds the production environment from real singletons. `mockboundary.tsx` swaps in a
fallback when running inside the preview server. The mock implementation itself lives in the
audit-only `frontend/preview/mock/`.

## How
- Components declare a narrowed environment type listing only what they use, and read it via context — evidence: `frontend/app/app-bg.tsx:14`
- Production env is created once at the root and provided to the whole tree — evidence: `frontend/app/app.tsx:46`
- Typed per-key atom factories give compile-time checking of meta/settings keys — evidence: `frontend/app/waveenv/waveenv.ts:9`
- Mock-only members exist on the production type but throw outside the preview server — evidence: `frontend/app/waveenv/waveenvimpl.ts:54`

## Why
### Introduce DI over existing global singletons
- driver: render components in a preview/test server with mocked backends, and make each component's environmental dependencies explicit.
- alternatives: module mocking in tests (vi.mock) or keep importing globals — worse because a live preview server needs a coherent fake environment, and globals hide what a component touches.
- tradeoff: a parallel access path (env vs globals) during migration; type-level cleverness (`WaveEnvSubset`) and an unchecked cast in `useWaveEnv`.
- significance: same principle as zenterm's `zenterm-view-api` traits: leaves depend on narrow host interfaces, enabling mock `BlockViewFactory` stubs in `CHR-004` and enforcing `leaf -> leaf` isolation.
- level: V (`.kilocode/skills/waveenv/SKILL.md:12` "Documents exactly which parts of the environment a component tree actually uses"; line 14 "Enables mocking in the preview/test server")

### Narrow subsets per component instead of one big interface
- driver: "only include what you use" so mocks stay small and the dependency list doubles as documentation.
- alternatives: pass the full `WaveEnv` everywhere — worse because every mock would need to implement everything.
- tradeoff: subset types must be maintained by hand alongside code changes.
- significance: zenterm expresses this as several small traits (`ShellHostApi`, `HotCwdSnapshot`, factory traits) rather than one god-object, which also keeps the platform crate API minimal.
- level: V (`.kilocode/skills/waveenv/SKILL.md:22` "Only list the fields, methods, atoms, and keys that the component tree actually accesses")

## Zenterm mapping
- `zenterm-view-api` traits + concrete wiring in `app/zenterm-desktop`; test doubles live in test crates, so production types carry no mock fields and no preview-only boundary component is needed.
