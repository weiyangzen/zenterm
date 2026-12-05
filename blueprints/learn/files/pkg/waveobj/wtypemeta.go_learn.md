# pkg/waveobj/wtypemeta.go
- source_path: `pkg/waveobj/wtypemeta.go`
- source_hash: `1648e46896c317f845910b6a6d9270f9a912681bb7561258fdae2d840817c6e8`
- disposition: redesign_clean → plt:zenterm-core
- depth: how

## What
Declares `MetaTSType`, a typed mirror of all known meta keys (used for TypeScript generation and for `metaconsts.go` generation), the `MetaDataDecl`/`MetaPresetDecl` schema descriptors (type, default, ranges, applicable entity, "special" side-effects), and `MergeMeta`, the one function that defines how a meta patch is applied to an object's meta. `MergeMeta` is called by `wstore.UpdateObjectMeta` for every `SetMeta` RPC / UI change. Pure function, returns a fresh map.

## How
- Merge returns a copy; the stored map is never mutated in place — evidence: `pkg/waveobj/wtypemeta.go:185`
- Section clear: a truthy `<ns>:*` key in the patch deletes `<ns>` and every `<ns>:...` key BEFORE regular keys apply, enabling atomic "replace whole section" patches — evidence: `pkg/waveobj/wtypemeta.go:190`, `pkg/waveobj/wtypemeta.go:204`
- A null value in the patch deletes the key (JSON-merge-patch style) — evidence: `pkg/waveobj/wtypemeta.go:217`
- `display:*` keys are only merged when `mergeSpecial` is true, so generic UI meta updates cannot change display name/order — evidence: `pkg/waveobj/wtypemeta.go:211`
- Clear keys themselves are never persisted — evidence: `pkg/waveobj/wtypemeta.go:214`
- Pointer fields (`*bool`, `*int`, `*float64`) model tri-state "unset vs false/0" for settings that inherit from global config (e.g. `term:scrollback`, `term:transparency`, `term:durable`) — evidence: `pkg/waveobj/wtypemeta.go:122`, `pkg/waveobj/wtypemeta.go:135`
- `cmd:env`, `cmd:cwd`, `cmd:initscript*` are documented as nestable under a `[conn]` override key — evidence: `pkg/waveobj/wtypemeta.go:56`
- Decl `Entity` lists which object kinds a key applies to; `Special` names side effects on update — evidence: `pkg/waveobj/wtypemeta.go:171`, `pkg/waveobj/wtypemeta.go:172`

## Zenterm mapping
- `zenterm-core::MetaMap::merge(patch, MergeOpts { special })` must reproduce the three rules exactly (section clear first, null deletes, `display:*` gated) — this is a fixture-tested invariant for `LRN-006`.
- Typed `BlockMeta`/`TabMeta` views with `Option<T>` replace `MetaTSType`; no TS codegen (zero-JS GPUI).
- Validate known keys on write (type + range from a Rust decl table) instead of the lenient upstream behavior; reject `term:osc52` values outside the hardened policy set.
