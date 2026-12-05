# pkg/util/dbutil
- folder: `pkg/util/dbutil`
- depth: how

## What
SQLite row-mapping utilities. `dbutil.go` holds low-level typed coercions from driver row maps and JSON column (de)serialization
helpers; `dbmappable.go` builds generic query-to-struct helpers and reflection-based struct<->row-map conversion on `txwrap`.
Consumed by the object store and file store layers.

## How
- Absent columns never overwrite destination fields — evidence: `pkg/util/dbutil/dbutil.go:15`
- Nil-ish values serialize to empty JSON literals, never SQL NULL — evidence: `pkg/util/dbutil/dbutil.go:179`
- Struct mapping is driven by a `dbmap` field tag with lowercase-name fallback — evidence: `pkg/util/dbutil/dbmappable.go:163`
- Unknown field kinds panic during decode (fail-fast) — evidence: `pkg/util/dbutil/dbmappable.go:234`

## Zenterm mapping
- Replaced by `rusqlite` typed getters + `serde_json` in `zenterm-core`'s store module; prepared statements only, 0600 WAL database, errors surfaced not swallowed.
