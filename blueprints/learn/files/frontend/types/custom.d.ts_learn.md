# frontend/types/custom.d.ts
- source_path: `frontend/types/custom.d.ts`
- source_hash: `33b1d79338456df39c26fe8d554f76bbd7b2f6f18b73cd68411235e400c410a7`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
Hand-written ambient (global) TypeScript types for the renderer, complementing the generated
`gotypes.d.ts`. Key contracts: `GlobalAtomsType` (the shape of the global jotai store), init options
(`GlobalInitOptions`, `WaveInitOpts`, `BuilderInitOpts`), `ElectronApi` (the full preload IPC surface,
each method annotated with its IPC channel name), context-menu items, `KeyPressDecl` (used by
keyutil), block header element unions (icon/text/input/connection/menu buttons), `ViewModel` (the
per-block view plug-in interface: view type, header atoms, view component, focus, key handler,
dispose), suggestion request/response types, time-series meta, error/AI message shapes.
No runtime code; it is the de facto architecture document of the renderer.

## How
- Declared in `declare global` so every module sees these names without imports (ambient global namespace, with occasional type-only imports for jotai/rxjs/floating-ui) — evidence: `frontend/types/custom.d.ts:9`
- Global atoms carry inline comments stating how each is driven (derived from WOS, updated via WebSocket), documenting the reactive data flow — evidence: `frontend/types/custom.d.ts:16`
- Preload API lists every IPC call with its channel name in a trailing comment, including `getAuthKey` which hands the local-server auth key to renderer JS — evidence: `frontend/types/custom.d.ts:80`
- `ViewModel` is the extension point: blocks are polymorphic over a view type that supplies header atoms, a React component, `giveFocus`, `keyDownHandler` and `dispose` — evidence: `frontend/types/custom.d.ts:305`
- View models are constructed through a class type taking init options (including the `WaveEnv`), i.e. constructor injection — evidence: `frontend/types/custom.d.ts:303`
- `KeyPressDecl` mirrors the six logical modifiers used by keyutil's binding parser — evidence: `frontend/types/custom.d.ts:164`

## Zenterm mapping
- `ViewModel` becomes the `BlockViewFactory` + view trait in `zenterm-view-api` (header descriptor, focus, key context, drop = dispose); term and files leaves implement it, `zenterm-window-shell` mounts them.
- `ElectronApi` disappears: there is no preload/IPC trust boundary and no auth key in a script context; host operations are Rust calls, local IPC to `zenterm-srv` is `0600` UDS with peer-UID checks.
- Global atom store is replaced by typed GPUI entities/models owned by the master composition; header element unions become a typed Rust enum rendered by the chrome leaf.
