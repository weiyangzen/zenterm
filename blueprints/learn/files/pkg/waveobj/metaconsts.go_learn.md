# pkg/waveobj/metaconsts.go
- source_path: `pkg/waveobj/metaconsts.go`
- source_hash: `95c2437700ef28dfd66ef651af005f85ea45400e54697b9c18cf4de9ea3ee459`
- disposition: redesign_clean → plt:zenterm-core
- depth: how

## What
Generated (do-not-edit) list of string constants `MetaKey_*` for every meta key declared in `MetaTSType` (`wtypemeta.go`), ~150 keys. Gives Go code typo-safe names for keys like `view`, `controller`, `file`, `url`, `connection`, `cmd`, `cmd:cwd`, `cmd:env`, `term:fontsize`, `term:osc52`, `term:durable`, `display:name`, `tab:flagcolor`, `layout:widgetsvisible`. Namespaces by count: `cmd:` (23), `term:` (21), `ai:` (11), then tsunami/frame/waveai/vdom/editor/bg/web. Each namespace also has a `<ns>:*` "clear" key. No logic, no side effects.

## How
- File is produced by the `generatego` tool from struct json tags, so `MetaTSType` is the single source of truth for key names — evidence: `pkg/waveobj/metaconsts.go:4`, `cmd/generatego/main-generatego.go:60`
- Each namespace pairs a `<ns>:*` clear constant with its member keys (clear-then-set grammar used by `MergeMeta`) — evidence: `pkg/waveobj/metaconsts.go:40`, `pkg/waveobj/metaconsts.go:111`
- Un-namespaced shared keys (`view`, `controller`, `file`, `connection`) are used by every block kind for dispatch and resolution — evidence: `pkg/waveobj/metaconsts.go:9`, `pkg/waveobj/metaconsts.go:19`
- Security-relevant terminal keys live here (`term:osc52`, `term:allowbracketedpaste`, `term:durable`) — evidence: `pkg/waveobj/metaconsts.go:130`, `pkg/waveobj/metaconsts.go:131`
- Placeholder/legacy keys remain (e.g. `count`) because generation mirrors the struct verbatim — evidence: `pkg/waveobj/metaconsts.go:157`

## Zenterm mapping
- `zenterm-core::meta::keys` holds hand-written (or `build.rs`-generated) `const &str` for the retained subset: `view`, `controller`, `file`, `connection`, `cmd*`, `term*` (minus vdom), `display:*`, `frame:*`, `tab:*`, `layout:*`, `bg:*`; preserves exact spellings so `zt setmeta` and fixtures interoperate.
- Drop `ai:*`, `waveai:*`, `tsunami:*`, `vdom:*`, `onboarding:*`, `web:*`, `count` (`DEC-03`).
