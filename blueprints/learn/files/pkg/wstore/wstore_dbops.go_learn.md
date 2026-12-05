# pkg/wstore/wstore_dbops.go
- source_path: `pkg/wstore/wstore_dbops.go`
- source_hash: `47c2b061d0344ec7f0f9b97e2e6ce24b21876e15d553be22879cc7c4ecb7142d`
- disposition: redesign_clean → plt:zenterm-store
- depth: how

## What
Generic CRUD over the JSON-document schema: one table per otype named `db_<otype>` with columns `oid`, `version`, `data`. Provides typed generics (`DBGet`, `DBMustGet`, `DBGetSingleton`, `DBSelectMap`, `DBGetAllObjsByType`, `DBUpdateFn`) and untyped ORef variants (`DBGetORef`, `DBSelectORefs`, `DBExistsORef`), `DBInsert`/`DBUpdate`/`DBDelete`, short-id resolution (`DBResolveEasyOID`), stats queries (workspace counts, block view counts), and relationship lookups done with SQLite JSON functions (block → tab via `parentoref`, tab → workspace via `tabids`, workspace → window). Deleting an object also asynchronously deletes its filestore zone. Every write records a `WaveObjUpdate` in the request context.

## How
- Version is server-owned: insert forces version 1; update does `version = version+1 ... RETURNING version` and writes the new number back into the object; reads overwrite the JSON's version with the column value — evidence: `pkg/wstore/wstore_dbops.go:356`, `pkg/wstore/wstore_dbops.go:312`, `pkg/wstore/wstore_dbops.go:120`
- No compare-and-swap: update never checks the caller's version, so concurrent whole-object writers are last-writer-wins; the version only lets clients discard stale events — evidence: `pkg/wstore/wstore_dbops.go:312`, `frontend/app/store/wos.ts:272`
- Every insert/update/delete adds a context update keyed by ORef (update carries full object; delete carries none) — evidence: `pkg/wstore/wstore_dbops.go:315`, `pkg/wstore/wstore_dbops.go:279`, `pkg/wstore/wstore_dbops.go:359`
- Table names are interpolated from otype into SQL (`db_` + otype), safe only because otype comes from the closed registry / regex-validated ORef — evidence: `pkg/wstore/wstore_dbops.go:26`, `pkg/wstore/wstore_dbops.go:154`
- Batch reads pass id lists as one JSON array parameter expanded with `json_each`, grouping ORefs by otype first — evidence: `pkg/wstore/wstore_dbops.go:172`, `pkg/wstore/wstore_dbops.go:189`
- Get returns `(nil, nil)` for not-found while MustGet/Singleton return `ErrNotFound` — two conventions callers must know — evidence: `pkg/wstore/wstore_dbops.go:158`, `pkg/wstore/wstore_dbops.go:146`
- Delete spawns a goroutine (2 s timeout, panic handler) to drop the object's filestore zone outside the transaction so it does not reuse the single DB connection; a failure only logs, leaving possible orphan blobs — evidence: `pkg/wstore/wstore_dbops.go:285`, `pkg/wstore/wstore_dbops.go:289`
- Block→tab lookup walks `parentoref` up through sub-blocks with a 5-hop cap; short 8-char ids resolve by `LIKE prefix%` across all tables — evidence: `pkg/wstore/wstore_dbops.go:368`, `pkg/wstore/wstore_dbops.go:246`

## Zenterm mapping
- `zenterm-store` keeps: server-owned monotonic `version` (insert = 1, +1 per write, returned to caller), change record per write, batch get, short-id prefix resolution for `zt` CLI (with ambiguity → error, upstream returns first match).
- Redesign: native typed tables (`workspace`, `tab`, `layout_state`, `block`, `job`) with FK columns + `position` instead of JSON blobs and `json_each` scans; offer `update_if_version(expected)` CAS for whole-object writes.
- Blob cleanup on delete becomes part of the same logical operation (same DB or a durable cleanup queue), not a fire-and-forget task.
