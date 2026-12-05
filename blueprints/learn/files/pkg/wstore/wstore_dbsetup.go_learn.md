# pkg/wstore/wstore_dbsetup.go
- source_path: `pkg/wstore/wstore_dbsetup.go`
- source_hash: `d49620dfb89c132de9fdbf1e3c0e972864eea6a58553c9f1818aa88c3fe82386`
- disposition: redesign_clean → plt:zenterm-store
- depth: how

## What
Opens and migrates the object database `waveterm.db` under `<waveDataDir>/db/`, and defines the transaction wrappers `WithTx`/`WithTxRtn` used by every store operation. `InitWStore` (called from `cmd/server/main-server.go`) opens the DB with a 2 s timeout and runs the embedded `migrations-wstore` set via `migrateutil`. The transaction wrappers also push/commit/rollback a frame on the context update collector so object-update events follow transaction outcome. Side effects: creates the DB file; schema migration.

## How
- DB opened with SQLite URI flags: create-if-missing, WAL journal, 5 s busy timeout — evidence: `pkg/wstore/wstore_dbsetup.go:51`
- Exactly one open connection: all store access is serialized through one SQLite handle (also making nested `WithTx` calls reuse the outer tx via txwrap) — evidence: `pkg/wstore/wstore_dbsetup.go:55`
- Schema is versioned by numbered embedded migrations applied at every startup — evidence: `pkg/wstore/wstore_dbsetup.go:36`
- Update-event frames mirror tx outcome: error → rollback frame, success → merge frame into parent — evidence: `pkg/wstore/wstore_dbsetup.go:60`, `pkg/wstore/wstore_dbsetup.go:62`
- DB path is fixed at `<data>/db/waveterm.db`; the containing dir is created `0700` elsewhere, but the file itself gets default umask permissions (no explicit chmod) — evidence: `pkg/wstore/wstore_dbsetup.go:46`, `pkg/wavebase/wavebase.go:197`
- Global `*sqlx.DB` handle; no close/shutdown path in this file — evidence: `pkg/wstore/wstore_dbsetup.go:26`

## Zenterm mapping
- `zenterm-store` opens its own clean DB (new name/path under zenterm's data dir), creates it with mode `0600` (open with `O_CREAT` + explicit perms, re-check on open), sets `journal_mode=WAL`, `busy_timeout`, `foreign_keys=ON`, and uses prepared statements only.
- Single writer connection is kept (simple, avoids SQLITE_BUSY) but readers may use a small pool in WAL mode.
- No upstream migration chain (`DEC-06`): schema v1 is created natively; future zenterm migrations start from its own version 1.
- Change sets are produced by the transact API itself (see `ctxupdate.go` mapping).
