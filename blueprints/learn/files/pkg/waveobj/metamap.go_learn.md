# pkg/waveobj/metamap.go
- source_path: `pkg/waveobj/metamap.go`
- source_hash: `d509fdb90c36ac4014ffaccf3fdf4c494a7b822c8b9233318290abbec80bfb2f`
- disposition: redesign_clean → plt:zenterm-core
- depth: how

## What
Defines `MetaMapType`, the free-form `map[string]any` attached to every wave object (`Meta` field), plus typed lenient getters (string, bool, int, float, map, array, string list/map). Also defines a per-process random "delete sentinel" string and the `[connName]` connection-override sub-map lookup used for per-connection `cmd:env`/`cmd:cwd`/init-script overrides. Consumers: block controllers (shell env/cwd), wcore, config merge. Pure functions, no side effects. Risk: everything is untyped JSON, so wrong-typed values silently fall back to defaults.

## How
- Getters are lenient: wrong type or missing key returns the caller-supplied default, never an error — evidence: `pkg/waveobj/metamap.go:12`, `pkg/waveobj/metamap.go:75`
- Integers are read only from `float64` (JSON number decoding), truncated to int — evidence: `pkg/waveobj/metamap.go:86`
- Connection-scoped overrides live under a key spelled `[<connection>]` whose value is itself a meta map — evidence: `pkg/waveobj/metamap.go:27`
- Delete sentinel is a fresh UUID per process, used so a null in an override map can mean "unset this inherited env var" when maps are layered — evidence: `pkg/waveobj/metamap.go:10`, `pkg/waveobj/metamap.go:63`
- String-list getters drop non-string elements silently rather than rejecting the list — evidence: `pkg/waveobj/metamap.go:47`, `pkg/waveobj/metamap.go:126`

## Zenterm mapping
- `zenterm-core::MetaMap` keeps the open `BTreeMap<String, serde_json::Value>` shape (needed for forward-compatible keys and `zt setmeta`), with typed accessors; known keys get typed views (see `wtypemeta.go`).
- Replace the random-UUID delete sentinel with an explicit enum (`EnvValue::Set(String) | Unset`) during env layering.
- Keep `[conn]` override semantics for `cmd:env`/`cmd:cwd`/init scripts, but validate connection names before using them as keys.
