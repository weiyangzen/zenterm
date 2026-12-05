# pkg/util/utilfn
- folder: `pkg/util/utilfn`
- depth: how

## What
Shared low-level helper package imported across the backend. `utilfn.go`: the large catch-all (strings, slices/maps, encoding, I/O,
ids, time, concurrency); `compare.go`: JSON-value equality and numeric coercions; `marshal.go`: JSON/reflection conversions, data-URL
decoding, binary check; `partial.go`: truncated-JSON repair and parse; `partial_test.go`: repair table tests; `streamtolines.go`:
capped line splitting from readers/writers. Depends only on stdlib + `mapstructure`; must stay import-cycle-free because many
packages (including other `pkg/util/*`) depend on it.

## How
- Line splitting caps lines at 64 MiB and drops over-long lines — evidence: `pkg/util/utilfn/streamtolines.go:25`
- Mixed numeric JSON values compare by float64 value — evidence: `pkg/util/utilfn/compare.go:45`
- Partial JSON is completed by unwinding a structural stack — evidence: `pkg/util/utilfn/partial.go:152`
- Pretty JSON disables HTML escaping — evidence: `pkg/util/utilfn/marshal.go:22`
- Context-aware channel send avoids goroutine leaks on cancellation — evidence: `pkg/util/utilfn/utilfn.go:1052`
- Repair tests assert exact output and JSON validity — evidence: `pkg/util/utilfn/partial_test.go:128`

## Zenterm mapping
- Split by concern inside `zenterm-core` (text, codec, fs, sync modules); most helpers vanish into std, `serde_json`, `tokio_util` codecs, `uuid`, `globset`, `itertools`.
