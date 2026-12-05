# pkg/util/utilfn/partial.go
- source_path: `pkg/util/utilfn/partial.go`
- source_hash: `09a47ec1509b18953be65dbece7c610ae5df62169ef01dd534e3eabe64530392`
- disposition: port_p1 → plt:zenterm-core
- depth: how

## What
Best-effort parser for truncated JSON (e.g. streaming LLM tool-call arguments): `ParsePartialJson` "repairs" a prefix of a JSON
document by closing open strings, arrays and objects, then unmarshals into a generic value. The repair is a single linear scan with a
small state stack; it does not validate grammar, only completes structure. Pure function.

## How
- A stack of structural states (open brace/bracket, before-key, key, key-colon) tracks where the document was cut — evidence: `pkg/util/utilfn/partial.go:12`
- String contents and escapes are skipped by flags so brackets inside strings do not affect the stack — evidence: `pkg/util/utilfn/partial.go:77`
- Already-balanced input is returned unchanged (fast path) — evidence: `pkg/util/utilfn/partial.go:133`
- Repair order: drop a dangling escape backslash, close an open string, remove a trailing comma, then unwind the stack emitting closers — evidence: `pkg/util/utilfn/partial.go:138`
- A key without a value is completed with `null` (`: null` if the colon is missing too), so cut-off keys still parse — evidence: `pkg/util/utilfn/partial.go:155`
- Truncated literals/numbers (e.g. a partial `tru`) are not repaired; the final unmarshal error is returned instead — evidence: `pkg/util/utilfn/partial.go:170`

## Zenterm mapping
- Absorbed into `zenterm-core` only if zenterm streams partial JSON from AI tool calls; implement as a small byte-scanner returning `serde_json::Value`, or use an incremental parser crate (e.g. `partial-json` style). Input is bounded by the transport's max frame size.
