# pkg/filestore/blockstore_dbops.go
- source_path: `pkg/filestore/blockstore_dbops.go`
- source_hash: `4fa54104c6f91a5d546868f26189e4f2fb08da7164552938cf4b946d9dd6a3ab`
- disposition: redesign_clean → plt:zenterm-store
- depth: how

## What
SQL layer for the file store: insert file (fails with exist error), delete file (metadata + all parts in one transaction), list names/files per zone, get one file, list distinct zones, fetch a set of parts, and write a cache entry (update size/modts/meta, optional delete-all-parts for replace, upsert each dirty part). All functions run inside `WithTx`/`WithTxRtn` wrappers.

## How
- Insert checks existence inside the transaction and returns `fs.ErrExist` rather than relying on a PK violation — evidence: `pkg/filestore/blockstore_dbops.go:20`
- Delete removes metadata and parts atomically in the same transaction — evidence: `pkg/filestore/blockstore_dbops.go:31`
- Part fetch passes the index list as a JSON array expanded with `json_each` (one bound parameter, no dynamic SQL) — evidence: `pkg/filestore/blockstore_dbops.go:71`
- Parts read from DB are re-allocated to full part capacity so later in-place writes never reallocate — evidence: `pkg/filestore/blockstore_dbops.go:75`
- Flush refuses to write if the metadata row is gone, which makes synchronous deletes win over pending flushes — evidence: `pkg/filestore/blockstore_dbops.go:98`
- Flush never updates created time or opts (static fields) — evidence: `pkg/filestore/blockstore_dbops.go:101`
- Parts are written with `REPLACE INTO`, and a part-index mismatch is a panic (programmer error) — evidence: `pkg/filestore/blockstore_dbops.go:111`

## Zenterm mapping
- zenterm-store keeps: existence-checked flush, atomic delete, immutable opts after create, prepared statements only (the JSON-array parameter trick maps to `rarray`/IN-list binding or per-part statements).
- Delete becomes a FK cascade from `block` to `block_file` to `block_file_part` in one DB.
