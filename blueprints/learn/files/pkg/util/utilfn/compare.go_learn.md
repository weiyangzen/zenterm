# pkg/util/utilfn/compare.go
- source_path: `pkg/util/utilfn/compare.go`
- source_hash: `523a75266fdffbcba26efbb5ab01af0fd6145be8e8825c6021d40ecbb17aca22`
- disposition: port_p1 → plt:zenterm-core
- depth: how

## What
Equality and coercion helpers for dynamically typed (JSON-decoded) values: deep compare by marshaling both sides to JSON, a shallow
`JsonValEqual` that treats numerics of different Go types as equal by value, numeric-type detection, and conversions to float64, int64,
int and string with an ok flag. Used for metadata/config diffing where values arrive as `any`. Pure functions.

## How
- Deep equality via byte-comparing JSON encodings (relies on deterministic key ordering of map encoding; marshal errors → unequal) — evidence: `pkg/util/utilfn/compare.go:27`
- Shallow equality: same comparable type uses `==`; mixed numeric types are up-converted to float64 (precision loss above 2^53) — evidence: `pkg/util/utilfn/compare.go:44`
- Slices/maps compare by identity (backing pointer), not contents — evidence: `pkg/util/utilfn/compare.go:55`
- Int conversion from floats truncates toward zero and from uint64 may overflow silently — evidence: `pkg/util/utilfn/compare.go:141`
- String coercion accepts only actual strings (no formatting of numbers) — evidence: `pkg/util/utilfn/compare.go:161`

## Zenterm mapping
- Disappears in Rust: `serde_json::Value` implements `PartialEq` (with `Number` semantics), typed structs derive `PartialEq`, and `Value::as_i64/as_f64/as_str` replace the coercions in `zenterm-core`.
