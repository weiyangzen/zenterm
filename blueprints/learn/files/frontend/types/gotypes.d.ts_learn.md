# frontend/types/gotypes.d.ts
- source_path: `frontend/types/gotypes.d.ts`
- source_hash: `50f26816f62edf24ae32ba770d065c2a7bac83f4c8332d6adc1b7bcf14fbf70a`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
Generated (by `cmd/generate/main-generatets.go`) ambient TypeScript mirror of the Go backend's wire
types: about 2.2k lines covering `waveobj` objects (WaveObj base, Client, Window, Workspace, Tab,
Block, LayoutState), `MetaType` (the open key/value metadata bag with namespaced keys such as
`term:fontsize`, `display:name`), `wconfig` settings/connection keywords/full config, `wshrpc` command
payloads and `RpcMessage` envelope (by far the largest group), `vdom`, `wps` events, telemetry and
user-input types. Each type is preceded by a comment naming its Go package and struct.
It keeps the frontend and backend in lock-step without a schema language.

## How
- Single source of truth is Go: TS is regenerated from Go structs, so any field change propagates mechanically rather than by hand — evidence: `frontend/types/gotypes.d.ts:4`
- Every object extends a common base with type, id, version and meta, the basis for the optimistic-versioned object cache — evidence: `frontend/types/gotypes.d.ts:2059`
- Metadata is a flat bag of optional namespaced keys rather than typed per-view structs, so any view can read/write any key — evidence: `frontend/types/gotypes.d.ts:1088`
- Settings repeat many of the same namespaced keys as block meta (e.g. term font size), enabling block-level override of global settings by key — evidence: `frontend/types/gotypes.d.ts:1395`
- RPC envelope multiplexes request/response/streaming/cancel through optional fields (`reqid`, `resid`, `cont`, `cancel`, `route`) — evidence: `frontend/types/gotypes.d.ts:1331`

## Zenterm mapping
- No generated TS layer: the shared types are Rust structs in `zenterm-core` (objects), `zenterm-config` (settings) and `zenterm-rpc` (envelope), used directly by the UI crates in the same binary, so cross-language drift cannot occur.
- Zenterm keeps the "per-block override of global setting" idea but with typed per-view config structs instead of an untyped meta bag; the store schema is the native two-layer workspace model (`zenterm-workspace-model`).
- Large drop surface: `vdom`, waveapp, telemetry and AI types have no counterpart (out of scope).
