# pkg/ijson/ijson.go
- source_path: `pkg/ijson/ijson.go`
- source_hash: `bac02943e54f45ff851755f6d66143b6efefda2a8abc79211996f37c8fe07a6c`
- disposition: harden_port → plt:zenterm-rpc
- depth: how

## What
"Incremental JSON": a newline-delimited log of path commands (`set`, `del`, `append`) applied to a generic JSON value (maps, slices, float64, string, bool, nil). Provides path parsing/formatting (`ParseSimplePath`, `FormatPath` as `$.a[0]`), `GetPath`, `SetPath` with options (Force, Remove, CombineFn, Budget), combine functions (array append, set-unless, min, max, inc), `ApplyCommand(s)`, `CompactIJson` (replay log → single root `set`), `ParseIJson`, and `ValidateAndMarshalCommand`.
Used by filestore for ijson block files (append a command, periodically compact) and by `wshrpctypes_file.go` for the append-ijson RPC payload.
Risks: allocation budget is optional (0 = unlimited) and per-command, path length/recursion depth is unbounded, and JSON-decoded integer path elements arrive as float64.

## How
- Path elements are only `string` (map key) or `int` (array index); anything else is a typed PathError; validation runs before a command is persisted — evidence: `pkg/ijson/ijson.go:560`, `pkg/ijson/ijson.go:580`
- Allocation budget: each new map entry costs 1, growing an array to index i costs the added slots, append costs 1; budget 0 means unlimited and an exhausted budget is flipped to -1 so the next allocation fails — evidence: `pkg/ijson/ijson.go:218`, `pkg/ijson/ijson.go:242`, `pkg/ijson/ijson.go:400`
- Budget is checked before `make([]any, i+1)`, which is the only defense against a sparse huge index (e.g. index 10^9) allocating gigabytes; with budget 0 there is no defense — evidence: `pkg/ijson/ijson.go:400`, `pkg/ijson/ijson.go:403`
- `ApplyCommands` and `CompactIJson` pass the same budget to every command rather than a shared remaining budget, so the cap is per command, not per file — evidence: `pkg/ijson/ijson.go:620`, `pkg/ijson/ijson.go:645`
- Remove prunes upward: deleting the last key/element collapses empty containers to nil, keeping compacted output minimal — evidence: `pkg/ijson/ijson.go:367`, `pkg/ijson/ijson.go:383`
- Force mode clobbers type-mismatched intermediates instead of erroring (e.g. scalar replaced by map) — evidence: `pkg/ijson/ijson.go:342`, `pkg/ijson/ijson.go:361`
- Recursion depth equals path length with no limit; negative indices rejected — evidence: `pkg/ijson/ijson.go:382`, `pkg/ijson/ijson.go:393`
- Log parsing splits on `\n` and unmarshals each line as a generic map, so decoded numeric path elements are float64 and hit the "invalid path element type" branch on replay (array-index paths appear not to survive compaction) — evidence: `pkg/ijson/ijson.go:641`, `pkg/ijson/ijson.go:450`

## Zenterm mapping
- If zenterm keeps an append-log JSON document (widget state), `zenterm-rpc` models commands as a typed enum with `PathElem::{Key(String), Index(u32)}` so decode cannot produce float indices.
- Mandatory non-zero budget shared across a whole replay, plus max path depth and max line/frame length enforced at the bounded length-prefixed frame layer.
- Hostile index growth rejected by an explicit max-array-length constant rather than relying on an optional budget.
