# pkg/util/dbutil/dbutil.go
- source_path: `pkg/util/dbutil/dbutil.go`
- source_hash: `25055b8551bd7997aa20a19bf9795574083cd0097af264c965c20fca42403094`
- disposition: port_p1 → plt:zenterm-core
- depth: how

## What
Loosely-typed glue between SQLite row maps (`map[string]any`) and Go values. "QuickSet*" helpers copy a named column into a typed
pointer (string, int, int64, nullable int64, bool, bytes, JSON object/array); "QuickJson*" helpers serialize values for storage with
nil mapped to a literal empty JSON object/array/`null`; `QuickScanJson`/`QuickValueJson` back `sql.Scanner`/`driver.Valuer`
implementations for JSON columns; `ParseJsonMap`/`ParseJsonArr` decode strings leniently. Used by wstore/filestore model types.
Risk: all decode and marshal errors are silently swallowed, so corrupt rows become zero values.

## How
- Missing columns leave the destination untouched (absent key = no write), so callers' pre-set defaults survive — evidence: `pkg/util/dbutil/dbutil.go:15`
- Numeric coercion accepts both `int` and `int64` driver representations, and string fields accept int64 by formatting it — evidence: `pkg/util/dbutil/dbutil.go:19`
- Booleans are stored as integers in SQLite; any positive value reads as true — evidence: `pkg/util/dbutil/dbutil.go:92`
- Empty JSON blobs are substituted with a per-kind default (`{}`, `[]`, `null`) before unmarshal; unmarshal errors are ignored — evidence: `pkg/util/dbutil/dbutil.go:127`
- Nil detection uses reflection over nillable kinds so typed-nil pointers/maps/slices serialize as empty defaults instead of `null` — evidence: `pkg/util/dbutil/dbutil.go:163`
- `ParseJsonMap` can force a non-nil empty map on error/empty input for callers that must not see nil — evidence: `pkg/util/dbutil/dbutil.go:240`

## Zenterm mapping
- Disappears in Rust: `rusqlite` typed `row.get::<_, T>()` plus `serde_json` with `#[serde(default)]` replace reflection-free map coercion; JSON columns use `FromSql`/`ToSql` impls.
- Zenterm hardens by surfacing decode errors (logged without values, never secrets) instead of silently zeroing, and only uses prepared statements against its 0600 WAL store.
