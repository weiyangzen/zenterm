# pkg/util/dbutil/dbmappable.go
- source_path: `pkg/util/dbutil/dbmappable.go`
- source_hash: `586b7c85ef1427517d84122eaa437ebcc479031a75166243f96fa7635da1b513`
- disposition: port_p1 → plt:zenterm-core
- depth: how

## What
Generic, reflection-driven row/struct mapper on top of the `txwrap` transaction wrapper. Defines marker/conversion interfaces
(`DBMappable`, `MapConverter`, simple-key interfaces) and helpers that run a query and materialize one row, many rows, or a key/value
map into typed struct pointers. `ToDBMap`/`FromDBMap` walk struct fields by reflection using a `dbmap` tag (default: lowercased field
name, `-` to skip), JSON-encoding nested structs, string maps and non-byte slices. Risk: unsupported field kinds panic at runtime.

## How
- Generic pointer-constraint pattern (interface embedding `*T`) lets helpers allocate a fresh `T` and call pointer methods without callers passing a factory — evidence: `pkg/util/dbutil/dbmappable.go:36`
- Empty row maps mean "not found" and yield nil rather than a zero struct — evidence: `pkg/util/dbutil/dbmappable.go:65`
- Field-to-column naming: explicit tag wins, else lowercased Go field name, `-` excludes the field — evidence: `pkg/util/dbutil/dbmappable.go:163`
- Encoding dispatch by kind: raw `[]byte` stored as-is, other slices as JSON arrays, structs/string-maps as JSON objects, scalars passed through; a flag chooses bytes vs string JSON — evidence: `pkg/util/dbutil/dbmappable.go:170`
- Decode mirrors encode via the QuickSet helpers and panics on any kind outside the supported set (fail-fast on schema/type drift) — evidence: `pkg/util/dbutil/dbmappable.go:234`
- `SelectSimpleMap` scans two-column Key/Val rows into a map and returns nil when empty — evidence: `pkg/util/dbutil/dbmappable.go:99`

## Zenterm mapping
- Disappears in Rust: explicit `FromRow`-style constructors (or `serde_rusqlite`) over `rusqlite` prepared statements give compile-time field mapping with no reflection or runtime panics.
- Zenterm uses a fresh native schema (no legacy waveterm.db layout) so the tag-naming convention is not carried over; JSON sub-documents use `serde_json` columns.
